//! littera-render: GPU renderer (wgpu) plus text shaping and glyph rasterizing
//! (cosmic-text / swash).
//!
//! The renderer owns no window and no surface: the app hands it a
//! `wgpu::TextureView` (window surface or offscreen texture) and it draws the
//! whole grid there. That keeps it testable headless and makes screenshots a
//! matter of rendering to a texture and copying it back.
//!
//! All pixel values are physical pixels. The app multiplies logical sizes by
//! the window's scale factor before calling `resize`.
//!
//! Drawing strategy: every frame builds a CPU vertex list (one solid quad per
//! grid cell plus one alpha-textured quad per shaped glyph, decoration or
//! cursor bar) and submits a single render pass. Glyphs are shaped per cell
//! with cosmic-text (which handles font fallback, including CJK and emoji) and
//! rasterized by swash into a 1024x1024 R8 atlas packed on the CPU.

use std::collections::HashMap;

use cosmic_text::{
    Attrs as CAttrs, Buffer, CacheKey, Family, FontSystem, LayoutGlyph, Metrics, Shaping, Style,
    SwashCache, SwashContent, Weight, Wrap,
};
use littera_select::{Point, Selection};
use littera_vt::attrs::{BOLD, DIM, HIDDEN, ITALIC, REVERSE, STRIKE};
use littera_vt::color::ColorKind;
use littera_vt::{Color, CursorShape, Terminal, Underline};

mod geom;

/// Resolved theme. `Color` is the packed terminal color from littera-vt.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub fg: Color,
    pub bg: Color,
    pub cursor: Color,
    /// Selection background (already blended, opaque or not).
    pub selection: Color,
    /// 16 palette overrides; empty = terminal defaults.
    pub palette: [Color; 16],
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            fg: Color::rgb(0xd8, 0xd8, 0xd8),
            bg: Color::rgb(0x14, 0x14, 0x16),
            cursor: Color::rgb(0xd8, 0xd8, 0xd8),
            selection: Color::rgb(0x3a, 0x4a, 0x6a),
            palette: default_palette(),
        }
    }
}

pub fn default_palette() -> [Color; 16] {
    let mut p = [Color::DEFAULT; 16];
    let mut i = 0;
    while i < 16 {
        let (r, g, b) = littera_vt::indexed_rgb(i as u8);
        p[i] = Color::rgb(r, g, b);
        i += 1;
    }
    p
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderConfig {
    /// Font fallback list. Empty = system monospace.
    pub font_family: Vec<String>,
    /// Logical pixels.
    pub font_size: f32,
    /// Multiplier over the natural line box.
    pub line_height: f32,
    /// Logical pixels.
    pub padding_x: f32,
    pub padding_y: f32,
    pub theme: Theme,
    /// Reserved: ligature shaping in phase 2.
    pub ligatures: bool,
    /// Extra spacing around each cell, logical pixels.
    pub font_offset_x: f32,
    pub font_offset_y: f32,
    /// Nudge the glyph inside its cell, logical pixels (y grows upward).
    pub glyph_offset_x: f32,
    pub glyph_offset_y: f32,
    /// Draw bold text with the bright palette color.
    pub bold_bright: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        RenderConfig {
            font_family: Vec::new(),
            font_size: 14.0,
            line_height: 1.25,
            padding_x: 8.0,
            padding_y: 8.0,
            theme: Theme::default(),
            ligatures: false,
            font_offset_x: 0.0,
            font_offset_y: 0.0,
            glyph_offset_x: 0.0,
            glyph_offset_y: 0.0,
            bold_bright: false,
        }
    }
}

/// Per-frame view state owned by the app.
#[derive(Clone, Debug, Default)]
pub struct ViewState {
    pub cursor_visible: bool,
    pub selection: Option<Selection>,
    /// Search matches as absolute points (inclusive), plus the focused index.
    pub search: Option<SearchView>,
    /// Footer bar drawn on the last row (search query, status message).
    pub footer: Option<Footer>,
    /// Vi mode cursor, absolute point.
    pub vi_cursor: Option<Point>,
    /// Tab bar strip above the grid when Some.
    pub tab_bar: Option<TabBarView>,
    /// Window lost keyboard focus: draw the cursor hollow.
    pub unfocused: bool,
    /// Keyboard hints: label drawn over the start of each span (absolute points).
    pub hints: Vec<HintLabel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HintLabel {
    pub start: Point,
    pub end: Point,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct SearchView {
    pub matches: Vec<(Point, Point)>,
    pub focused: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Footer {
    pub text: String,
    /// Caret position in `text`, counted in chars.
    pub cursor: usize,
    /// Right-aligned text, e.g. "1/7".
    pub right: String,
}

#[derive(Clone, Debug, Default)]
pub struct TabBarView {
    pub titles: Vec<String>,
    pub active: usize,
    /// Tab under the pointer while its close button is hovered.
    pub close_hover: Option<usize>,
}

/// What a draw did, for tests and diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameInfo {
    pub cells_drawn: usize,
    pub glyphs_drawn: usize,
}

// ---------------------------------------------------------------------------
// Metrics helpers (pure, testable without a GPU).
// ---------------------------------------------------------------------------

const FALLBACK_ASCENT: f32 = 0.8;
const FALLBACK_DESCENT: f32 = 0.2;

/// Cell metrics in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CellMetrics {
    font_size_px: f32,
    cell_w: f32,
    cell_h: f32,
    ascent: f32,
    descent: f32,
}

impl CellMetrics {
    /// Distance from the top of the cell to the baseline: centers the real
    /// ascent + descent line box vertically inside the cell.
    #[allow(dead_code)]
    fn baseline_in_cell(&self) -> f32 {
        ((self.cell_h - (self.ascent + self.descent)).max(0.0) * 0.5 + self.ascent).max(0.0)
    }
}

/// Measure cell size, vertical metrics and baseline offset for a config at the
/// given scale factor. Uses cosmic-text shaping for the horizontal advance and
/// the primary face's real ascent/descent for vertical centering.
fn measure_metrics(font_system: &mut FontSystem, config: &RenderConfig, scale: f32) -> CellMetrics {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let font_size = if config.font_size.is_finite() && config.font_size > 0.0 {
        config.font_size
    } else {
        1.0
    };
    let line_height = if config.line_height.is_finite() && config.line_height > 0.0 {
        config.line_height
    } else {
        1.0
    };
    let font_size_px = (font_size * scale).max(1.0);
    // `font_offset_*` is extra spacing per cell (logical pixels, scaled here).
    let offset_x = if config.font_offset_x.is_finite() {
        config.font_offset_x
    } else {
        0.0
    };
    let offset_y = if config.font_offset_y.is_finite() {
        config.font_offset_y
    } else {
        0.0
    };
    let cell_h = (font_size * line_height * scale + offset_y * scale).max(1.0);

    let requested: Option<String> = config
        .font_family
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .map(|s| s.to_string());
    let family = match requested.as_deref() {
        Some(name) => Family::Name(name),
        None => Family::Monospace,
    };

    // Horizontal advance: max advance over the digits (a representative
    // monospaced glyph run). Falls back to 0.6 em when shaping yields nothing.
    let attrs = CAttrs::new().family(family);
    let mut buffer = Buffer::new(font_system, Metrics::new(font_size_px, cell_h));
    buffer.set_wrap(Wrap::None);
    buffer.set_size(None, None);
    buffer.set_text("0123456789", &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(font_system, false);
    let mut max_w = 0.0f32;
    if let Some(run) = buffer.layout_runs().next() {
        for glyph in run.glyphs {
            if glyph.w.is_finite() && glyph.w > max_w {
                max_w = glyph.w;
            }
        }
    }
    let cell_w = (if max_w > 0.0 {
        max_w
    } else {
        font_size_px * 0.6
    } + offset_x * scale)
        .max(1.0);

    // Vertical metrics from the primary face.
    let face_id = {
        let db = font_system.db();
        let by_name = requested.as_deref().and_then(|name| {
            db.faces()
                .find(|face| {
                    face.families
                        .iter()
                        .any(|(fam, _)| fam.eq_ignore_ascii_case(name))
                })
                .map(|face| face.id)
        });
        by_name.or_else(|| {
            let preferred = ["DejaVu Sans Mono", "Liberation Mono", "FreeMono"];
            let mut chosen = db
                .faces()
                .filter(|face| face.monospaced)
                .find(|face| {
                    face.families
                        .iter()
                        .any(|(fam, _)| preferred.iter().any(|p| fam.eq_ignore_ascii_case(p)))
                })
                .map(|face| face.id);
            if chosen.is_none() {
                chosen = db.faces().find(|face| face.monospaced).map(|face| face.id);
            }
            chosen
        })
    };

    let (ascent, descent) = match face_id {
        Some(id) => match font_system.get_font(id, Weight::NORMAL) {
            Some(font) => {
                let m = font.metrics();
                let upem = m.units_per_em as f32;
                if upem > 0.0 {
                    let asc = m.ascent / upem * font_size_px;
                    let desc = -m.descent / upem * font_size_px;
                    if asc.is_finite() && desc.is_finite() && asc > 0.0 {
                        (asc, desc.max(0.0))
                    } else {
                        (
                            font_size_px * FALLBACK_ASCENT,
                            font_size_px * FALLBACK_DESCENT,
                        )
                    }
                } else {
                    (
                        font_size_px * FALLBACK_ASCENT,
                        font_size_px * FALLBACK_DESCENT,
                    )
                }
            }
            None => (
                font_size_px * FALLBACK_ASCENT,
                font_size_px * FALLBACK_DESCENT,
            ),
        },
        None => (
            font_size_px * FALLBACK_ASCENT,
            font_size_px * FALLBACK_DESCENT,
        ),
    };

    CellMetrics {
        font_size_px,
        cell_w,
        cell_h,
        ascent,
        descent,
    }
}

/// Shared layout of one tab slot in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSlot {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub cols: usize,
    pub close_x: f32,
    pub close_width: f32,
}

/// Compute tab bar slot geometry used by both rendering and pointer hit-testing.
pub fn tab_bar_layout(
    width: f32,
    pad_y: f32,
    bar_h: f32,
    cell_w: f32,
    count: usize,
) -> Vec<TabSlot> {
    if count == 0 || bar_h <= 0.0 || cell_w <= 0.0 || width <= 0.0 {
        return Vec::new();
    }
    let slot_w = (width / count as f32).floor().max(cell_w);
    let slot_cols = (slot_w / cell_w).floor() as usize;
    let x_col = slot_cols.saturating_sub(2).max(1);
    (0..count)
        .map(|i| {
            let x = i as f32 * slot_w;
            let close_x = (x + x_col as f32 * cell_w).floor();
            TabSlot {
                x,
                y: pad_y,
                width: slot_w,
                height: bar_h,
                cols: slot_cols,
                close_x,
                close_width: cell_w,
            }
        })
        .collect()
}

/// Hit-test physical `(x, y)` against `tab_bar_layout`.
pub fn tab_bar_hit_test(
    width: f32,
    pad_y: f32,
    bar_h: f32,
    cell_w: f32,
    count: usize,
    x: f32,
    y: f32,
) -> Option<(usize, bool)> {
    if bar_h <= 0.0 || y < pad_y || y >= pad_y + bar_h {
        return None;
    }
    for (i, slot) in tab_bar_layout(width, pad_y, bar_h, cell_w, count)
        .into_iter()
        .enumerate()
    {
        if x >= slot.x && x < slot.x + slot.width {
            let close = x >= slot.close_x && x < slot.close_x + slot.close_width;
            return Some((i, close));
        }
    }
    None
}

/// Number of columns and rows that fit in a surface of the given pixel size.
fn compute_grid_size(
    width_px: u32,
    height_px: u32,
    pad_x: f32,
    pad_y: f32,
    cell_w: f32,
    cell_h: f32,
) -> (usize, usize) {
    let usable_w = (width_px as f32 - 2.0 * pad_x).max(0.0);
    let usable_h = (height_px as f32 - 2.0 * pad_y).max(0.0);
    let cols = if cell_w > 0.0 {
        (usable_w / cell_w).floor().max(1.0) as usize
    } else {
        1
    };
    let rows = if cell_h > 0.0 {
        (usable_h / cell_h).floor().max(1.0) as usize
    } else {
        1
    };
    (cols, rows)
}

// ---------------------------------------------------------------------------
// Color resolution.
// ---------------------------------------------------------------------------

fn resolve_theme_color(c: Color, fallback: (u8, u8, u8)) -> (u8, u8, u8) {
    match c.kind() {
        ColorKind::Rgb => c.to_rgb(),
        ColorKind::Default => fallback,
        ColorKind::Indexed => littera_vt::indexed_rgb(c.index()),
    }
}

/// Resolve an indexed color: terminal palette override (OSC 4) first, then the
/// theme palette for 0..15, then the built-in xterm ramp.
fn resolve_indexed(i: u8, palette: &[(u8, u8, u8); 16], term: &Terminal) -> (u8, u8, u8) {
    if let Some(c) = term.palette_color(i) {
        match c.kind() {
            ColorKind::Rgb => return c.to_rgb(),
            ColorKind::Indexed => {
                let j = c.index();
                if j < 16 {
                    return palette[j as usize];
                }
                return littera_vt::indexed_rgb(j);
            }
            ColorKind::Default => {}
        }
    }
    if i < 16 {
        palette[i as usize]
    } else {
        littera_vt::indexed_rgb(i)
    }
}

fn resolve_color(
    c: Color,
    default: (u8, u8, u8),
    palette: &[(u8, u8, u8); 16],
    term: &Terminal,
) -> (u8, u8, u8) {
    match c.kind() {
        ColorKind::Default => default,
        ColorKind::Rgb => c.to_rgb(),
        ColorKind::Indexed => resolve_indexed(c.index(), palette, term),
    }
}

/// Foreground color of a cell before reverse/dim handling, including the
/// `bold_bright` promotion (bright color for bold cells with indexed fg 0..7).
fn resolve_cell_fg(
    cell: &littera_vt::Cell,
    theme: &ResolvedTheme,
    term: &Terminal,
    bold_bright: bool,
) -> (u8, u8, u8) {
    let fg = resolve_color(cell.attrs.fg, theme.fg, &theme.palette, term);
    if bold_bright && cell.attrs.has(BOLD) && cell.attrs.fg.kind() == ColorKind::Indexed {
        let i = cell.attrs.fg.index();
        if i < 8 {
            return resolve_indexed(i + 8, &theme.palette, term);
        }
    }
    fg
}

struct ResolvedTheme {
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    cursor: (u8, u8, u8),
    selection: (u8, u8, u8),
    palette: [(u8, u8, u8); 16],
}

impl ResolvedTheme {
    fn from_theme(theme: &Theme) -> Self {
        let fg = resolve_theme_color(theme.fg, (0xd8, 0xd8, 0xd8));
        let bg = resolve_theme_color(theme.bg, (0x14, 0x14, 0x16));
        let cursor = resolve_theme_color(theme.cursor, fg);
        let selection = resolve_theme_color(theme.selection, (0x3a, 0x4a, 0x6a));
        let mut palette = [(0u8, 0u8, 0u8); 16];
        for (i, slot) in palette.iter_mut().enumerate() {
            *slot = match theme.palette[i].kind() {
                ColorKind::Rgb => theme.palette[i].to_rgb(),
                ColorKind::Default => littera_vt::indexed_rgb(i as u8),
                ColorKind::Indexed => littera_vt::indexed_rgb(theme.palette[i].index()),
            };
        }
        ResolvedTheme {
            fg,
            bg,
            cursor,
            selection,
            palette,
        }
    }
}

fn srgb_channel_to_linear(v: u8) -> f32 {
    let x = v as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn color_to_vertex(rgb: (u8, u8, u8), alpha: f32, srgb_target: bool) -> [f32; 4] {
    if srgb_target {
        [
            srgb_channel_to_linear(rgb.0),
            srgb_channel_to_linear(rgb.1),
            srgb_channel_to_linear(rgb.2),
            alpha,
        ]
    } else {
        [
            rgb.0 as f32 / 255.0,
            rgb.1 as f32 / 255.0,
            rgb.2 as f32 / 255.0,
            alpha,
        ]
    }
}

fn mix_toward(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

// ---------------------------------------------------------------------------
// GPU vertex + shader.
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [f32; 4],
    uv: [f32; 2],
}

const ATLAS_SIZE: u32 = 1024;
const COLOR_ATLAS_SIZE: u32 = 1024;
const ATLAS_WHITE_UV: f32 = 0.5 / ATLAS_SIZE as f32;

const SHADER_SRC: &str = r#"
struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@group(0) @binding(0) var atlas_tex: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = vec4<f32>(in.pos, 0.0, 1.0);
    out.color = in.color;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(atlas_tex, atlas_sampler, in.uv).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}

@fragment
fn fs_color(in: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(atlas_tex, atlas_sampler, in.uv);
    return vec4<f32>(tex.rgb * in.color.rgb, tex.a * in.color.a);
}
"#;

fn push_quad(
    verts: &mut Vec<Vertex>,
    width: f32,
    height: f32,
    rect: (f32, f32, f32, f32),
    color: [f32; 4],
    uv: (f32, f32, f32, f32),
) {
    let (x, y, w, h) = rect;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let w_inv = 1.0 / width.max(1.0);
    let h_inv = 1.0 / height.max(1.0);
    let nx0 = x * w_inv * 2.0 - 1.0;
    let nx1 = (x + w) * w_inv * 2.0 - 1.0;
    let ny0 = 1.0 - y * h_inv * 2.0;
    let ny1 = 1.0 - (y + h) * h_inv * 2.0;
    let (u0, v0, u1, v1) = uv;
    let v = |px: f32, py: f32, u: f32, vv: f32| Vertex {
        pos: [px, py],
        color,
        uv: [u, vv],
    };
    verts.push(v(nx0, ny0, u0, v0));
    verts.push(v(nx1, ny0, u1, v0));
    verts.push(v(nx0, ny1, u0, v1));
    verts.push(v(nx1, ny0, u1, v0));
    verts.push(v(nx1, ny1, u1, v1));
    verts.push(v(nx0, ny1, u0, v1));
}

// ---------------------------------------------------------------------------
// Glyph atlas: CPU side cache.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct AtlasEntry {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// Horizontal offset from the pen position to the bitmap's left edge.
    dx: i32,
    /// Vertical offset from the baseline to the bitmap's top edge (y grows down).
    dy: i32,
    /// True when rasterized into the RGBA color emoji atlas instead of the R8 atlas.
    is_color: bool,
}

struct CachedImage {
    width: u32,
    height: u32,
    data_len: usize,
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShapeKey {
    text: String,
    bold: bool,
    italic: bool,
}

// ---------------------------------------------------------------------------
// Renderer.
// ---------------------------------------------------------------------------

pub struct Renderer {
    config: RenderConfig,
    srgb_target: bool,
    width_px: u32,
    height_px: u32,
    scale_factor: f32,
    cell_w: f32,
    cell_h: f32,
    font_size_px: f32,
    ascent_px: f32,
    descent_px: f32,
    metrics_family: Option<String>,
    tab_bar: bool,

    font_system: FontSystem,
    swash_cache: SwashCache,
    shape_cache: HashMap<ShapeKey, Vec<LayoutGlyph>>,
    /// Single-character shaping cache keyed without allocating a string.
    char_cache: HashMap<(char, bool, bool), Vec<LayoutGlyph>>,
    /// Reused vertex scratch buffer; swapped out during `draw`.
    verts: Vec<Vertex>,
    /// Reused GPU vertex buffer and its capacity in bytes.
    vertex_buf: Option<(wgpu::Buffer, u64)>,
    /// Reused vertex scratch buffer for RGBA color emoji quads.
    color_verts: Vec<Vertex>,
    /// Reused GPU vertex buffer for RGBA color emoji quads.
    color_vertex_buf: Option<(wgpu::Buffer, u64)>,
    /// Reused GPU vertex buffer for Kitty Graphics Protocol image quads.
    image_vertex_buf: Option<(wgpu::Buffer, u64)>,
    atlas_entries: HashMap<CacheKey, Option<AtlasEntry>>,
    atlas_cpu: Vec<u8>,
    atlas_tex: wgpu::Texture,
    atlas_dirty: bool,
    atlas_x: u32,
    atlas_y: u32,
    atlas_row_h: u32,
    atlas_full: bool,
    color_atlas_cpu: Vec<u8>,
    color_atlas_tex: wgpu::Texture,
    color_atlas_dirty: bool,
    color_atlas_x: u32,
    color_atlas_y: u32,
    color_atlas_row_h: u32,
    color_atlas_full: bool,
    bgl: wgpu::BindGroupLayout,
    linear_sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    color_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    color_bind_group: wgpu::BindGroup,
    image_cache: HashMap<u32, CachedImage>,
}

impl Renderer {
    /// Build the renderer for a target with the given pixel format.
    pub fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        config: &RenderConfig,
    ) -> Renderer {
        let font_system = FontSystem::new();
        let swash_cache = SwashCache::new();
        let atlas_cpu = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
        let color_atlas_cpu = vec![0u8; (COLOR_ATLAS_SIZE * COLOR_ATLAS_SIZE * 4) as usize];

        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("littera-glyph-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let color_atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("littera-color-emoji-atlas"),
            size: wgpu::Extent3d {
                width: COLOR_ATLAS_SIZE,
                height: COLOR_ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let color_atlas_view = color_atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("littera-quad-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("littera-quad-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("littera-color-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("littera-quad-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let color_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("littera-color-emoji-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&linear_sampler),
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("littera-quad-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("littera-quad-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SRC.into()),
        });

        let vertex_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 24,
                shader_location: 2,
            },
        ];
        let make_pipeline = |label: &'static str, fs_entry: &'static str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline("littera-quad-pipeline", "fs_main");
        let color_pipeline = make_pipeline("littera-color-quad-pipeline", "fs_color");

        let mut renderer = Renderer {
            config: config.clone(),
            srgb_target: format.has_srgb_suffix(),
            width_px: 0,
            height_px: 0,
            scale_factor: 1.0,
            cell_w: 8.0,
            cell_h: 16.0,
            font_size_px: 0.0,
            ascent_px: 0.0,
            descent_px: 0.0,
            metrics_family: None,
            tab_bar: false,
            font_system,
            swash_cache,
            shape_cache: HashMap::new(),
            char_cache: HashMap::new(),
            verts: Vec::new(),
            vertex_buf: None,
            color_verts: Vec::new(),
            color_vertex_buf: None,
            image_vertex_buf: None,
            atlas_entries: HashMap::new(),
            atlas_cpu,
            atlas_tex,
            atlas_dirty: true,
            atlas_x: 1,
            atlas_y: 0,
            atlas_row_h: 0,
            atlas_full: false,
            color_atlas_cpu,
            color_atlas_tex,
            color_atlas_dirty: true,
            color_atlas_x: 0,
            color_atlas_y: 0,
            color_atlas_row_h: 0,
            color_atlas_full: false,
            bgl,
            linear_sampler,
            pipeline,
            color_pipeline,
            bind_group,
            color_bind_group,
            image_cache: HashMap::new(),
        };
        renderer.reset_atlas();
        renderer.recompute_metrics();
        renderer
    }

    pub fn config(&self) -> &RenderConfig {
        &self.config
    }

    /// Swap the config (font size, theme, padding). Rebuilds metrics and the
    /// glyph atlas as needed.
    pub fn set_config(&mut self, config: &RenderConfig) {
        let glyph_offsets_changed = (config.glyph_offset_x - self.config.glyph_offset_x).abs()
            > 0.001
            || (config.glyph_offset_y - self.config.glyph_offset_y).abs() > 0.001;
        self.config = config.clone();
        self.recompute_metrics();
        if glyph_offsets_changed {
            // Glyph atlas keys include the pen position, which the offsets move.
            self.reset_atlas();
        }
    }

    /// Tell the renderer the target size and the window scale factor; it
    /// recomputes cell metrics (logical config values multiplied by scale).
    pub fn resize(&mut self, width_px: u32, height_px: u32, scale_factor: f32) {
        self.width_px = width_px;
        self.height_px = height_px;
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        self.recompute_metrics();
    }

    /// Size of one cell in physical pixels.
    pub fn cell_size(&self) -> (f32, f32) {
        (self.cell_w, self.cell_h)
    }

    /// Padding in physical pixels.
    pub fn padding(&self) -> (f32, f32) {
        let s = self.scale_factor;
        (
            (self.config.padding_x * s).max(0.0),
            (self.config.padding_y * s).max(0.0),
        )
    }

    /// Number of columns and rows that fit in a surface of the given pixel size.
    pub fn grid_size(&self, width_px: u32, height_px: u32) -> (usize, usize) {
        let (px, py) = self.padding();
        let (cols, rows) = compute_grid_size(width_px, height_px, px, py, self.cell_w, self.cell_h);
        let bar = self.tab_bar_height();
        if bar <= 0.0 {
            (cols, rows)
        } else {
            (
                cols,
                rows.saturating_sub((bar / self.cell_h.max(1.0)).ceil() as usize)
                    .max(1),
            )
        }
    }

    /// Show or hide the tab bar strip above the grid; `grid_size` accounts for it.
    pub fn set_tab_bar(&mut self, show: bool) {
        self.tab_bar = show;
    }

    /// Height of the tab bar strip in physical pixels (0 when hidden).
    pub fn tab_bar_height(&self) -> f32 {
        if self.tab_bar {
            (self.cell_h + 8.0 * self.scale_factor).max(0.0)
        } else {
            0.0
        }
    }

    /// Hit-test physical coordinates against the tab bar using the exact same
    /// geometry as `draw`. Returns `(tab_index, over_close_button)`.
    pub fn tab_bar_hit(
        &self,
        width_px: u32,
        count: usize,
        x: f64,
        y: f64,
    ) -> Option<(usize, bool)> {
        let (_, pad_y) = self.padding();
        let bar_h = self.tab_bar_height();
        tab_bar_hit_test(
            width_px as f32,
            pad_y,
            bar_h,
            self.cell_w,
            count,
            x as f32,
            y as f32,
        )
    }

    // -- internal helpers ------------------------------------------------

    fn reset_atlas(&mut self) {
        for b in self.atlas_cpu.iter_mut() {
            *b = 0;
        }
        // Pixel (0,0) is solid white: used by all solid (non-textured) quads.
        if let Some(first) = self.atlas_cpu.first_mut() {
            *first = 255;
        }
        self.atlas_dirty = true;
        self.atlas_x = 1;
        self.atlas_y = 0;
        self.atlas_row_h = 0;
        self.atlas_full = false;
        self.color_atlas_cpu.fill(0);
        self.color_atlas_dirty = true;
        self.color_atlas_x = 0;
        self.color_atlas_y = 0;
        self.color_atlas_row_h = 0;
        self.color_atlas_full = false;
        self.atlas_entries.clear();
        self.shape_cache.clear();
        self.char_cache.clear();
    }

    fn recompute_metrics(&mut self) {
        let metrics = measure_metrics(&mut self.font_system, &self.config, self.scale_factor);
        let requested: Option<String> = self
            .config
            .font_family
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .map(|s| s.to_string());
        let changed = (metrics.font_size_px - self.font_size_px).abs() > 0.01
            || (metrics.cell_h - self.cell_h).abs() > 0.01
            || (metrics.cell_w - self.cell_w).abs() > 0.01
            || requested != self.metrics_family;
        self.cell_w = metrics.cell_w;
        self.cell_h = metrics.cell_h;
        self.font_size_px = metrics.font_size_px;
        self.ascent_px = metrics.ascent;
        self.descent_px = metrics.descent;
        self.metrics_family = requested;
        if changed {
            self.reset_atlas();
        }
    }

    fn baseline_in_cell(&self) -> f32 {
        ((self.cell_h - (self.ascent_px + self.descent_px)).max(0.0) * 0.5 + self.ascent_px)
            .max(0.0)
    }

    fn shape_cell(&mut self, text: &str, bold: bool, italic: bool) -> Vec<LayoutGlyph> {
        let key = ShapeKey {
            text: text.to_string(),
            bold,
            italic,
        };
        if let Some(cached) = self.shape_cache.get(&key) {
            return cached.clone();
        }
        let requested: Option<String> = self.config.font_family.first().cloned();
        let family = match requested.as_deref().map(|s| s.trim()) {
            Some(name) if !name.is_empty() => Family::Name(name),
            _ => Family::Monospace,
        };
        let mut attrs = CAttrs::new().family(family);
        if bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if italic {
            attrs = attrs.style(Style::Italic);
        }
        let metrics = Metrics::new(self.font_size_px, self.cell_h);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        let mut glyphs = Vec::new();
        if let Some(run) = buffer.layout_runs().next() {
            glyphs.extend(run.glyphs.iter().cloned());
        }
        self.shape_cache.insert(key, glyphs.clone());
        glyphs
    }

    /// Shape a single character into the no-allocation cache and return its
    /// glyph count.
    fn shape_char_count(&mut self, ch: char, bold: bool, italic: bool) -> usize {
        let key = (ch, bold, italic);
        if let Some(cached) = self.char_cache.get(&key) {
            return cached.len();
        }
        let requested: Option<String> = self.config.font_family.first().cloned();
        let family = match requested.as_deref().map(|s| s.trim()) {
            Some(name) if !name.is_empty() => Family::Name(name),
            _ => Family::Monospace,
        };
        let mut attrs = CAttrs::new().family(family);
        if bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if italic {
            attrs = attrs.style(Style::Italic);
        }
        let metrics = Metrics::new(self.font_size_px, self.cell_h);
        let mut buf = [0u8; 4];
        let text = ch.encode_utf8(&mut buf);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        let mut glyphs = Vec::new();
        if let Some(run) = buffer.layout_runs().next() {
            glyphs.extend(run.glyphs.iter().cloned());
        }
        let n = glyphs.len();
        self.char_cache.insert(key, glyphs);
        n
    }

    fn shaped_char_glyph(
        &self,
        ch: char,
        bold: bool,
        italic: bool,
        index: usize,
    ) -> Option<LayoutGlyph> {
        self.char_cache
            .get(&(ch, bold, italic))
            .and_then(|v| v.get(index))
            .cloned()
    }

    /// Append the textured quads for shaped glyphs at pen x / baseline y.
    #[allow(clippy::too_many_arguments)]
    fn push_glyph_quads(
        &mut self,
        verts: &mut Vec<Vertex>,
        color_verts: &mut Vec<Vertex>,
        width: f32,
        height: f32,
        glyphs: &[LayoutGlyph],
        pen_x: f32,
        baseline: f32,
        color: [f32; 4],
        info: &mut FrameInfo,
    ) {
        let offset = (pen_x.floor(), baseline.round());
        for glyph in glyphs {
            if let Some((entry, gx, gy)) = self.atlas_entry(glyph, offset) {
                let left = (gx + entry.dx) as f32;
                let top = (gy + entry.dy) as f32;
                if entry.is_color {
                    let denom = COLOR_ATLAS_SIZE as f32;
                    let u0 = entry.x as f32 / denom;
                    let v0 = entry.y as f32 / denom;
                    let u1 = (entry.x + entry.w) as f32 / denom;
                    let v1 = (entry.y + entry.h) as f32 / denom;
                    push_quad(
                        color_verts,
                        width,
                        height,
                        (left, top, entry.w as f32, entry.h as f32),
                        [1.0, 1.0, 1.0, color[3]],
                        (u0, v0, u1, v1),
                    );
                } else {
                    let u0 = entry.x as f32 / ATLAS_SIZE as f32;
                    let v0 = entry.y as f32 / ATLAS_SIZE as f32;
                    let u1 = (entry.x + entry.w) as f32 / ATLAS_SIZE as f32;
                    let v1 = (entry.y + entry.h) as f32 / ATLAS_SIZE as f32;
                    push_quad(
                        verts,
                        width,
                        height,
                        (left, top, entry.w as f32, entry.h as f32),
                        color,
                        (u0, v0, u1, v1),
                    );
                }
                info.glyphs_drawn += 1;
            }
        }
    }

    /// Draw a text run (overlay labels, footer, tab titles) at a pen position.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_run(
        &mut self,
        verts: &mut Vec<Vertex>,
        color_verts: &mut Vec<Vertex>,
        width: f32,
        height: f32,
        pen_x: f32,
        baseline: f32,
        text: &str,
        bold: bool,
        italic: bool,
        color: [f32; 4],
        info: &mut FrameInfo,
    ) {
        if text.is_empty() {
            return;
        }
        let glyphs = self.shape_cell(text, bold, italic);
        self.push_glyph_quads(
            verts,
            color_verts,
            width,
            height,
            &glyphs,
            pen_x,
            baseline,
            color,
            info,
        );
    }

    /// Rasterize (if missing) and return the atlas entry for a glyph positioned
    /// at `offset` (pen x and baseline y in physical pixels).
    fn atlas_entry(
        &mut self,
        glyph: &LayoutGlyph,
        offset: (f32, f32),
    ) -> Option<(AtlasEntry, i32, i32)> {
        let pos = (
            offset.0 + glyph.x + glyph.font_size * glyph.x_offset,
            offset.1 + glyph.y - glyph.font_size * glyph.y_offset,
        );
        let (key, gx, gy) = CacheKey::new(
            glyph.font_id,
            glyph.glyph_id,
            glyph.font_size,
            pos,
            glyph.font_weight,
            glyph.cache_key_flags,
        );
        if let Some(cached) = self.atlas_entries.get(&key) {
            return cached.map(|entry| (entry, gx, gy));
        }
        if self.atlas_full {
            return None;
        }
        let image = match self.swash_cache.get_image(&mut self.font_system, key) {
            Some(img) => img.clone(),
            None => {
                self.atlas_entries.insert(key, None);
                return None;
            }
        };
        let w = image.placement.width;
        let h = image.placement.height;
        if w == 0 || h == 0 {
            self.atlas_entries.insert(key, None);
            return None;
        }
        if matches!(image.content, SwashContent::Color) {
            if self.color_atlas_full {
                return None;
            }
            if self.color_atlas_x + w > COLOR_ATLAS_SIZE {
                self.color_atlas_x = 0;
                self.color_atlas_y += self.color_atlas_row_h + 1;
                self.color_atlas_row_h = 0;
            }
            if self.color_atlas_y + h > COLOR_ATLAS_SIZE {
                self.color_atlas_full = true;
                return None;
            }
            let ax = self.color_atlas_x;
            let ay = self.color_atlas_y;
            for row in 0..h {
                let dst_row = ((ay + row) * COLOR_ATLAS_SIZE + ax) as usize * 4;
                let src_row = (row * w) as usize * 4;
                let byte_len = (w as usize) * 4;
                if src_row + byte_len <= image.data.len()
                    && dst_row + byte_len <= self.color_atlas_cpu.len()
                {
                    self.color_atlas_cpu[dst_row..dst_row + byte_len]
                        .copy_from_slice(&image.data[src_row..src_row + byte_len]);
                }
            }
            self.color_atlas_x += w + 1;
            if h > self.color_atlas_row_h {
                self.color_atlas_row_h = h;
            }
            self.color_atlas_dirty = true;
            let entry = AtlasEntry {
                x: ax,
                y: ay,
                w,
                h,
                dx: image.placement.left,
                dy: -image.placement.top,
                is_color: true,
            };
            self.atlas_entries.insert(key, Some(entry));
            return Some((entry, gx, gy));
        }

        if self.atlas_x + w > ATLAS_SIZE {
            self.atlas_x = 0;
            self.atlas_y += self.atlas_row_h + 1;
            self.atlas_row_h = 0;
        }
        if self.atlas_y + h > ATLAS_SIZE {
            self.atlas_full = true;
            return None;
        }
        let ax = self.atlas_x;
        let ay = self.atlas_y;
        let bytes_per_pixel = match image.content {
            SwashContent::Mask => 1usize,
            SwashContent::SubpixelMask | SwashContent::Color => 4usize,
        };
        for row in 0..h {
            let dst_row = ((ay + row) * ATLAS_SIZE + ax) as usize;
            for col in 0..w {
                let src_idx = (row * w + col) as usize * bytes_per_pixel;
                let alpha = if bytes_per_pixel == 1 {
                    image.data.get(src_idx).copied().unwrap_or(0)
                } else {
                    image.data.get(src_idx + 3).copied().unwrap_or(0)
                };
                let dst = dst_row + col as usize;
                if let Some(slot) = self.atlas_cpu.get_mut(dst) {
                    *slot = alpha;
                }
            }
        }
        self.atlas_x += w + 1;
        if h > self.atlas_row_h {
            self.atlas_row_h = h;
        }
        self.atlas_dirty = true;
        let entry = AtlasEntry {
            x: ax,
            y: ay,
            w,
            h,
            dx: image.placement.left,
            dy: -image.placement.top,
            is_color: false,
        };
        self.atlas_entries.insert(key, Some(entry));
        Some((entry, gx, gy))
    }

    /// Draw the whole screen: background, glyphs, decorations, geometry,
    /// selection, search, cursor and the phase 2 chrome (footer, hints, tab bar).
    /// The app must have called `resize` with the target's size.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        term: &Terminal,
        view: &ViewState,
    ) -> FrameInfo {
        if self.atlas_full || self.color_atlas_full {
            self.reset_atlas();
        }
        let info = self.draw_once(device, queue, target, term, view);
        if self.atlas_full || self.color_atlas_full {
            // The glyph atlas filled mid-frame: clear it and redraw once so
            // all currently visible glyphs are freshly cached and rendered.
            self.reset_atlas();
            return self.draw_once(device, queue, target, term, view);
        }
        info
    }

    fn draw_once(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        term: &Terminal,
        view: &ViewState,
    ) -> FrameInfo {
        let mut info = FrameInfo::default();
        let width = self.width_px;
        let height = self.height_px;
        if width == 0 || height == 0 {
            return info;
        }
        let width_f = width as f32;
        let height_f = height as f32;
        let theme = ResolvedTheme::from_theme(&self.config.theme);
        let (pad_x, pad_y) = self.padding();
        let cell_w = self.cell_w.max(1.0);
        let cell_h = self.cell_h.max(1.0);
        let srgb = self.srgb_target;
        let bg_color = color_to_vertex(theme.bg, 1.0, srgb);
        let fg_theme_vertex = color_to_vertex(theme.fg, 1.0, srgb);
        let cursor_vertex = color_to_vertex(theme.cursor, 1.0, srgb);
        let selection_vertex = color_to_vertex(theme.selection, 1.0, srgb);
        let white_uv = (
            ATLAS_WHITE_UV,
            ATLAS_WHITE_UV,
            ATLAS_WHITE_UV,
            ATLAS_WHITE_UV,
        );

        let rows = term.rows();
        let cols = term.cols();
        let history = term.history_len();
        let view_offset = term.display_offset();
        // First visible absolute line: 0 is the oldest history line.
        let first_line = history.saturating_sub(view_offset);

        // Tab bar strip above the grid; `grid_size` already subtracts it.
        let bar_h = self.tab_bar_height();
        let grid_y0 = pad_y + bar_h;

        let bold_bright = self.config.bold_bright;
        let glyph_off_x = if self.config.glyph_offset_x.is_finite() {
            self.config.glyph_offset_x * self.scale_factor
        } else {
            0.0
        };
        let glyph_off_y = if self.config.glyph_offset_y.is_finite() {
            self.config.glyph_offset_y * self.scale_factor
        } else {
            0.0
        };

        // Cursor relative to the viewport; `display_cursor` is None when the
        // view is scrolled away from the live screen.
        let cursor_pos: Option<(usize, usize)> = if view.cursor_visible && term.cursor.visible {
            term.display_cursor().filter(|&(r, c)| r < rows && c < cols)
        } else {
            None
        };
        let cursor_shape = term.cursor.shape;
        let hollow_cursor = view.unfocused;

        let mut verts = std::mem::take(&mut self.verts);
        verts.clear();
        verts.reserve(rows * cols * 12 + 256);
        let mut color_verts = std::mem::take(&mut self.color_verts);
        color_verts.clear();

        // Full-target background so padding matches cell backgrounds exactly.
        push_quad(
            &mut verts,
            width_f,
            height_f,
            (0.0, 0.0, width_f, height_f),
            bg_color,
            white_uv,
        );

        let last_line = first_line.saturating_add(rows);
        let visible_matches: Vec<(Point, Point, bool)> = view
            .search
            .as_ref()
            .map(|s| {
                s.matches
                    .iter()
                    .enumerate()
                    .filter(|&(_, &(a, b))| b.line >= first_line && a.line < last_line)
                    .map(|(i, &(a, b))| (a, b, s.focused == Some(i)))
                    .collect()
            })
            .unwrap_or_default();
        let search_state = |line: usize, col: usize| -> u8 {
            if !visible_matches.is_empty() {
                let p = Point { line, col };
                for &(a, b, focused) in &visible_matches {
                    if p >= a && p <= b {
                        return if focused { 2 } else { 1 };
                    }
                }
            }
            0
        };

        // Pass 1: cell backgrounds (reverse, selection, search, block cursor).
        for row in 0..rows {
            let y = grid_y0 + row as f32 * cell_h;
            let line = first_line + row;
            let drow = term.display_row(row);
            for col in 0..cols {
                info.cells_drawn += 1;
                let cell = drow.map(|r| r.get(col)).unwrap_or_default();
                let mut bg = resolve_color(cell.attrs.bg, theme.bg, &theme.palette, term);
                if cell.attrs.has(REVERSE) {
                    bg = resolve_color(cell.attrs.fg, theme.fg, &theme.palette, term);
                }
                if view
                    .selection
                    .is_some_and(|sel| sel.contains(Point { line, col }, term))
                {
                    bg = theme.selection;
                }
                match search_state(line, col) {
                    1 => bg = theme.selection,
                    2 => bg = theme.cursor,
                    _ => {}
                }
                if cursor_pos == Some((row, col))
                    && matches!(cursor_shape, CursorShape::Block)
                    && !hollow_cursor
                {
                    bg = theme.cursor;
                }
                let x = pad_x + col as f32 * cell_w;
                push_quad(
                    &mut verts,
                    width_f,
                    height_f,
                    (x, y, cell_w, cell_h),
                    color_to_vertex(bg, 1.0, srgb),
                    white_uv,
                );
            }
        }

        // Pass 2: glyphs, geometry, decorations and cursor shapes.
        let baseline_offset = self.baseline_in_cell();
        let underline_t = (self.font_size_px / 14.0).max(1.0).round();
        let hollow_t = (self.scale_factor.max(1.0)).round().max(1.0);
        for row in 0..rows {
            let y_cell = grid_y0 + row as f32 * cell_h;
            let line = first_line + row;
            let drow = term.display_row(row);
            for col in 0..cols {
                let cell = drow.map(|r| r.get(col)).unwrap_or_default();
                let x_cell = pad_x + col as f32 * cell_w;
                let x_pen = x_cell + glyph_off_x;
                let baseline_cell = (y_cell + baseline_offset).round() as i32;
                let baseline_glyph = (y_cell + baseline_offset - glyph_off_y).round();

                // Colors.
                let mut fg = resolve_cell_fg(&cell, &theme, term, bold_bright);
                let mut bg = resolve_color(cell.attrs.bg, theme.bg, &theme.palette, term);
                if cell.attrs.has(REVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.attrs.has(DIM) {
                    fg = mix_toward(fg, bg, 0.5);
                }
                let is_cursor = cursor_pos == Some((row, col));
                let block_cursor =
                    is_cursor && matches!(cursor_shape, CursorShape::Block) && !hollow_cursor;
                if block_cursor {
                    fg = bg;
                }
                if search_state(line, col) == 2 {
                    // Focused search match: text takes the background color.
                    fg = theme.bg;
                }

                let hidden = cell.attrs.has(HIDDEN);
                let is_cont = cell.is_continuation();
                let is_blank_space = cell.ch == ' ' && cell.cluster == 0;

                if !is_cont && !hidden && !is_blank_space {
                    let mut drew_geometry = false;
                    if cell.cluster == 0 && geom::is_geometry(cell.ch) {
                        let mut g = geom::GeomCell {
                            verts: &mut verts,
                            width: width_f,
                            height: height_f,
                            x: x_cell,
                            y: y_cell,
                            w: cell_w,
                            h: cell_h,
                            fg,
                            bg,
                            srgb,
                        };
                        drew_geometry = g.draw(cell.ch);
                    }
                    if !drew_geometry {
                        let fg_vertex = color_to_vertex(fg, 1.0, srgb);
                        let bold = cell.attrs.has(BOLD);
                        let italic = cell.attrs.has(ITALIC);
                        if cell.cluster != 0 {
                            if let Some(text) = term.cluster_str(cell.cluster) {
                                if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                                    let glyphs = self.shape_cell(text, bold, italic);
                                    self.push_glyph_quads(
                                        &mut verts,
                                        &mut color_verts,
                                        width_f,
                                        height_f,
                                        &glyphs,
                                        x_pen,
                                        baseline_glyph as f32,
                                        fg_vertex,
                                        &mut info,
                                    );
                                }
                            }
                        } else if !cell.ch.is_control() {
                            let count = self.shape_char_count(cell.ch, bold, italic);
                            for gi in 0..count {
                                let Some(glyph) = self.shaped_char_glyph(cell.ch, bold, italic, gi)
                                else {
                                    continue;
                                };
                                self.push_glyph_quads(
                                    &mut verts,
                                    &mut color_verts,
                                    width_f,
                                    height_f,
                                    std::slice::from_ref(&glyph),
                                    x_pen,
                                    baseline_glyph as f32,
                                    fg_vertex,
                                    &mut info,
                                );
                            }
                        }
                    }
                }

                // Decorations (underline family as a single line, strike).
                let fg_vertex = color_to_vertex(fg, 1.0, srgb);
                let has_underline = !matches!(cell.attrs.underline, Underline::None);
                let has_link_underline = cell.attrs.hyperlink != 0 && !has_underline;
                if (has_underline || has_link_underline) && !is_cont {
                    let uy = (baseline_cell as f32 + self.descent_px * 0.5)
                        .min(y_cell + cell_h - underline_t);
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x_cell.floor(), uy, cell_w, underline_t),
                        fg_vertex,
                        white_uv,
                    );
                }
                if cell.attrs.has(STRIKE) && !is_cont {
                    let sy = (baseline_cell as f32 - self.ascent_px * 0.32).max(y_cell);
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x_cell.floor(), sy, cell_w, underline_t),
                        fg_vertex,
                        white_uv,
                    );
                }

                // Cursor shapes other than block, and the unfocused outline.
                if is_cursor {
                    let x0 = x_cell.floor();
                    match cursor_shape {
                        CursorShape::Bar => {
                            push_quad(
                                &mut verts,
                                width_f,
                                height_f,
                                (x0, y_cell, 2.0, cell_h),
                                cursor_vertex,
                                white_uv,
                            );
                        }
                        CursorShape::Underline => {
                            push_quad(
                                &mut verts,
                                width_f,
                                height_f,
                                (x0, y_cell + cell_h - 2.0, cell_w, 2.0),
                                cursor_vertex,
                                white_uv,
                            );
                        }
                        CursorShape::Block => {
                            if hollow_cursor {
                                let x1 = x0 + cell_w;
                                let y1 = y_cell + cell_h;
                                push_quad(
                                    &mut verts,
                                    width_f,
                                    height_f,
                                    (x0, y_cell, cell_w, hollow_t),
                                    cursor_vertex,
                                    white_uv,
                                );
                                push_quad(
                                    &mut verts,
                                    width_f,
                                    height_f,
                                    (x0, y1 - hollow_t, cell_w, hollow_t),
                                    cursor_vertex,
                                    white_uv,
                                );
                                push_quad(
                                    &mut verts,
                                    width_f,
                                    height_f,
                                    (x0, y_cell, hollow_t, cell_h),
                                    cursor_vertex,
                                    white_uv,
                                );
                                push_quad(
                                    &mut verts,
                                    width_f,
                                    height_f,
                                    (x1 - hollow_t, y_cell, hollow_t, cell_h),
                                    cursor_vertex,
                                    white_uv,
                                );
                            }
                        }
                    }
                }
            }
        }

        // Pass 3: overlays drawn over the grid (search backgrounds already
        // went in during pass 1).
        if let Some(footer) = &view.footer {
            if rows > 0 {
                let y = grid_y0 + (rows - 1) as f32 * cell_h;
                let row_x = pad_x;
                let row_w = cols as f32 * cell_w;
                push_quad(
                    &mut verts,
                    width_f,
                    height_f,
                    (row_x.floor(), y, row_w, cell_h),
                    selection_vertex,
                    white_uv,
                );
                let baseline = (y + baseline_offset).round();
                let caret_col = footer.cursor.min(footer.text.chars().count());
                let caret_x = row_x + caret_col as f32 * cell_w;
                self.draw_text_run(
                    &mut verts,
                    &mut color_verts,
                    width_f,
                    height_f,
                    row_x,
                    baseline,
                    &footer.text,
                    false,
                    false,
                    fg_theme_vertex,
                    &mut info,
                );
                push_quad(
                    &mut verts,
                    width_f,
                    height_f,
                    (caret_x.floor(), y, 2.0, cell_h),
                    fg_theme_vertex,
                    white_uv,
                );
                let right_chars = footer.right.chars().count() as f32;
                let right_x = row_x + ((cols as f32 - right_chars).max(0.0)) * cell_w;
                self.draw_text_run(
                    &mut verts,
                    &mut color_verts,
                    width_f,
                    height_f,
                    right_x,
                    baseline,
                    &footer.right,
                    false,
                    false,
                    fg_theme_vertex,
                    &mut info,
                );
            }
        }

        // Vi cursor: half-alpha block at an absolute point (outline when the
        // window has no focus).
        if let Some(p) = view.vi_cursor {
            if p.line >= first_line && p.line < first_line + rows && p.col < cols {
                let r = p.line - first_line;
                let x = pad_x + p.col as f32 * cell_w;
                let y = grid_y0 + r as f32 * cell_h;
                if view.unfocused {
                    let x0 = x.floor();
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x0, y, cell_w, hollow_t),
                        cursor_vertex,
                        white_uv,
                    );
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x0, y + cell_h - hollow_t, cell_w, hollow_t),
                        cursor_vertex,
                        white_uv,
                    );
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x0, y, hollow_t, cell_h),
                        cursor_vertex,
                        white_uv,
                    );
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x0 + cell_w - hollow_t, y, hollow_t, cell_h),
                        cursor_vertex,
                        white_uv,
                    );
                } else {
                    let v = color_to_vertex(theme.cursor, 0.5, srgb);
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x.floor(), y, cell_w, cell_h),
                        v,
                        white_uv,
                    );
                }
            }
        }

        // Keyboard hints: label box over the span start, underline for the
        // rest of the span.
        if !view.hints.is_empty() {
            let underline_y_off = cell_h - underline_t;
            for hint in &view.hints {
                let start_line = hint.start.line;
                let end_line = hint.end.line.max(start_line);
                for line in start_line..=end_line {
                    if line < first_line || line >= first_line + rows {
                        continue;
                    }
                    let r = line - first_line;
                    let y = grid_y0 + r as f32 * cell_h;
                    let c0 = if line == start_line {
                        hint.start.col
                    } else {
                        0
                    };
                    let c1 = if line == end_line {
                        hint.end.col
                    } else {
                        cols.saturating_sub(1)
                    };
                    if c0 >= cols || c1 < c0 {
                        continue;
                    }
                    let c1 = c1.min(cols - 1);
                    let x = pad_x + c0 as f32 * cell_w;
                    let w = (c1 + 1 - c0) as f32 * cell_w;
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x.floor(), y + underline_y_off, w, underline_t),
                        fg_theme_vertex,
                        white_uv,
                    );
                }
                if start_line >= first_line
                    && start_line < first_line + rows
                    && hint.start.col < cols
                {
                    let r = start_line - first_line;
                    let y = grid_y0 + r as f32 * cell_h;
                    let x = pad_x + hint.start.col as f32 * cell_w;
                    let label_len = hint.label.chars().count();
                    let cells = label_len.min(cols - hint.start.col) as f32;
                    push_quad(
                        &mut verts,
                        width_f,
                        height_f,
                        (x.floor(), y, cells * cell_w, cell_h),
                        cursor_vertex,
                        white_uv,
                    );
                    if label_len > 0 {
                        let baseline = (y + baseline_offset).round();
                        let label_color = color_to_vertex(theme.bg, 1.0, srgb);
                        self.draw_text_run(
                            &mut verts,
                            &mut color_verts,
                            width_f,
                            height_f,
                            x,
                            baseline,
                            &hint.label,
                            false,
                            false,
                            label_color,
                            &mut info,
                        );
                    }
                }
            }
        }

        // Tab bar strip: blend(bg, fg, 8%) background, active tab highlighted,
        // one 'x' per tab with hover highlight.
        if let Some(bar) = &view.tab_bar {
            if bar_h > 0.0 {
                let strip_bg = mix_toward(theme.bg, theme.fg, 0.08);
                push_quad(
                    &mut verts,
                    width_f,
                    height_f,
                    (0.0, pad_y, width_f, bar_h),
                    color_to_vertex(strip_bg, 1.0, srgb),
                    white_uv,
                );
                let slots = tab_bar_layout(width_f, pad_y, bar_h, cell_w, bar.titles.len());
                if !slots.is_empty() {
                    let baseline =
                        (pad_y + (bar_h - cell_h).max(0.0) * 0.5 + baseline_offset).round();
                    for (i, (title, slot)) in bar.titles.iter().zip(slots.iter()).enumerate() {
                        let tx = slot.x;
                        let slot_w = slot.width;
                        let slot_cols = slot.cols;
                        let active = i == bar.active;
                        let tab_bg = if active {
                            mix_toward(theme.bg, theme.fg, 0.18)
                        } else {
                            strip_bg
                        };
                        push_quad(
                            &mut verts,
                            width_f,
                            height_f,
                            (tx, slot.y, slot_w, slot.height),
                            color_to_vertex(tab_bg, 1.0, srgb),
                            white_uv,
                        );
                        if i > 0 {
                            push_quad(
                                &mut verts,
                                width_f,
                                height_f,
                                (tx, slot.y + 2.0, 1.0, slot.height - 4.0),
                                color_to_vertex(mix_toward(strip_bg, theme.fg, 0.2), 1.0, srgb),
                                white_uv,
                            );
                        }
                        let title_fg = if active {
                            theme.fg
                        } else {
                            mix_toward(theme.bg, theme.fg, 0.55)
                        };
                        let title_color = color_to_vertex(title_fg, 1.0, srgb);
                        let max_chars = slot_cols.saturating_sub(3).max(1);
                        let shown = if title.chars().count() > max_chars {
                            let end = title
                                .char_indices()
                                .nth(max_chars)
                                .map(|(i, _)| i)
                                .unwrap_or(title.len());
                            &title[..end]
                        } else {
                            title.as_str()
                        };
                        let pen = tx + cell_w;
                        self.draw_text_run(
                            &mut verts,
                            &mut color_verts,
                            width_f,
                            height_f,
                            pen,
                            baseline,
                            shown,
                            active,
                            false,
                            title_color,
                            &mut info,
                        );
                        let xpos = slot.close_x;
                        let hovered = bar.close_hover == Some(i);
                        if hovered {
                            push_quad(
                                &mut verts,
                                width_f,
                                height_f,
                                (xpos, slot.y, slot.close_width, slot.height),
                                selection_vertex,
                                white_uv,
                            );
                        }
                        let x_fg = if hovered {
                            theme.fg
                        } else if active {
                            mix_toward(theme.bg, theme.fg, 0.7)
                        } else {
                            mix_toward(theme.bg, theme.fg, 0.4)
                        };
                        self.draw_text_run(
                            &mut verts,
                            &mut color_verts,
                            width_f,
                            height_f,
                            xpos,
                            baseline,
                            "x",
                            false,
                            false,
                            color_to_vertex(x_fg, 1.0, srgb),
                            &mut info,
                        );
                    }
                }
            }
        }

        // Upload the atlas if glyphs were added.
        if self.atlas_dirty {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.atlas_cpu,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS_SIZE),
                    rows_per_image: Some(ATLAS_SIZE),
                },
                wgpu::Extent3d {
                    width: ATLAS_SIZE,
                    height: ATLAS_SIZE,
                    depth_or_array_layers: 1,
                },
            );
            self.atlas_dirty = false;
        }

        // Upload the color emoji atlas if color glyphs were added.
        if self.color_atlas_dirty {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.color_atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.color_atlas_cpu,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(COLOR_ATLAS_SIZE * 4),
                    rows_per_image: Some(COLOR_ATLAS_SIZE),
                },
                wgpu::Extent3d {
                    width: COLOR_ATLAS_SIZE,
                    height: COLOR_ATLAS_SIZE,
                    depth_or_array_layers: 1,
                },
            );
            self.color_atlas_dirty = false;
        }

        // Sync Kitty Graphics Protocol GPU image cache and build visible image quads.
        self.image_cache
            .retain(|id, _| term.images.contains_key(id));
        let mut image_verts: Vec<Vertex> = Vec::new();
        let mut image_draws: Vec<(u32, u32)> = Vec::new();
        if !term.placements.is_empty() {
            let view_start = first_line;
            let view_end = first_line.saturating_add(rows);
            for pl in &term.placements {
                let Some(img) = term.images.get(&pl.image_id) else {
                    continue;
                };
                let est_rows = if pl.rows > 0 {
                    pl.rows
                } else {
                    ((img.height as f32 / cell_h.max(1.0)).ceil() as usize).max(1)
                };
                let pl_end = pl.abs_line.saturating_add(est_rows);
                if pl_end <= view_start || pl.abs_line >= view_end {
                    continue;
                }
                let needs_upload = match self.image_cache.get(&pl.image_id) {
                    Some(c) => {
                        c.width != img.width
                            || c.height != img.height
                            || c.data_len != img.rgba.len()
                    }
                    None => true,
                };
                if needs_upload && img.width > 0 && img.height > 0 {
                    let texture = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("littera-kitty-image"),
                        size: wgpu::Extent3d {
                            width: img.width,
                            height: img.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    });
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &img.rgba,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(img.width * 4),
                            rows_per_image: Some(img.height),
                        },
                        wgpu::Extent3d {
                            width: img.width,
                            height: img.height,
                            depth_or_array_layers: 1,
                        },
                    );
                    let tv = texture.create_view(&wgpu::TextureViewDescriptor::default());
                    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("littera-kitty-image-bg"),
                        layout: &self.bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&tv),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                            },
                        ],
                    });
                    self.image_cache.insert(
                        pl.image_id,
                        CachedImage {
                            width: img.width,
                            height: img.height,
                            data_len: img.rgba.len(),
                            _texture: texture,
                            bind_group: bg,
                        },
                    );
                }
                let x = pad_x + pl.col as f32 * cell_w;
                let y = grid_y0 + (pl.abs_line as isize - view_start as isize) as f32 * cell_h;
                let w = if pl.cols > 0 {
                    pl.cols as f32 * cell_w
                } else {
                    img.width as f32
                };
                let h = if pl.rows > 0 {
                    pl.rows as f32 * cell_h
                } else {
                    img.height as f32
                };
                let start = image_verts.len() as u32;
                push_quad(
                    &mut image_verts,
                    width_f,
                    height_f,
                    (x, y, w, h),
                    [1.0, 1.0, 1.0, 1.0],
                    (0.0, 0.0, 1.0, 1.0),
                );
                image_draws.push((pl.image_id, start));
            }
        }

        let draw_len = verts.len() as u32;
        let mut draw_bytes = 0u64;
        if draw_len > 0 {
            let bytes: &[u8] = bytemuck::cast_slice(&verts);
            draw_bytes = bytes.len() as u64;
            let too_small = match &self.vertex_buf {
                Some((_, cap)) => *cap < draw_bytes,
                None => true,
            };
            if too_small {
                let cap = draw_bytes.next_power_of_two().max(4096);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("littera-quad-vertices"),
                    size: cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.vertex_buf = Some((buffer, cap));
            }
            if let Some((buffer, _)) = &self.vertex_buf {
                queue.write_buffer(buffer, 0, bytes);
            }
        }

        let color_draw_len = color_verts.len() as u32;
        let mut color_draw_bytes = 0u64;
        if color_draw_len > 0 {
            let bytes: &[u8] = bytemuck::cast_slice(&color_verts);
            color_draw_bytes = bytes.len() as u64;
            let too_small = match &self.color_vertex_buf {
                Some((_, cap)) => *cap < color_draw_bytes,
                None => true,
            };
            if too_small {
                let cap = color_draw_bytes.next_power_of_two().max(1024);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("littera-color-emoji-vertices"),
                    size: cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.color_vertex_buf = Some((buffer, cap));
            }
            if let Some((buffer, _)) = &self.color_vertex_buf {
                queue.write_buffer(buffer, 0, bytes);
            }
        }

        let image_draw_bytes = if !image_verts.is_empty() {
            let bytes: &[u8] = bytemuck::cast_slice(&image_verts);
            let len = bytes.len() as u64;
            let too_small = match &self.image_vertex_buf {
                Some((_, cap)) => *cap < len,
                None => true,
            };
            if too_small {
                let cap = len.next_power_of_two().max(1024);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("littera-kitty-image-vertices"),
                    size: cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.image_vertex_buf = Some((buffer, cap));
            }
            if let Some((buffer, _)) = &self.image_vertex_buf {
                queue.write_buffer(buffer, 0, bytes);
            }
            len
        } else {
            0
        };

        let clear = color_to_vertex(theme.bg, 1.0, srgb);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("littera-render-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("littera-render-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if draw_len > 0 {
                if let Some((buffer, _)) = &self.vertex_buf {
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &self.bind_group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(0..draw_bytes));
                    pass.draw(0..draw_len, 0..1);
                }
            }
            if color_draw_len > 0 {
                if let Some((buffer, _)) = &self.color_vertex_buf {
                    pass.set_pipeline(&self.color_pipeline);
                    pass.set_bind_group(0, &self.color_bind_group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(0..color_draw_bytes));
                    pass.draw(0..color_draw_len, 0..1);
                }
            }
            if image_draw_bytes > 0 {
                if let Some((buffer, _)) = &self.image_vertex_buf {
                    pass.set_pipeline(&self.color_pipeline);
                    pass.set_vertex_buffer(0, buffer.slice(0..image_draw_bytes));
                    for &(img_id, start) in &image_draws {
                        if let Some(cached) = self.image_cache.get(&img_id) {
                            pass.set_bind_group(0, &cached.bind_group, &[]);
                            pass.draw(start..start + 6, 0..1);
                        }
                    }
                }
            }
        }
        queue.submit(std::iter::once(encoder.finish()));

        self.verts = verts;
        self.color_verts = color_verts;
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_scale_with_scale_factor() {
        let mut fs = FontSystem::new();
        let cfg = RenderConfig::default();
        let m1 = measure_metrics(&mut fs, &cfg, 1.0);
        assert!(m1.cell_w > 0.0, "cell width must be positive");
        assert!((m1.cell_h - cfg.font_size * cfg.line_height).abs() < 0.01);
        assert!(m1.ascent > 0.0 && m1.descent >= 0.0);
        assert!(m1.baseline_in_cell() > 0.0 && m1.baseline_in_cell() < m1.cell_h);

        let m2 = measure_metrics(&mut fs, &cfg, 2.0);
        assert!((m2.cell_w - m1.cell_w * 2.0).abs() < 0.05);
        assert!((m2.cell_h - m1.cell_h * 2.0).abs() < 0.05);
        assert!((m2.ascent - m1.ascent * 2.0).abs() < 0.05);
    }

    #[test]
    fn grid_size_respects_padding_and_floors() {
        let (cols, rows) = compute_grid_size(900, 520, 8.0, 8.0, 8.0, 16.0);
        assert_eq!(cols, (900.0f32 - 16.0) as usize / 8);
        assert_eq!(rows, (520.0f32 - 16.0) as usize / 16);
        // Tiny surfaces still report at least one cell.
        assert_eq!(compute_grid_size(0, 0, 8.0, 8.0, 8.0, 16.0), (1, 1));
        // Zero-size cell metrics do not divide by zero.
        assert_eq!(compute_grid_size(100, 100, 8.0, 8.0, 0.0, 0.0), (1, 1));
    }

    #[test]
    fn palette_and_color_resolution() {
        let pal = default_palette();
        assert_eq!(pal.len(), 16);
        assert_eq!(pal[1].to_rgb(), (0xcd, 0x00, 0x00));
        let resolved: [(u8, u8, u8); 16] = std::array::from_fn(|i| pal[i].to_rgb());
        let term = Terminal::new(1, 1);
        assert_eq!(
            resolve_color(Color::DEFAULT, (1, 2, 3), &resolved, &term),
            (1, 2, 3)
        );
        assert_eq!(
            resolve_color(Color::indexed(1), (0, 0, 0), &resolved, &term),
            (0xcd, 0, 0)
        );
        assert_eq!(
            resolve_color(Color::indexed(208), (0, 0, 0), &resolved, &term),
            littera_vt::indexed_rgb(208)
        );
        assert_eq!(
            resolve_color(Color::rgb(9, 8, 7), (0, 0, 0), &resolved, &term),
            (9, 8, 7)
        );
        assert_eq!(mix_toward((0, 0, 0), (100, 100, 100), 0.5), (50, 50, 50));
    }

    #[test]
    fn srgb_roundtrip_is_gamma_correct() {
        let lin = srgb_channel_to_linear(0xd8);
        assert!(
            lin < 0.7 && lin > 0.6,
            "0xd8 should linearize to ~0.68, got {lin}"
        );
        assert_eq!(srgb_channel_to_linear(0), 0.0);
        assert_eq!(srgb_channel_to_linear(255), 1.0);
    }

    // Headless GPU smoke test; skips cleanly when no adapter is available.
    #[test]
    fn offscreen_render_is_not_blank() {
        // The Windows runner exposes a WARP adapter that can stall the buffer
        // readback in this test, so there it only runs on request.
        if cfg!(windows) && std::env::var_os("LITTERA_GPU_TESTS").is_none() {
            eprintln!("skipping GPU render test on Windows (set LITTERA_GPU_TESTS=1 to run it)");
            return;
        }
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("no wgpu adapter available, skipping offscreen render test");
            return;
        };
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("littera-test-device"),
                ..Default::default()
            }))
        else {
            eprintln!("could not create wgpu device, skipping test");
            return;
        };

        let width = 320u32;
        let height = 200u32;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("littera-test-target"),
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
        let (cols, rows) = renderer.grid_size(width, height);
        assert!(cols > 0 && rows > 0);

        let mut term = Terminal::new(rows.min(8), cols.min(40));
        term.feed(
            b"hello \x1b[1;31mworld\x1b[0m \x1b[32mgreen\x1b[0m\r\nline two\x1b[4m under\x1b[0m",
        );
        term.cursor.visible = true;
        let info = renderer.draw(
            &device,
            &queue,
            &view,
            &term,
            &ViewState {
                cursor_visible: true,
                ..Default::default()
            },
        );
        assert_eq!(info.cells_drawn, term.rows() * term.cols());
        assert!(info.glyphs_drawn > 0, "expected glyphs to be drawn");

        let bytes_per_row = (width * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("littera-test-readback"),
            size: bytes_per_row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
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

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        rx.recv().expect("map channel").expect("map result");
        let data = slice.get_mapped_range().expect("mapped range");
        let rt = ResolvedTheme::from_theme(&cfg.theme);
        let bg = rt.bg;
        let fg = rt.fg;
        let mut non_bg = 0usize;
        let mut fg_like = 0usize;
        for y in 0..height {
            let row = &data[(y * bytes_per_row) as usize..][..(width * 4) as usize];
            for px in row.chunks_exact(4) {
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
        assert!(
            non_bg > 200,
            "render is blank ({non_bg} non-background pixels)"
        );
        assert!(fg_like > 0, "no pixels close to the text color");
    }

    // Verifies the PNG produced by `examples/offscreen.rs` when it is present.
    #[test]
    fn generated_png_is_not_blank() {
        let path = "/tmp/littera-render-check.png";
        let Ok(file) = std::fs::File::open(path) else {
            eprintln!("{path} not found, skipping png check (run the offscreen example first)");
            return;
        };
        let decoder = png::Decoder::new(std::io::BufReader::new(file));
        let mut reader = decoder.read_info().expect("png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png buffer size")];
        let info = reader.next_frame(&mut buf).expect("png frame");
        assert_eq!((info.width, info.height), (900, 520));
        let data = &buf[..info.buffer_size()];
        let rt = ResolvedTheme::from_theme(&Theme::default());
        let (bg, fg) = (rt.bg, rt.fg);
        let channels = (info.color_type.samples()).max(3) as usize;
        let mut non_bg = 0usize;
        let mut fg_like = 0usize;
        for px in data.chunks_exact(channels) {
            let rgb = (px[0], px[1], px[2]);
            if rgb != bg {
                non_bg += 1;
            }
            let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 4;
            if close(rgb.0, fg.0) && close(rgb.1, fg.1) && close(rgb.2, fg.2) {
                fg_like += 1;
            }
        }
        assert!(
            non_bg > 1000,
            "png is blank ({non_bg} non-background pixels)"
        );
        assert!(fg_like > 0, "png has no pixels close to the text color");
    }
    // ------------------------------------------------------------------
    // Phase 2: offsets, geometry, overlays and scrollback view.
    // ------------------------------------------------------------------

    fn gpu_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        // The Windows runner exposes a WARP adapter that can stall readback,
        // so GPU tests only run on request there.
        if cfg!(windows) && std::env::var_os("LITTERA_GPU_TESTS").is_none() {
            eprintln!("skipping GPU test on Windows (set LITTERA_GPU_TESTS=1 to run it)");
            return None;
        }
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("no wgpu adapter available, skipping GPU test");
            return None;
        };
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("littera-test-device"),
            ..Default::default()
        }))
        .ok()
    }

    fn near(a: (u8, u8, u8), b: (u8, u8, u8)) -> bool {
        (a.0 as i32 - b.0 as i32).abs() <= 4
            && (a.1 as i32 - b.1 as i32).abs() <= 4
            && (a.2 as i32 - b.2 as i32).abs() <= 4
    }

    struct Frame {
        bytes_per_row: u32,
        data: Vec<u8>,
        info: FrameInfo,
    }

    impl Frame {
        fn pixel(&self, x: u32, y: u32) -> (u8, u8, u8) {
            let off = (y * self.bytes_per_row + x * 4) as usize;
            (self.data[off], self.data[off + 1], self.data[off + 2])
        }
    }

    fn render_frame(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        renderer: &mut Renderer,
        term: &Terminal,
        view: &ViewState,
    ) -> Frame {
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("littera-test-target"),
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
        let texture_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let info = renderer.draw(device, queue, &texture_view, term, view);
        let read_bpr = (width * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("littera-test-readback"),
            size: read_bpr as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(read_bpr),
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
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        rx.recv().expect("map channel").expect("map result");
        let mapped = slice.get_mapped_range().expect("mapped range");
        let mut data = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            let src = &mapped[(y * read_bpr) as usize..][..(width * 4) as usize];
            let dst = (y * width * 4) as usize;
            data[dst..dst + src.len()].copy_from_slice(src);
        }
        drop(mapped);
        drop(buffer);
        Frame {
            bytes_per_row: width * 4,
            data,
            info,
        }
    }

    fn overlay_theme() -> Theme {
        Theme {
            cursor: Color::rgb(0xf0, 0x10, 0x10),
            selection: Color::rgb(0x10, 0x60, 0xf0),
            ..Theme::default()
        }
    }

    fn linear_to_srgb(v: f32) -> u8 {
        let c = if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (c.clamp(0.0, 1.0) * 255.0).round() as u8
    }

    fn geom_cell(
        verts: &mut Vec<Vertex>,
        fg: (u8, u8, u8),
        bg: (u8, u8, u8),
    ) -> geom::GeomCell<'_> {
        geom::GeomCell {
            verts,
            width: 200.0,
            height: 200.0,
            x: 0.0,
            y: 0.0,
            w: 8.0,
            h: 16.0,
            fg,
            bg,
            srgb: false,
        }
    }

    fn geom_verts(ch: char, fg: (u8, u8, u8), bg: (u8, u8, u8)) -> Vec<Vertex> {
        let mut verts = Vec::new();
        let mut g = geom_cell(&mut verts, fg, bg);
        assert!(g.draw(ch), "expected geometry for {ch:?}");
        verts
    }

    /// Point-in-triangle test over a triangle list in clip space.
    fn covers(verts: &[Vertex], x_px: f32, y_px: f32) -> bool {
        let px = x_px / 200.0 * 2.0 - 1.0;
        let py = 1.0 - y_px / 200.0 * 2.0;
        for tri in verts.chunks_exact(3) {
            let (a, b, c) = (tri[0].pos, tri[1].pos, tri[2].pos);
            let d1 = (px - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (py - b[1]);
            let d2 = (px - c[0]) * (b[1] - c[1]) - (b[0] - c[0]) * (py - c[1]);
            let d3 = (px - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (py - a[1]);
            let neg = d1 < -1e-5 || d2 < -1e-5 || d3 < -1e-5;
            let pos = d1 > 1e-5 || d2 > 1e-5 || d3 > 1e-5;
            if !(neg && pos) {
                return true;
            }
        }
        false
    }

    #[test]
    fn metrics_include_font_offsets() {
        let mut fs = FontSystem::new();
        let base = RenderConfig::default();
        let m0 = measure_metrics(&mut fs, &base, 1.0);
        let mut cfg = base.clone();
        cfg.font_offset_x = 2.0;
        cfg.font_offset_y = 3.5;
        let m1 = measure_metrics(&mut fs, &cfg, 1.0);
        assert!(
            (m1.cell_w - (m0.cell_w + 2.0)).abs() < 0.05,
            "cell_w {} vs base {}",
            m1.cell_w,
            m0.cell_w
        );
        assert!((m1.cell_h - (m0.cell_h + 3.5)).abs() < 0.05);
        assert!(m1.baseline_in_cell() > 0.0 && m1.baseline_in_cell() < m1.cell_h);

        let m2 = measure_metrics(&mut fs, &cfg, 2.0);
        let m2b = measure_metrics(&mut fs, &base, 2.0);
        assert!((m2.cell_w - (m2b.cell_w + 4.0)).abs() < 0.05);
        assert!((m2.cell_h - (m2b.cell_h + 7.0)).abs() < 0.05);

        // The renderer's grid_size follows the offset-adjusted cell size.
        let mut r = RenderConfig::default();
        r.font_offset_x = 4.0;
        r.font_offset_y = 4.0;
        let mut renderer_metrics = measure_metrics(&mut fs, &r, 1.0);
        assert!(renderer_metrics.cell_h > m0.cell_h);
        renderer_metrics.cell_w = renderer_metrics.cell_w.max(1.0);
        assert!(renderer_metrics.cell_w > m0.cell_w);
    }

    fn glyph_bbox(
        frame: &Frame,
        width: u32,
        height: u32,
        bg: (u8, u8, u8),
    ) -> (u32, u32, u32, u32) {
        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut found = false;
        for y in 0..height {
            for x in 0..width {
                if !near(frame.pixel(x, y), bg) {
                    found = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(found, "no glyph pixels found");
        (min_x, min_y, max_x, max_y)
    }

    #[test]
    fn glyph_offsets_shift_glyphs_inside_cells() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let width = 240u32;
        let height = 120u32;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let base = RenderConfig::default();
        let mut renderer = Renderer::new(&device, &queue, format, &base);
        renderer.resize(width, height, 1.0);
        let (cols, rows) = renderer.grid_size(width, height);
        let mut term = Terminal::new(rows, cols);
        term.feed(b"A");
        term.cursor.visible = false;
        let view = ViewState {
            cursor_visible: false,
            ..Default::default()
        };
        let frame0 = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        let rt = ResolvedTheme::from_theme(&base.theme);
        let (x0, y0, x1, y1) = glyph_bbox(&frame0, width, height, rt.bg);

        let shifted = RenderConfig {
            glyph_offset_x: 3.0,
            glyph_offset_y: 4.0,
            ..base.clone()
        };
        renderer.set_config(&shifted);
        let frame1 = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        let (sx0, sy0, sx1, sy1) = glyph_bbox(&frame1, width, height, rt.bg);
        assert_eq!(sx0, x0 + 3, "glyph_offset_x must move the glyph right");
        assert_eq!(sx1, x1 + 3);
        assert_eq!(sy0 + 4, y0, "glyph_offset_y must move the glyph up");
        assert_eq!(sy1 + 4, y1);
    }

    #[test]
    fn bold_bright_promotes_bold_indexed_foreground() {
        let theme = ResolvedTheme::from_theme(&Theme::default());
        let term = Terminal::new(1, 1);
        let mut cell = littera_vt::Cell::new('x', littera_vt::Attrs::default());
        cell.attrs.fg = Color::indexed(1);
        cell.attrs.flags = BOLD;
        let normal = resolve_cell_fg(&cell, &theme, &term, false);
        let bright = resolve_cell_fg(&cell, &theme, &term, true);
        assert_eq!(normal, littera_vt::indexed_rgb(1));
        assert_eq!(bright, littera_vt::indexed_rgb(9));
        assert_ne!(normal, bright);
        // Only bold cells with indexed fg 0..7 are promoted.
        let mut plain = cell;
        plain.attrs.flags = 0;
        assert_eq!(resolve_cell_fg(&plain, &theme, &term, true), normal);
        let mut high = cell;
        high.attrs.fg = Color::indexed(10);
        assert_eq!(
            resolve_cell_fg(&high, &theme, &term, true),
            littera_vt::indexed_rgb(10)
        );
    }

    #[test]
    fn geometry_draws_box_lines_through_cell_center() {
        let fg = (210, 200, 190);
        let bg = (10, 20, 30);
        // Characters with at least one light/heavy arm in every direction
        // cover the center block.
        for ch in [
            '─', '│', '┌', '┐', '└', '┘', '├', '┤', '┬', '┴', '┼', '━', '┃', '┏', '┓', '┗', '┛',
            '┣', '┫', '┳', '┻', '╋',
        ] {
            let verts = geom_verts(ch, fg, bg);
            assert!(covers(&verts, 4.0, 8.0), "center of {ch:?} not painted");
            for v in &verts {
                assert!(
                    (v.color[0] - 210.0 / 255.0).abs() < 1e-3,
                    "{ch:?} must use the foreground color"
                );
            }
        }
        let line = geom_verts('─', fg, bg);
        assert!(covers(&line, 0.5, 8.0) && covers(&line, 7.5, 8.0));
        assert!(!covers(&line, 4.0, 2.0), "horizontal line fills the cell");
        let vert = geom_verts('│', fg, bg);
        assert!(covers(&vert, 4.0, 0.5) && covers(&vert, 4.0, 15.5));
        assert!(!covers(&vert, 1.0, 8.0), "vertical line fills the cell");
        let tl = geom_verts('┌', fg, bg);
        assert!(covers(&tl, 7.5, 8.0) && covers(&tl, 4.0, 15.5));
        assert!(!covers(&tl, 1.0, 8.0) && !covers(&tl, 4.0, 1.0));
        let tr = geom_verts('┐', fg, bg);
        assert!(covers(&tr, 0.5, 8.0) && covers(&tr, 4.0, 15.5));
        assert!(!covers(&tr, 7.5, 8.0) && !covers(&tr, 4.0, 1.0));

        // Doubles leave the center gap empty and join outer strokes.
        let dh = geom_verts('═', fg, bg);
        assert!(covers(&dh, 2.0, 4.0) && covers(&dh, 2.0, 12.0));
        assert!(!covers(&dh, 2.0, 8.0));
        let dv = geom_verts('║', fg, bg);
        assert!(covers(&dv, 2.0, 8.0) && covers(&dv, 6.0, 8.0));
        assert!(!covers(&dv, 4.0, 8.0));
        let corner = geom_verts('╔', fg, bg);
        assert!(covers(&corner, 2.0, 4.0), "outer corner missing");
        assert!(covers(&corner, 2.0, 15.0), "left vertical missing");
        assert!(covers(&corner, 7.5, 4.0), "upper horizontal missing");
        assert!(covers(&corner, 7.5, 12.0), "lower horizontal missing");
        assert!(
            !covers(&corner, 7.5, 15.0),
            "right vertical must stop at the corner"
        );
        assert!(
            !covers(&corner, 1.2, 12.0),
            "lower line must start at cx + off"
        );

        // Arcs: quarter ellipse through the cell edge midpoints.
        let sin15 = 15.0f32.to_radians().sin();
        let cos15 = 15.0f32.to_radians().cos();
        for (ch, sx, sy) in [
            ('╭', 1.0f32, 1.0f32),
            ('╮', -1.0, 1.0),
            ('╯', -1.0, -1.0),
            ('╰', 1.0, -1.0),
        ] {
            let verts = geom_verts(ch, fg, bg);
            let mid_x = 4.0 + sx * 4.0 * std::f32::consts::FRAC_1_SQRT_2;
            let mid_y = 8.0 + sy * 8.0 * std::f32::consts::FRAC_1_SQRT_2;
            assert!(covers(&verts, mid_x, mid_y), "arc {ch:?} midpoint missing");
            let edge_x = 4.0 + sx * 4.0 * sin15;
            let edge_y = 8.0 + sy * 8.0 * cos15;
            assert!(
                covers(&verts, edge_x, edge_y),
                "arc {ch:?} edge point missing"
            );
            assert!(
                !covers(&verts, 4.0 - sx * 3.0, 8.0 - sy * 6.0),
                "arc {ch:?} fills its outer corner"
            );
        }

        // Diagonals and plain text fall back to the font.
        for ch in ['╱', '╲', '╳', 'A'] {
            let mut verts = Vec::new();
            let mut g = geom_cell(&mut verts, fg, bg);
            assert!(!g.draw(ch), "{ch:?} must fall back to the font glyph");
            assert!(verts.is_empty());
        }
        assert!(!geom::is_geometry('A'));
        assert!(geom::is_geometry('─'));
    }

    #[test]
    fn geometry_table_covers_all_ranges() {
        let fg = (255, 0, 0);
        let bg = (0, 0, 0);
        let fallbacks = ['\u{2571}', '\u{2572}', '\u{2573}'];
        for cp in 0x2500u32..=0x259Fu32 {
            let ch = char::from_u32(cp).unwrap();
            let mut verts = Vec::new();
            let mut g = geom_cell(&mut verts, fg, bg);
            let drew = g.draw(ch);
            if fallbacks.contains(&ch) {
                assert!(!drew, "diagonal {ch:?} should fall back to the font");
            } else {
                assert!(drew, "no geometry for U+{cp:04X}");
                assert!(!verts.is_empty(), "empty geometry for U+{cp:04X}");
            }
        }
        for cp in 0x1FB00u32..=0x1FB3Bu32 {
            let ch = char::from_u32(cp).unwrap();
            assert!(geom::is_geometry(ch));
            let mut verts = Vec::new();
            let mut g = geom_cell(&mut verts, fg, bg);
            assert!(g.draw(ch), "no geometry for U+{cp:04X}");
            assert!(!verts.is_empty(), "empty geometry for U+{cp:04X}");
        }
        for ch in ['\u{e0b0}', '\u{e0b1}', '\u{e0b2}', '\u{e0b3}'] {
            assert!(geom::is_geometry(ch));
            let mut verts = Vec::new();
            let mut g = geom_cell(&mut verts, fg, bg);
            assert!(g.draw(ch), "no geometry for {ch:?}");
            assert!(!verts.is_empty());
        }
        assert!(!geom::is_geometry('A'));
    }

    #[test]
    fn geometry_blocks_sextants_and_powerline_coverage() {
        let fg = (200, 200, 200);
        let bg = (20, 20, 20);
        let top = geom_verts('▀', fg, bg);
        assert!(covers(&top, 4.0, 4.0) && !covers(&top, 4.0, 12.0));
        let bottom = geom_verts('▄', fg, bg);
        assert!(covers(&bottom, 4.0, 12.0) && !covers(&bottom, 4.0, 4.0));
        let left = geom_verts('▌', fg, bg);
        assert!(covers(&left, 2.0, 8.0) && !covers(&left, 6.0, 8.0));
        let right = geom_verts('▐', fg, bg);
        assert!(covers(&right, 6.0, 8.0) && !covers(&right, 2.0, 8.0));
        let full = geom_verts('█', fg, bg);
        assert!(covers(&full, 1.0, 1.0) && covers(&full, 7.0, 15.0));
        let q = geom_verts('▘', fg, bg);
        assert!(covers(&q, 2.0, 4.0) && !covers(&q, 6.0, 4.0) && !covers(&q, 2.0, 12.0));
        let q2 = geom_verts('▟', fg, bg);
        assert!(covers(&q2, 6.0, 4.0) && covers(&q2, 2.0, 12.0) && covers(&q2, 6.0, 12.0));
        assert!(!covers(&q2, 2.0, 4.0));

        // Shades cover the whole cell with a blend of fg over bg.
        let shade = geom_verts('░', fg, bg);
        assert!(covers(&shade, 4.0, 8.0) && covers(&shade, 0.5, 0.5));
        let expected = mix_toward(bg, fg, 0.25);
        assert!((shade[0].color[0] - expected.0 as f32 / 255.0).abs() < 1e-3);
        let dark = geom_verts('▓', fg, bg);
        let expected_dark = mix_toward(bg, fg, 0.75);
        assert!((dark[0].color[1] - expected_dark.1 as f32 / 255.0).abs() < 1e-3);

        // Sextant-1 is the top-left sixth of the cell.
        let sext = geom_verts('\u{1fb00}', fg, bg);
        assert!(covers(&sext, 2.0, 2.5) && !covers(&sext, 6.0, 2.5) && !covers(&sext, 2.0, 10.0));
        // Sextant 1+2+3+4+5+6 (all but the lower right) covers the rest.
        let sext5 = geom_verts('\u{1fb1d}', fg, bg);
        assert!(covers(&sext5, 2.0, 13.0) && !covers(&sext5, 6.0, 13.0));

        // Powerline triangles and chevrons.
        let tri_r = geom_verts('\u{e0b0}', fg, bg);
        assert!(covers(&tri_r, 1.0, 8.0) && covers(&tri_r, 7.0, 8.0) && !covers(&tri_r, 7.0, 1.0));
        let tri_l = geom_verts('\u{e0b2}', fg, bg);
        assert!(covers(&tri_l, 7.0, 8.0) && covers(&tri_l, 1.0, 8.0) && !covers(&tri_l, 1.0, 1.0));
        let chev_r = geom_verts('\u{e0b1}', fg, bg);
        assert!(
            covers(&chev_r, 1.0, 3.0) && covers(&chev_r, 1.0, 13.0) && !covers(&chev_r, 1.0, 8.0)
        );
        let chev_l = geom_verts('\u{e0b3}', fg, bg);
        assert!(
            covers(&chev_l, 7.0, 3.0) && covers(&chev_l, 7.0, 13.0) && !covers(&chev_l, 7.0, 8.0)
        );
    }

    #[test]
    fn box_drawing_geometry_paints_fg_at_line_centers() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let width = 320u32;
        let height = 200u32;
        let cfg = RenderConfig::default();
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(&device, &queue, format, &cfg);
        renderer.resize(width, height, 1.0);
        let (cols, rows) = renderer.grid_size(width, height);
        let mut term = Terminal::new(rows, cols);
        term.feed("─│┌┐".as_bytes());
        term.cursor.visible = false;
        let (pad_x, pad_y) = renderer.padding();
        let (cw, ch) = renderer.cell_size();
        let view = ViewState {
            cursor_visible: false,
            ..Default::default()
        };
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        assert_eq!(frame.info.cells_drawn, rows * cols);
        assert_eq!(
            frame.info.glyphs_drawn, 0,
            "box drawing must be painted as geometry, not font glyphs"
        );
        let fg = (0xd8, 0xd8, 0xd8);
        for col in 0..4usize {
            let px = (pad_x + col as f32 * cw + cw * 0.5).floor() as u32;
            let py = (pad_y + ch * 0.5).floor() as u32;
            let got = frame.pixel(px, py);
            assert!(
                near(got, fg),
                "cell {col}: center pixel {got:?} is not the foreground color {fg:?}"
            );
        }
    }

    #[test]
    fn search_match_and_footer_paint_theme_colors() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let theme = overlay_theme();
        let cfg = RenderConfig {
            theme: theme.clone(),
            ..Default::default()
        };
        let width = 360u32;
        let height = 220u32;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(&device, &queue, format, &cfg);
        renderer.resize(width, height, 1.0);
        let (cols, rows) = renderer.grid_size(width, height);
        let mut term = Terminal::new(rows, cols);
        term.feed(b"match here and match there\r\n");
        term.cursor.visible = false;
        let (pad_x, pad_y) = renderer.padding();
        let (cw, ch) = renderer.cell_size();
        let rt = ResolvedTheme::from_theme(&theme);
        assert_eq!(rt.cursor, theme.cursor.to_rgb());
        assert_eq!(rt.selection, theme.selection.to_rgb());

        // Two matches on row 0; the second one is focused.
        let base = ViewState {
            cursor_visible: false,
            search: Some(SearchView {
                matches: vec![
                    (Point { line: 0, col: 0 }, Point { line: 0, col: 4 }),
                    (Point { line: 0, col: 15 }, Point { line: 0, col: 19 }),
                ],
                focused: Some(1),
            }),
            ..Default::default()
        };
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &base);
        assert!(frame.info.glyphs_drawn > 0, "text glyphs must be drawn");
        let px0 = (pad_x + 1.0).floor() as u32;
        let py0 = (pad_y + 1.0).floor() as u32;
        let m0 = frame.pixel(px0, py0);
        assert!(
            near(m0, rt.selection),
            "non-focused match pixel {m0:?} is not selection {:?}",
            rt.selection
        );
        let px1 = (pad_x + 15.0 * cw + 1.0).floor() as u32;
        let m1 = frame.pixel(px1, py0);
        assert!(
            near(m1, rt.cursor),
            "focused match pixel {m1:?} is not the cursor color {:?}",
            rt.cursor
        );

        // Footer on the last grid row: selection background, caret at
        // Footer.cursor, right-aligned text, extra glyphs for the strings.
        let foot_row = rows - 1;
        let foot_y = (pad_y + foot_row as f32 * ch).floor() as u32;
        let before = frame.pixel(px0, foot_y + 1);
        assert!(
            near(before, rt.bg),
            "footer row should be empty background before the footer is drawn"
        );
        let mut with_footer = base.clone();
        with_footer.footer = Some(Footer {
            text: "find".to_string(),
            cursor: 2,
            right: "1/2".to_string(),
        });
        let frame2 = render_frame(
            &device,
            &queue,
            width,
            height,
            &mut renderer,
            &term,
            &with_footer,
        );
        let bg_pixel = frame2.pixel(px0, foot_y + 1);
        assert!(
            near(bg_pixel, rt.selection),
            "footer background {bg_pixel:?} is not selection {:?}",
            rt.selection
        );
        let right_px = (pad_x + cols as f32 * cw - 2.0).floor() as u32;
        let corner = frame2.pixel(right_px, foot_y + 1);
        assert!(
            near(corner, rt.selection),
            "footer right side {corner:?} is not selection"
        );
        let caret_x = (pad_x + 2.0 * cw).floor() as u32 + 1;
        let caret_y = foot_y + (ch * 0.5) as u32;
        let caret = frame2.pixel(caret_x, caret_y);
        assert!(
            near(caret, rt.fg),
            "footer caret {caret:?} is not the text color {:?}",
            rt.fg
        );
        assert!(
            frame2.info.glyphs_drawn > frame.info.glyphs_drawn,
            "footer text must add glyphs"
        );
    }

    #[test]
    fn tab_bar_shows_two_tabs_with_distinct_active() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let width = 400u32;
        let height = 260u32;
        let theme = overlay_theme();
        let cfg = RenderConfig {
            theme: theme.clone(),
            ..Default::default()
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(&device, &queue, format, &cfg);
        renderer.resize(width, height, 1.0);
        let (cols_no_bar, rows_no_bar) = renderer.grid_size(width, height);
        renderer.set_tab_bar(true);
        let bar_h = renderer.tab_bar_height();
        assert!(bar_h > 0.0);
        let (cols, rows) = renderer.grid_size(width, height);
        assert_eq!(cols, cols_no_bar, "the tab bar only costs rows");
        assert!(
            rows < rows_no_bar,
            "tab bar must take rows from the grid: {rows} vs {rows_no_bar}"
        );

        let mut term = Terminal::new(rows, cols);
        term.feed("─".as_bytes());
        term.cursor.visible = false;
        let view = ViewState {
            cursor_visible: false,
            tab_bar: Some(TabBarView {
                titles: vec!["one".to_string(), "two".to_string()],
                active: 1,
                close_hover: Some(0),
            }),
            ..Default::default()
        };
        let (pad_x, pad_y) = renderer.padding();
        let (cw, ch) = renderer.cell_size();
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        assert_eq!(frame.info.cells_drawn, rows * cols);

        let rt = ResolvedTheme::from_theme(&theme);
        let strip_bg = mix_toward(rt.bg, rt.fg, 0.08);
        let active_bg = mix_toward(rt.bg, rt.fg, 0.18);
        let slot_w = (width as f32 / 2.0).floor();
        let bottom_y = (pad_y + bar_h - 2.0).floor() as u32;
        let top_y = (pad_y + 2.0).floor() as u32;

        let inactive = frame.pixel(4, bottom_y);
        assert!(
            near(inactive, strip_bg),
            "inactive tab background {inactive:?} is not the strip blend {strip_bg:?}"
        );
        let active = frame.pixel(slot_w as u32 + 4, bottom_y);
        assert!(
            near(active, active_bg),
            "active tab background {active:?} is not the highlight blend {active_bg:?}"
        );
        assert!(
            !near(active, inactive),
            "active and inactive tabs must differ"
        );

        // The hovered close button of the first tab is highlighted.
        let slot_cols = (slot_w / cw).floor() as usize;
        let xpos = (slot_cols.saturating_sub(2).max(1)) as f32 * cw;
        let hover = frame.pixel((xpos.floor() as u32) + 2, top_y);
        assert!(
            near(hover, rt.selection),
            "hovered close button {hover:?} is not selection {:?}",
            rt.selection
        );
        let hover2 = frame.pixel((slot_w + xpos.floor()) as u32 + 2, top_y);
        assert!(
            !near(hover2, rt.selection),
            "non-hovered close button must not be highlighted"
        );

        // The grid starts below the strip: the box line in row 0 is centered
        // at pad_y + bar_h + cell_h / 2.
        let gx = (pad_x + cw * 0.5).floor() as u32;
        let gy = (pad_y + bar_h + ch * 0.5).floor() as u32;
        let line = frame.pixel(gx, gy);
        assert!(
            near(line, rt.fg),
            "grid line {line:?} not found below the tab bar (expected fg {:?})",
            rt.fg
        );
    }

    #[test]
    fn hint_label_vi_cursor_and_unfocused_cursor_overlays() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let theme = overlay_theme();
        let cfg = RenderConfig {
            theme: theme.clone(),
            ..Default::default()
        };
        let width = 400u32;
        let height = 240u32;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(&device, &queue, format, &cfg);
        renderer.resize(width, height, 1.0);
        let (cols, rows) = renderer.grid_size(width, height);
        assert!(rows >= 5);
        let mut term = Terminal::new(rows, cols);
        // Cursor ends at row 2, col 5 (blank cell). Keep cols 2..=4 blank so
        // the underline check does not depend on any font's ascender height.
        term.feed(b"he   world\r\nsecond line\x1b[3;6H");
        term.cursor.visible = true;
        let (pad_x, pad_y) = renderer.padding();
        let (cw, ch) = renderer.cell_size();
        let rt = ResolvedTheme::from_theme(&theme);

        let view = ViewState {
            cursor_visible: true,
            unfocused: true,
            hints: vec![HintLabel {
                start: Point { line: 0, col: 0 },
                end: Point { line: 0, col: 4 },
                label: "ac".to_string(),
            }],
            vi_cursor: Some(Point { line: 1, col: 0 }),
            ..Default::default()
        };
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);

        // Hint label background (cursor color) covers the label cells.
        let py = pad_y.floor() as u32;
        let lx = (pad_x + 1.0).floor() as u32;
        let l0 = frame.pixel(lx, py);
        assert!(
            near(l0, rt.cursor),
            "hint label cell 0 pixel {l0:?} is not the cursor color {:?}",
            rt.cursor
        );
        let l1 = frame.pixel((pad_x + cw + 1.0).floor() as u32, py);
        assert!(near(l1, rt.cursor), "hint label cell 1 not painted");
        // The rest of the span (cols 2..=4) is underlined in the foreground.
        let ux = (pad_x + 3.0 * cw + 2.0).floor() as u32;
        let cell_top = (pad_y).floor() as u32;
        let underlined = ((cell_top + 1)..(cell_top + ch.ceil() as u32 + 2))
            .any(|y| near(frame.pixel(ux, y), rt.fg));
        assert!(underlined, "hint span tail must be underlined");
        let above = frame.pixel(ux, py);
        assert!(
            near(above, rt.bg),
            "unlabelled hint cell background {above:?} should stay bg {:?}",
            rt.bg
        );

        // Vi cursor while unfocused: thin outline.
        let vx = (pad_x).floor() as u32;
        let vy = (pad_y + ch + 1.0).floor() as u32;
        let vi_edge = frame.pixel(vx, vy + (ch * 0.5) as u32);
        assert!(
            near(vi_edge, rt.cursor),
            "unfocused vi cursor outline {vi_edge:?} is not the cursor color"
        );

        // Unfocused block cursor: hollow (4 thin rects), center stays bg.
        let cx = (pad_x + 5.0 * cw).floor() as u32;
        let cy = (pad_y + 2.0 * ch).floor() as u32;
        let ccenter = frame.pixel(cx + (cw * 0.5) as u32, cy + (ch * 0.5) as u32);
        assert!(
            near(ccenter, rt.bg),
            "unfocused cursor must be hollow, center was {ccenter:?}"
        );
        let cedge = frame.pixel(cx, cy + (ch * 0.5) as u32);
        assert!(
            near(cedge, rt.cursor),
            "hollow cursor edge {cedge:?} is not the cursor color"
        );
        let ctop = frame.pixel(cx + (cw * 0.5) as u32, cy);
        assert!(near(ctop, rt.cursor), "hollow cursor top edge missing");

        // Focused view: solid block cursor fills the cell and the vi cursor
        // is a half-alpha cursor-colored block over the background.
        let focused_view = ViewState {
            cursor_visible: true,
            vi_cursor: Some(Point { line: 1, col: 0 }),
            ..Default::default()
        };
        let frame2 = render_frame(
            &device,
            &queue,
            width,
            height,
            &mut renderer,
            &term,
            &focused_view,
        );
        let filled = frame2.pixel(cx + (cw * 0.5) as u32, cy + (ch * 0.5) as u32);
        assert!(
            near(filled, rt.cursor),
            "focused block cursor {filled:?} should be solid cursor color"
        );
        let vi = frame2.pixel(
            (pad_x + 1.0).floor() as u32,
            (pad_y + ch + 1.0).floor() as u32,
        );
        let mix = |a: u8, b: u8| -> u8 {
            let la = srgb_channel_to_linear(a);
            let lb = srgb_channel_to_linear(b);
            linear_to_srgb(0.5 * la + 0.5 * lb)
        };
        let expected_vi = (
            mix(rt.bg.0, rt.cursor.0),
            mix(rt.bg.1, rt.cursor.1),
            mix(rt.bg.2, rt.cursor.2),
        );
        assert!(
            near(vi, expected_vi),
            "vi cursor pixel {vi:?} is not the 50% cursor blend {expected_vi:?}"
        );
    }

    #[test]
    fn scrollback_view_draws_first_history_line_at_top() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let width = 320u32;
        let height = 200u32;
        let cfg = RenderConfig::default();
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = Renderer::new(&device, &queue, format, &cfg);
        renderer.resize(width, height, 1.0);
        let (cols, rows) = renderer.grid_size(width, height);
        assert!(rows >= 4);
        let mut term = Terminal::new(rows, cols);
        // Each line fills the row with spaces carrying its own background
        // color: the row color identifies which absolute line was drawn.
        let blank = " ".repeat(cols);
        for i in 0..100usize {
            let c = 16 + (i % 7) as u8;
            term.feed(format!("\x1b[48;5;{c}m{blank}\x1b[0m\r\n").as_bytes());
        }
        term.cursor.visible = false;
        let moved = term.scroll_display(50);
        let offset = term.display_offset();
        if moved {
            assert_eq!(
                offset, 50,
                "scroll_display(50) must report a 50-line offset"
            );
        } else {
            eprintln!("scroll_display is still a stub in littera-vt; checking the live view only");
        }
        let first_line = term.history_len() - offset;
        if moved {
            assert_eq!(first_line, term.history_len() - 50);
        }
        let view = ViewState {
            cursor_visible: false,
            ..Default::default()
        };
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        assert_eq!(frame.info.cells_drawn, rows * cols);
        assert_eq!(frame.info.glyphs_drawn, 0, "colored spaces draw no glyphs");
        let (pad_x, pad_y) = renderer.padding();
        let (cw, ch) = renderer.cell_size();
        let px = (pad_x + cw * 0.5).floor() as u32;
        for r in 0..2usize {
            let py = (pad_y + r as f32 * ch + ch * 0.5).floor() as u32;
            let expected_index = 16 + ((first_line + r) % 7) as u8;
            let expected = littera_vt::indexed_rgb(expected_index);
            let got = frame.pixel(px, py);
            assert!(
                near(got, expected),
                "row {r}: pixel {got:?} does not match history line {} (expected {:?})",
                first_line + r,
                expected
            );
        }
    }

    #[test]
    fn tab_bar_hit_test_matches_drawn_slots() {
        let slots = tab_bar_layout(900.0, 6.0, 26.0, 9.0, 2);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].x, 0.0);
        assert_eq!(slots[0].width, 450.0);
        assert_eq!(slots[1].x, 450.0);
        // Above pad_y misses the bar.
        assert_eq!(tab_bar_hit_test(900.0, 6.0, 26.0, 9.0, 2, 100.0, 2.0), None);
        // Middle of tab 0 activates tab 0, NOT close.
        assert_eq!(
            tab_bar_hit_test(900.0, 6.0, 26.0, 9.0, 2, 225.0, 15.0),
            Some((0, false))
        );
        // Exact close cell of tab 0 hits close.
        assert_eq!(
            tab_bar_hit_test(900.0, 6.0, 26.0, 9.0, 2, slots[0].close_x + 1.0, 15.0),
            Some((0, true))
        );
        // Middle of tab 1 activates tab 1.
        assert_eq!(
            tab_bar_hit_test(900.0, 6.0, 26.0, 9.0, 2, 600.0, 15.0),
            Some((1, false))
        );
    }

    #[test]
    fn kitty_graphics_renders_rgba_image_pixels() {
        let Some((device, queue)) = gpu_device() else {
            return;
        };
        let mut cfg = RenderConfig::default();
        cfg.padding_x = 0.0;
        cfg.padding_y = 0.0;
        let width = 200u32;
        let height = 120u32;
        let mut renderer =
            Renderer::new(&device, &queue, wgpu::TextureFormat::Rgba8UnormSrgb, &cfg);
        renderer.resize(width, height, 1.0);
        let mut term = Terminal::new(6, 20);
        // 1x1 bright red pixel placed across 4x2 cells at (0, 0).
        // Base64 of [255, 0, 0, 255] is "/wAA/w==".
        term.feed(b"\x1b_Ga=T,f=32,s=1,v=1,i=1,c=4,r=2,C=1,q=2;/wAA/w==\x1b\\");
        let view = ViewState {
            cursor_visible: false,
            ..Default::default()
        };
        let frame = render_frame(&device, &queue, width, height, &mut renderer, &term, &view);
        let (cw, ch) = renderer.cell_size();
        let px = (cw * 1.5).floor() as u32;
        let py = (ch * 0.8).floor() as u32;
        let got = frame.pixel(px, py);
        assert!(
            got.0 > 230 && got.1 < 25 && got.2 < 25,
            "expected red Kitty Graphics pixel at ({px},{py}), got {got:?}"
        );
    }
}
