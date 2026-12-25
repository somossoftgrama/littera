//! Kitty Graphics Protocol tests (RGBA, RGB, PNG, zlib, chunking, placement, delete, scrollback).

use std::io::Write;

use littera_vt::Terminal;

fn b64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn make_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
    }
    buf
}

#[test]
fn rgba_transmit_and_display_places_image_and_replies_ok() {
    let mut t = Terminal::new(10, 20);
    // 2x1 RGBA image: red + green
    let px = [255, 0, 0, 255, 0, 255, 0, 255];
    let seq = format!("\x1b_Ga=T,f=32,s=2,v=1,i=7,c=4,r=2;{}\x1b\\", b64(&px));
    t.feed(seq.as_bytes());

    let img = t.images.get(&7).expect("image 7 stored");
    assert_eq!((img.width, img.height), (2, 1));
    assert_eq!(img.rgba, px);
    assert_eq!(t.placements.len(), 1);
    assert_eq!(t.placements[0].image_id, 7);
    assert_eq!((t.placements[0].cols, t.placements[0].rows), (4, 2));
    assert_eq!(t.take_responses(), b"\x1b_Gi=7;OK\x1b\\");
    // Cursor advanced by 2 rows.
    assert_eq!(t.cursor.row, 2);
}

#[test]
fn rgb_format_expands_to_opaque_rgba() {
    let mut t = Terminal::new(6, 10);
    let rgb = [10, 20, 30, 40, 50, 60];
    let seq = format!("\x1b_Ga=t,f=24,s=2,v=1,i=3,q=1;{}\x1b\\", b64(&rgb));
    t.feed(seq.as_bytes());

    let img = t.images.get(&3).expect("image 3 stored");
    assert_eq!(img.rgba, vec![10, 20, 30, 255, 40, 50, 60, 255]);
    assert!(t.placements.is_empty(), "a=t transmits without placing");
    assert!(t.take_responses().is_empty(), "q=1 suppresses OK");
}

#[test]
fn png_and_chunked_zlib_transfers_decode_across_split_feeds() {
    let mut t = Terminal::new(8, 20);
    let rgba = [12, 34, 56, 255, 78, 90, 123, 255];
    let png_bytes = make_png(2, 1, &rgba);

    // Compress with zlib and split across two chunks (`m=1` then `m=0`).
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&png_bytes).unwrap();
    let compressed = z.finish().unwrap();
    let mid = compressed.len() / 2;

    let full = format!(
        "hi\x1b_Ga=T,f=100,o=z,i=9,m=1,C=1;{}\x1b\\\x1b_Gm=0;{}\x1b\\bye",
        b64(&compressed[..mid]),
        b64(&compressed[mid..])
    );
    // Feed in tiny 5-byte slices to stress the streaming APC scanner.
    for slice in full.as_bytes().chunks(5) {
        t.feed(slice);
    }

    let img = t.images.get(&9).expect("png image 9 stored");
    assert_eq!((img.width, img.height), (2, 1));
    assert_eq!(img.rgba, rgba);
    assert_eq!(t.placements.len(), 1);
    assert_eq!(t.placements[0].col, 2);
    // Normal text around APC was still parsed cleanly.
    let line0 = t.screen_lines()[0].clone();
    assert!(line0.starts_with("hibye"), "line0 was {line0:?}");
}

#[test]
fn place_and_delete_actions_and_scrollback_shift() {
    let mut t = Terminal::with_history(4, 10, 2);
    let px = [255, 255, 255, 255];
    let tx = format!("\x1b_Ga=t,f=32,s=1,v=1,i=5,q=2;{}\x1b\\", b64(&px));
    t.feed(tx.as_bytes());
    t.feed(b"\x1b_Ga=p,i=5,c=2,r=1,C=1,q=2\x1b\\");
    assert_eq!(t.placements.len(), 1);

    // Delete by ID (lowercase 'i' keeps stored image, removes placements).
    t.feed(b"\x1b_Ga=d,d=i,i=5\x1b\\");
    assert!(t.placements.is_empty());
    assert!(t.images.contains_key(&5));

    // Re-place and scroll off history limit so placement is evicted.
    t.feed(b"\x1b_Ga=p,i=5,c=2,r=1,C=1,q=2\x1b\\");
    assert_eq!(t.placements.len(), 1);
    t.feed(b"\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    assert!(t.placements.is_empty());
}
