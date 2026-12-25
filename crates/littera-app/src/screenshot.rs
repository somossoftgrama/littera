//! Offscreen render to PNG: no window, no display server needed.
//!
//! `littera --screenshot out.png` spawns the command in a pty sized to the
//! image, renders the terminal into a texture and writes the PNG.

use std::time::{Duration, Instant};

use littera_config::Config;
use littera_render::{Renderer, ViewState};

use crate::Options;
use crate::app::render_config;
use crate::gpu;
use crate::search::{self, SearchState};
use crate::tabs::{Tabs, shell_command};

/// Minimal PNG writer: 8-bit RGBA, one IDAT, filter 0 per scanline.
fn write_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let row_len = width as usize * 4;
    let mut raw = Vec::with_capacity((row_len + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0u8); // filter: none
        raw.extend_from_slice(&rgba[y * row_len..(y + 1) * row_len]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw)?;
    let idat = z.finish()?;

    let mut out: Vec<u8> = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut h = crc32fast::Hasher::new();
        h.update(kind);
        h.update(data);
        out.extend_from_slice(&h.finalize().to_be_bytes());
    };
    let mut ihdr = [0u8; 13];
    ihdr[..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: RGBA
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &idat);
    chunk(b"IEND", &[]);
    std::fs::write(path, out)
}

pub fn run(opts: &Options, cfg: &Config) -> Result<(), String> {
    let width = opts.width.max(16);
    let height = opts.height.max(16);
    let path = opts.screenshot.clone().ok_or("missing --screenshot path")?;

    let instance = gpu::headless_instance();
    let adapter = gpu::request_adapter(&instance, None)?;
    let info = gpu::describe(&adapter);
    let (device, queue) = gpu::request_device(&adapter)?;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&device, &queue, format, &render_config(cfg));
    renderer.resize(width, height, 1.0);
    let (fit_cols, fit_rows) = renderer.grid_size(width, height);
    let cols = opts.cols.unwrap_or(fit_cols).max(1);
    let rows = opts.rows.unwrap_or(fit_rows).max(1);

    // Spawn the command at the final grid size.
    let mut tabs = Tabs::new();
    let command: Vec<String> = if !opts.command.is_empty() {
        opts.command.clone()
    } else if let Some(cmd) = &opts.shell_cmd {
        shell_command(cmd)
    } else {
        Vec::new()
    };
    tabs.spawn(cfg, &command, cols, rows, None, None)?;

    // Pump output until the delay expires; bail out early when the child is
    // done and the pipe has been quiet for a bit.
    let start = Instant::now();
    let delay = Duration::from_millis(opts.delay_ms);
    let mut last_data = Instant::now();
    let mut eof_seen = false;
    loop {
        std::thread::sleep(Duration::from_millis(5));
        let mut any = false;
        if let Some(pos) = tabs.position(tabs.active().map(|t| t.id).unwrap_or(0)) {
            let tab = &mut tabs.tabs[pos];
            any = tab.pump();
            if let Some(clip) = tab.term.clipboard.take() {
                let _ = clip;
            }
        }
        if any {
            last_data = Instant::now();
        }
        let tab_eof = tabs.active().map(|t| t.eof).unwrap_or(false);
        let pending_sync = tabs.active().map(|t| t.has_pending_sync()).unwrap_or(false);
        if !pending_sync
            && (tab_eof
                || (renderer.grid_size(width, height) == (fit_cols, fit_rows)
                    && last_data.elapsed() > Duration::from_millis(120)
                    && eof_seen))
        {
            eof_seen = true;
        }
        if start.elapsed() >= delay {
            break;
        }
        if eof_seen && !pending_sync && last_data.elapsed() > Duration::from_millis(120) {
            // Give the child a moment to flush its last bytes, then stop.
            if start.elapsed() >= Duration::from_millis(120) {
                break;
            }
        }
    }
    // Final drain.
    if let Some(tab) = tabs.active_mut() {
        tab.pump();
        tab.flush_sync();
    }

    let mut view_state = ViewState {
        cursor_visible: true,
        selection: None,
        ..ViewState::default()
    };
    if let Some(tab) = tabs.active_mut() {
        // `--scroll N`: look N lines up into the scrollback.
        if opts.scroll != 0 {
            tab.term.scroll_display(opts.scroll);
        }
        // `--search TEXT`: open the search footer with TEXT and focus the first hit.
        if let Some(needle) = &opts.search {
            let mut st = SearchState::new();
            st.open_with(needle, false, &tab.term);
            view_state.search = st.view();
            view_state.footer = Some(st.footer());
            if let Some(m) = st.focused_match() {
                search::reveal_line(&mut tab.term, m.line);
            }
        }
    }
    let tab = tabs.active().ok_or("no tab was spawned")?;

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("littera-screenshot"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let info_frame = renderer.draw(&device, &queue, &view, &tab.term, &view_state);

    // Read the texture back.
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("littera-readback"),
        size: (padded as u64) * (height as u64),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("littera-readback-enc"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("gpu poll failed: {e}"))?;
    rx.recv()
        .map_err(|_| "gpu map callback lost".to_string())?
        .map_err(|e| format!("gpu map failed: {e}"))?;

    let data = slice
        .get_mapped_range()
        .map_err(|e| format!("gpu map range failed: {e}"))?;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (row * padded) as usize;
        rgba.extend_from_slice(&data[start..start + unpadded as usize]);
    }
    drop(data);
    buffer.unmap();

    // Write the PNG (container written by hand: the png crate costs ~200 KB).
    write_png(&path, width, height, &rgba).map_err(|e| format!("png: {e}"))?;
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    println!(
        "screenshot: {} {}x{} bytes={} adapter={} backend={:?} grid={}x{} cells_drawn={} glyphs_drawn={}",
        path.display(),
        width,
        height,
        bytes,
        info.adapter_name,
        info.backend,
        cols,
        rows,
        info_frame.cells_drawn,
        info_frame.glyphs_drawn
    );
    Ok(())
}
