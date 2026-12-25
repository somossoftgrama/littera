//! Kitty Graphics Protocol (`APC G <control>;<base64 payload> ST`).
//!
//! Supports direct (`t=d`) transmissions in RGBA (`f=32`), RGB (`f=24`) and
//! PNG (`f=100`), optional zlib compression (`o=z`), multi-chunk transfers
//! (`m=1` / `m=0`), transmit (`a=t`), transmit+display (`a=T`), place (`a=p`)
//! and delete (`a=d`), plus OK/error replies honoring `q=0|1|2`.

use std::collections::BTreeMap;
use std::io::Read;

/// Maximum number of stored images per terminal (oldest evicted first).
pub const MAX_IMAGES: usize = 64;
/// Maximum decoded RGBA buffer size for a single image (16 MiB).
pub const MAX_IMAGE_RGBA_BYTES: usize = 16 * 1024 * 1024;
/// Maximum width or height in pixels.
pub const MAX_IMAGE_DIM: u32 = 4096;
/// Maximum buffered raw APC payload bytes before aborting an unterminated APC.
pub const MAX_APC_BYTES: usize = 24 * 1024 * 1024;

/// A decoded RGBA8888 image stored in the terminal.
#[derive(Clone, Debug)]
pub struct TerminalImage {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8888 pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// One visible placement of a `TerminalImage` anchored to the primary buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImagePlacement {
    pub image_id: u32,
    /// Absolute line in the primary buffer coordinate space (same as `PromptMark`).
    pub abs_line: usize,
    pub col: usize,
    /// Display width in cells (`0` = derive from pixel width / cell width).
    pub cols: usize,
    /// Display height in cells (`0` = derive from pixel height / cell height).
    pub rows: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct KittyApcScanner {
    state: ApcScanState,
    buf: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ApcScanState {
    #[default]
    Normal,
    /// Saw `ESC` (0x1B).
    Esc,
    /// Saw `ESC _` (APC introducer), waiting for `G` or non-`G`.
    ApcStart,
    /// Inside `ESC _ G ...`, collecting until `ESC \`.
    InKittyApc,
    /// Inside `ESC _ G ...` and saw `ESC`, checking for `\`.
    InKittyApcEsc,
}

impl KittyApcScanner {
    /// True while inside an active Kitty Graphics APC sequence.
    pub(crate) fn is_active(&self) -> bool {
        self.state != ApcScanState::Normal
    }

    /// Split `input` into alternating normal VT chunks and complete Kitty APC
    /// payloads (`<control>;<payload>` without the leading `ESC _ G` or trailing `ESC \`).
    pub(crate) fn scan(&mut self, input: &[u8]) -> Vec<ScanItem> {
        // Fast path: no ESC in chunk and not mid-APC.
        if self.state == ApcScanState::Normal && !input.contains(&0x1b) {
            if input.is_empty() {
                return Vec::new();
            }
            return vec![ScanItem::Vt(input.to_vec())];
        }

        let mut out = Vec::new();
        let mut vt_cur = Vec::new();

        let flush_vt = |vt: &mut Vec<u8>, out: &mut Vec<ScanItem>| {
            if !vt.is_empty() {
                out.push(ScanItem::Vt(std::mem::take(vt)));
            }
        };

        for &b in input {
            match self.state {
                ApcScanState::Normal => {
                    if b == 0x1b {
                        self.state = ApcScanState::Esc;
                    } else {
                        vt_cur.push(b);
                    }
                }
                ApcScanState::Esc => {
                    if b == b'_' {
                        self.state = ApcScanState::ApcStart;
                    } else {
                        vt_cur.push(0x1b);
                        if b == 0x1b {
                            self.state = ApcScanState::Esc;
                        } else {
                            vt_cur.push(b);
                            self.state = ApcScanState::Normal;
                        }
                    }
                }
                ApcScanState::ApcStart => {
                    if b == b'G' {
                        flush_vt(&mut vt_cur, &mut out);
                        self.buf.clear();
                        self.state = ApcScanState::InKittyApc;
                    } else {
                        // Not a Kitty Graphics APC; forward to vte as normal.
                        vt_cur.extend_from_slice(&[0x1b, b'_']);
                        if b == 0x1b {
                            self.state = ApcScanState::Esc;
                        } else {
                            vt_cur.push(b);
                            self.state = ApcScanState::Normal;
                        }
                    }
                }
                ApcScanState::InKittyApc => {
                    if b == 0x1b {
                        self.state = ApcScanState::InKittyApcEsc;
                    } else if self.buf.len() < MAX_APC_BYTES {
                        self.buf.push(b);
                    } else {
                        // Unterminated / oversized APC: abort cleanly.
                        self.buf.clear();
                        self.state = ApcScanState::Normal;
                    }
                }
                ApcScanState::InKittyApcEsc => {
                    if b == b'\\' {
                        let payload = std::mem::take(&mut self.buf);
                        out.push(ScanItem::KittyGfx(payload));
                        self.state = ApcScanState::Normal;
                    } else {
                        if self.buf.len() + 2 <= MAX_APC_BYTES {
                            self.buf.push(0x1b);
                            if b != 0x1b {
                                self.buf.push(b);
                            }
                        }
                        self.state = if b == 0x1b {
                            ApcScanState::InKittyApcEsc
                        } else {
                            ApcScanState::InKittyApc
                        };
                    }
                }
            }
        }

        flush_vt(&mut vt_cur, &mut out);
        out
    }
}

pub(crate) enum ScanItem {
    Vt(Vec<u8>),
    KittyGfx(Vec<u8>),
}

#[derive(Clone, Debug)]
pub(crate) struct PendingKittyTransfer {
    pub action: u8,
    pub format: u32,
    pub compression: u8,
    pub width: u32,
    pub height: u32,
    pub cols: usize,
    pub rows: usize,
    pub id: u32,
    pub quiet: u8,
    pub no_cursor_move: bool,
    pub raw_payload: Vec<u8>,
}

/// Parsed Kitty Graphics control data (`k=v,k=v,...`).
#[derive(Clone, Debug)]
pub(crate) struct KittyParams {
    pub action: u8,
    pub format: u32,
    pub transmission: u8,
    pub compression: u8,
    pub width: u32,
    pub height: u32,
    pub cols: usize,
    pub rows: usize,
    pub id: u32,
    pub more: bool,
    pub quiet: u8,
    pub delete: u8,
    pub no_cursor_move: bool,
}

impl Default for KittyParams {
    fn default() -> Self {
        KittyParams {
            action: b'T',
            format: 32,
            transmission: b'd',
            compression: 0,
            width: 0,
            height: 0,
            cols: 0,
            rows: 0,
            id: 0,
            more: false,
            quiet: 0,
            delete: b'a',
            no_cursor_move: false,
        }
    }
}

pub(crate) fn parse_kitty_apc(data: &[u8]) -> (KittyParams, &[u8]) {
    let (ctrl, payload) = match data.iter().position(|&b| b == b';') {
        Some(pos) => (&data[..pos], &data[pos + 1..]),
        None => (data, &[][..]),
    };

    let mut p = KittyParams::default();
    if let Ok(s) = std::str::from_utf8(ctrl) {
        for part in s.split(',') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            match k {
                "a" => {
                    if let Some(b) = v.bytes().next() {
                        p.action = b;
                    }
                }
                "f" => {
                    if let Ok(n) = v.parse::<u32>() {
                        p.format = n;
                    }
                }
                "t" => {
                    if let Some(b) = v.bytes().next() {
                        p.transmission = b;
                    }
                }
                "o" => {
                    if let Some(b) = v.bytes().next() {
                        p.compression = b;
                    }
                }
                "s" => {
                    if let Ok(n) = v.parse::<u32>() {
                        p.width = n;
                    }
                }
                "v" => {
                    if let Ok(n) = v.parse::<u32>() {
                        p.height = n;
                    }
                }
                "c" => {
                    if let Ok(n) = v.parse::<usize>() {
                        p.cols = n;
                    }
                }
                "r" => {
                    if let Ok(n) = v.parse::<usize>() {
                        p.rows = n;
                    }
                }
                "i" => {
                    if let Ok(n) = v.parse::<u32>() {
                        p.id = n;
                    }
                }
                "m" => p.more = v == "1",
                "q" => {
                    if let Ok(n) = v.parse::<u8>() {
                        p.quiet = n;
                    }
                }
                "d" => {
                    if let Some(b) = v.bytes().next() {
                        p.delete = b;
                    }
                }
                "C" => p.no_cursor_move = v == "1",
                _ => {}
            }
        }
    }
    (p, payload)
}

pub(crate) fn decode_base64_payload(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in input {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// Decode raw transmitted bytes (optionally zlib-compressed) into RGBA8888.
pub(crate) fn decode_image(
    raw: &[u8],
    format: u32,
    compression: u8,
    width: u32,
    height: u32,
) -> Result<(u32, u32, Vec<u8>), &'static str> {
    let data = if compression == b'z' {
        let mut dec = flate2::read::ZlibDecoder::new(raw);
        let mut out = Vec::new();
        let mut limited = dec.by_ref().take((MAX_IMAGE_RGBA_BYTES + 1) as u64);
        limited
            .read_to_end(&mut out)
            .map_err(|_| "EINVAL:bad zlib")?;
        if out.len() > MAX_IMAGE_RGBA_BYTES {
            return Err("EFBIG:image too large");
        }
        out
    } else {
        raw.to_vec()
    };

    match format {
        100 => decode_png(&data),
        32 => {
            if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
                return Err("EINVAL:invalid dimensions");
            }
            let expected = (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or("EFBIG:overflow")?;
            if expected > MAX_IMAGE_RGBA_BYTES {
                return Err("EFBIG:image too large");
            }
            if data.len() < expected {
                return Err("EINVAL:short rgba data");
            }
            Ok((width, height, data[..expected].to_vec()))
        }
        24 => {
            if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
                return Err("EINVAL:invalid dimensions");
            }
            let pixels = (width as usize)
                .checked_mul(height as usize)
                .ok_or("EFBIG:overflow")?;
            let rgba_len = pixels.checked_mul(4).ok_or("EFBIG:overflow")?;
            if rgba_len > MAX_IMAGE_RGBA_BYTES {
                return Err("EFBIG:image too large");
            }
            let rgb_len = pixels * 3;
            if data.len() < rgb_len {
                return Err("EINVAL:short rgb data");
            }
            let mut rgba = Vec::with_capacity(rgba_len);
            for chunk in data[..rgb_len].chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Ok((width, height, rgba))
        }
        _ => Err("ENOTSUP:unsupported format"),
    }
}

fn decode_png(data: &[u8]) -> Result<(u32, u32, Vec<u8>), &'static str> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| "EINVAL:bad png")?;
    let info = reader.info();
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return Err("EINVAL:invalid png dimensions");
    }
    let rgba_len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("EFBIG:overflow")?;
    if rgba_len > MAX_IMAGE_RGBA_BYTES {
        return Err("EFBIG:image too large");
    }
    let buf_size = reader.output_buffer_size().ok_or("EINVAL:png size")?;
    if buf_size > MAX_IMAGE_RGBA_BYTES {
        return Err("EFBIG:image too large");
    }
    let mut buf = vec![0u8; buf_size];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| "EINVAL:bad png frame")?;
    let bytes = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(rgba_len);
            for px in bytes.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(rgba_len);
            for px in bytes.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(rgba_len);
            for &g in bytes {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return Err("EINVAL:unexpanded indexed png"),
    };
    Ok((w, h, rgba))
}

/// Insert an image into the bounded image store, evicting the oldest ID if full.
pub(crate) fn store_image(
    images: &mut BTreeMap<u32, TerminalImage>,
    placements: &mut Vec<ImagePlacement>,
    img: TerminalImage,
) {
    if !images.contains_key(&img.id) && images.len() >= MAX_IMAGES {
        if let Some(&oldest) = images.keys().next() {
            images.remove(&oldest);
            placements.retain(|p| p.image_id != oldest);
        }
    }
    images.insert(img.id, img);
}
