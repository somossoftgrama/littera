//! Headless render check: creates a wgpu device without a window, renders an
//! 80x24 terminal to a 900x520 Rgba8UnormSrgb texture and writes the pixels to
//! /tmp/littera-render-check.png.
//!
//! Run with:
//!   WGPU_BACKEND=vulkan cargo run -p littera-render --example offscreen
//! or:
//!   WGPU_BACKEND=vulkan ./target/debug/examples/offscreen
//!
//! If Vulkan is unavailable the example retries with the GL backend.

use std::fs::File;
use std::io::BufWriter;

use littera_render::{Footer, RenderConfig, Renderer, SearchView, TabBarView, ViewState};
use littera_select::{Point, Selection, SelectionKind};
use littera_vt::Terminal;

fn parse_backend(name: &str) -> wgpu::Backends {
    let mut b = wgpu::Backends::empty();
    for part in name.split(',') {
        let part = part.trim().to_ascii_lowercase();
        match part.as_str() {
            "vulkan" | "vk" => b |= wgpu::Backends::VULKAN,
            "gl" | "gles" | "opengl" => b |= wgpu::Backends::GL,
            "metal" => b |= wgpu::Backends::METAL,
            "dx12" => b |= wgpu::Backends::DX12,
            _ => {}
        }
    }
    if b.is_empty() {
        wgpu::Backends::all()
    } else {
        b
    }
}

fn create_device() -> Option<(String, wgpu::Device, wgpu::Queue)> {
    let mut candidates: Vec<(String, wgpu::Backends)> = Vec::new();
    match std::env::var("WGPU_BACKEND") {
        Ok(v) if !v.trim().is_empty() => {
            let b = parse_backend(&v);
            candidates.push((format!("{v} (from WGPU_BACKEND)"), b));
            if !b.contains(wgpu::Backends::GL) {
                candidates.push(("gl (fallback)".to_string(), wgpu::Backends::GL));
            }
        }
        _ => {
            candidates.push(("vulkan".to_string(), wgpu::Backends::VULKAN));
            candidates.push(("gl".to_string(), wgpu::Backends::GL));
        }
    }

    for (label, backends) in candidates {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backends;
        let instance = wgpu::Instance::new(desc);
        let adapter = match pollster::block_on(
            instance.request_adapter(&wgpu::RequestAdapterOptions::default()),
        ) {
            Ok(a) => a,
            Err(err) => {
                eprintln!("adapter request failed for {label}: {err}");
                continue;
            }
        };
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("littera-offscreen-device"),
            ..Default::default()
        })) {
            Ok((device, queue)) => {
                let info = adapter.get_info();
                println!(
                    "adapter: {} ({:?}, backend {}, driver {}) [via {label}]",
                    info.name, info.device_type, info.backend, info.driver
                );
                return Some((format!("{label}: {}", info.name), device, queue));
            }
            Err(err) => {
                eprintln!("device request failed for {label}: {err}");
            }
        }
    }
    None
}

fn main() {
    let Some((_adapter_desc, device, queue)) = create_device() else {
        eprintln!("no wgpu adapter/device available (tried Vulkan and GL)");
        std::process::exit(1);
    };

    let width = 900u32;
    let height = 520u32;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("littera-offscreen-target"),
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
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let cfg = RenderConfig::default();
    let mut renderer = Renderer::new(&device, &queue, format, &cfg);
    renderer.resize(width, height, 1.0);
    // The tab bar reserves a strip above the grid, so size the terminal from
    // `grid_size` after enabling it.
    renderer.set_tab_bar(true);
    let (cell_w, cell_h) = renderer.cell_size();
    let (grid_cols, grid_rows) = renderer.grid_size(width, height);
    println!(
        "cell_size: {:.3} x {:.3} px, grid_size: {grid_cols} x {grid_rows}, tab_bar_height: {:.1}",
        cell_w,
        cell_h,
        renderer.tab_bar_height()
    );

    let mut term = Terminal::new(grid_rows, grid_cols);
    term.feed(
        b"\x1b[1;31mred bold\x1b[0m  \x1b[32mgreen\x1b[0m  \x1b[38;5;208morange 256\x1b[0m  \x1b[38;2;120;200;255mrgb\r\n",
    );
    term.feed(
        b"\x1b[3mitalic\x1b[0m  \x1b[1;3mbold italic\x1b[0m  \x1b[4munderline\x1b[0m  \x1b[9mstrike\x1b[0m  \x1b[7mreverse\x1b[0m  \x1b[2mdim\x1b[0m\r\n",
    );
    term.feed("CJK: 中文测试  emoji: 😀🚀🔥\r\n".as_bytes());
    term.feed(
        b"\x1b[44m blue background \x1b[0m  \x1b[33;1myellow on default\x1b[0m  \x1b[4;38;5;45mcyan underline\x1b[0m\r\n",
    );
    term.feed(b"\x1b[4:3mcurly underline\x1b[0m  \x1b[4:2mdouble underline\x1b[0m  \x1b[4:5mdashed\x1b[0m\r\n");
    term.feed(b"the quick brown fox jumps over the lazy dog 0123456789\r\n");
    // Box drawing, blocks, arcs and powerline are painted as geometry.
    term.feed("┌────────────────────────┐\r\n".as_bytes());
    term.feed("│ littera phase 2 render │\r\n".as_bytes());
    term.feed("└────────────────────────┘\r\n".as_bytes());
    term.feed("═══ ██ ▀▄▌▐ ░▒▓ ╭──╮ ╰──╯ \u{e0b0}\u{e0b1}\u{e0b2}\u{e0b3}\r\n".as_bytes());
    for i in 0..4 {
        term.feed(format!("line {i}: {}\r\n", "abcdefghij".repeat(3)).as_bytes());
    }
    term.feed(b"\x1b[18;10Hcursor here\x1b[20;4H>> ");
    term.cursor.visible = true;

    let history = term.history_len();
    let selection = Some(Selection {
        start: Point {
            line: history + 1,
            col: 0,
        },
        end: Point {
            line: history + 1,
            col: 19,
        },
        kind: SelectionKind::Linear,
    });

    // Search matches for "line" over the visible rows; the second one is the
    // focused match (cursor-colored background, background-colored text).
    let all = littera_select::find_all(&term, "line", false);
    let visible: Vec<(Point, Point)> = all
        .iter()
        .filter(|m| m.line >= history && m.line < history + term.rows() && m.end > m.start)
        .map(|m| {
            (
                Point {
                    line: m.line,
                    col: m.start,
                },
                Point {
                    line: m.line,
                    col: m.end - 1,
                },
            )
        })
        .collect();
    let focused = if visible.len() > 1 { Some(1) } else { Some(0) };
    let footer = Footer {
        text: "/line".to_string(),
        cursor: 5,
        right: format!("{}/{}", focused.unwrap_or(0) + 1, visible.len()),
    };
    let tab_bar = TabBarView {
        titles: vec![
            "littera".to_string(),
            "cargo test".to_string(),
            "logs".to_string(),
        ],
        active: 1,
        close_hover: Some(0),
    };
    println!(
        "overlays: {} search matches, footer {:?} right {:?}, tab bar {:?} active {}",
        visible.len(),
        footer.text,
        footer.right,
        tab_bar.titles,
        tab_bar.active
    );

    let state = ViewState {
        cursor_visible: true,
        selection,
        search: Some(SearchView {
            matches: visible,
            focused,
        }),
        footer: Some(footer),
        vi_cursor: None,
        tab_bar: Some(tab_bar),
        unfocused: false,
        hints: Vec::new(),
    };
    let info = renderer.draw(&device, &queue, &view, &term, &state);
    println!(
        "FrameInfo: cells_drawn={}, glyphs_drawn={}",
        info.cells_drawn, info.glyphs_drawn
    );

    // Copy the texture back with 256-byte row alignment.
    let bytes_per_row = (width * 4).div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("littera-offscreen-readback"),
        size: bytes_per_row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("littera-offscreen-copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll failed");
    rx.recv().expect("map channel closed").expect("map failed");
    let mapped = slice.get_mapped_range().expect("map failed");

    // Unpad rows and gather stats.
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let mut non_bg = 0usize;
    let mut fg_like = 0usize;
    let bg = (0x14u8, 0x14u8, 0x16u8);
    let fg = (0xd8u8, 0xd8u8, 0xd8u8);
    for y in 0..height {
        let src = &mapped[(y * bytes_per_row) as usize..][..(width * 4) as usize];
        let dst_start = (y * width * 4) as usize;
        pixels[dst_start..dst_start + src.len()].copy_from_slice(src);
        for px in src.chunks_exact(4) {
            let rgb = (px[0], px[1], px[2]);
            if rgb != bg {
                non_bg += 1;
            }
            let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 4;
            if close(rgb.0, fg.0) && close(rgb.1, fg.1) && close(rgb.2, fg.2) {
                fg_like += 1;
            }
        }
    }
    drop(mapped);
    drop(readback);

    let path = "/tmp/littera-render-check.png";
    let file = File::create(path).expect("create png file");
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(&pixels).expect("png data");
    writer.finish().expect("finish png");

    println!("png: {path} ({width}x{height})");
    println!("pixels: {non_bg} non-background, {fg_like} near-text-color");
}
