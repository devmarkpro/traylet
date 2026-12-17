use tiny_skia::{
    Color, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

/// Unpremultiplied RGBA8888 icon bitmap ready for `tauri::image::Image`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Target taskbar/menu bar visual theme for rasterized icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconTheme {
    LightTaskbar,
    DarkTaskbar,
    MacOsTemplate,
}

/// Visual state for the `workhours` dynamic tray icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkHoursIconState {
    pub progress: f32,
    pub goal_met: bool,
    pub paused: bool,
    pub online: bool,
}

/// High-level visual state for the `hindsight` dynamic tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HindsightBadgeStatus {
    Loading,
    Offline,
    Unauthorized,
    Degraded,
    Alarming,
    Busy,
    Idle,
}

/// Visual state for the `hindsight` dynamic tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HindsightIconState {
    pub status: HindsightBadgeStatus,
    pub queue_count: u32,
    pub show_queue_badge: bool,
}

/// Visual state for the minimal fallback Traylet icon when all modules are disabled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrayletNeutralIconState {
    pub active: bool,
}

fn fg_color(theme: IconTheme, alpha: u8) -> Color {
    match theme {
        IconTheme::LightTaskbar => Color::from_rgba8(24, 28, 34, alpha),
        IconTheme::DarkTaskbar => Color::from_rgba8(245, 247, 250, alpha),
        IconTheme::MacOsTemplate => Color::from_rgba8(0, 0, 0, alpha),
    }
}

fn track_color(theme: IconTheme, alpha: u8) -> Color {
    match theme {
        IconTheme::LightTaskbar => Color::from_rgba8(24, 28, 34, alpha),
        IconTheme::DarkTaskbar => Color::from_rgba8(255, 255, 255, alpha),
        IconTheme::MacOsTemplate => Color::from_rgba8(0, 0, 0, alpha),
    }
}

fn accent_color(theme: IconTheme) -> Color {
    match theme {
        IconTheme::MacOsTemplate => Color::from_rgba8(10, 132, 255, 255),
        IconTheme::LightTaskbar => Color::from_rgba8(0, 103, 192, 255),
        IconTheme::DarkTaskbar => Color::from_rgba8(76, 194, 255, 255),
    }
}

fn pixmap_to_rgba(pixmap: &Pixmap) -> RgbaIcon {
    let raw = pixmap.data();
    let mut out = Vec::with_capacity(raw.len());
    for px in raw.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(px);
        } else {
            let af = f32::from(a) / 255.0;
            let r = (f32::from(px[0]) / af).round().clamp(0.0, 255.0) as u8;
            let g = (f32::from(px[1]) / af).round().clamp(0.0, 255.0) as u8;
            let b = (f32::from(px[2]) / af).round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    RgbaIcon {
        width: pixmap.width(),
        height: pixmap.height(),
        rgba: out,
    }
}

fn make_paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    paint
}

struct ArcGeom {
    cx: f32,
    cy: f32,
    radius: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
}

fn stroke_arc(pixmap: &mut Pixmap, geom: ArcGeom, color: Color) {
    let clamped_sweep = geom.sweep_deg.clamp(0.0, 360.0);
    if clamped_sweep <= 0.5 {
        return;
    }
    let steps = ((clamped_sweep / 6.0).ceil() as usize).max(4);
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let angle = (geom.start_deg + clamped_sweep * frac).to_radians();
        let x = geom.cx + geom.radius * angle.cos();
        let y = geom.cy + geom.radius * angle.sin();
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: geom.width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &make_paint(color), &stroke, Transform::identity(), None);
    }
}

fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        pixmap.fill_path(&path, &make_paint(color), tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_line(pixmap: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &make_paint(color), &stroke, Transform::identity(), None);
    }
}

/// Render the `workhours` tray icon (clock + progress ring + state badge).
pub fn render_workhours_icon(size: u32, theme: IconTheme, state: WorkHoursIconState) -> RgbaIcon {
    let s = size.max(16);
    let mut pixmap = Pixmap::new(s, s).expect("valid icon size");
    let sf = s as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.5;
    let radius = sf * 0.36;
    let stroke_w = (sf * 0.11).max(1.6);

    let base_alpha = if state.online || state.paused { 235 } else { 115 };
    let track_alpha = if state.online || state.paused { 60 } else { 40 };

    // Full background ring
    stroke_arc(
        &mut pixmap,
        ArcGeom {
            cx,
            cy,
            radius,
            start_deg: -90.0,
            sweep_deg: 360.0,
            width: stroke_w,
        },
        track_color(theme, track_alpha),
    );

    // Active progress arc
    let progress = if state.progress.is_finite() {
        state.progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if state.paused {
        let amber = Color::from_rgba8(245, 158, 11, 245);
        stroke_arc(
            &mut pixmap,
            ArcGeom {
                cx,
                cy,
                radius,
                start_deg: -90.0,
                sweep_deg: 360.0 * progress,
                width: stroke_w,
            },
            amber,
        );
        // Pause bars in center
        let bar_w = (sf * 0.085).max(1.5);
        let bar_h = sf * 0.24;
        let gap = sf * 0.08;
        stroke_line(&mut pixmap, cx - gap, cy - bar_h * 0.5, cx - gap, cy + bar_h * 0.5, bar_w, amber);
        stroke_line(&mut pixmap, cx + gap, cy - bar_h * 0.5, cx + gap, cy + bar_h * 0.5, bar_w, amber);
    } else {
        let ring_color = if state.goal_met {
            accent_color(theme)
        } else {
            fg_color(theme, base_alpha)
        };
        stroke_arc(
            &mut pixmap,
            ArcGeom {
                cx,
                cy,
                radius,
                start_deg: -90.0,
                sweep_deg: 360.0 * progress,
                width: stroke_w,
            },
            ring_color,
        );

        // Minimal clock hands
        let hand_w = (sf * 0.085).max(1.4);
        let hand_color = fg_color(theme, base_alpha);
        stroke_line(&mut pixmap, cx, cy, cx, cy - sf * 0.16, hand_w, hand_color);
        stroke_line(&mut pixmap, cx, cy, cx + sf * 0.13, cy + sf * 0.06, hand_w, hand_color);
    }

    pixmap_to_rgba(&pixmap)
}

/// Render the `hindsight` tray icon (stylized neural node cluster + status badge).
pub fn render_hindsight_icon(size: u32, theme: IconTheme, state: HindsightIconState) -> RgbaIcon {
    let s = size.max(16);
    let mut pixmap = Pixmap::new(s, s).expect("valid icon size");
    let sf = s as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.5;

    let is_alarming = matches!(
        state.status,
        HindsightBadgeStatus::Alarming
            | HindsightBadgeStatus::Degraded
            | HindsightBadgeStatus::Unauthorized
    );
    let is_offline = matches!(state.status, HindsightBadgeStatus::Offline);
    let main_color = if is_alarming {
        Color::from_rgba8(239, 68, 68, 250)
    } else if is_offline {
        fg_color(theme, 105)
    } else {
        fg_color(theme, 235)
    };

    let stroke_w = (sf * 0.095).max(1.4);

    // Outer brain-like dual hemisphere arcs
    stroke_arc(
        &mut pixmap,
        ArcGeom {
            cx: cx - sf * 0.06,
            cy,
            radius: sf * 0.28,
            start_deg: 105.0,
            sweep_deg: 155.0,
            width: stroke_w,
        },
        main_color,
    );
    stroke_arc(
        &mut pixmap,
        ArcGeom {
            cx: cx + sf * 0.06,
            cy,
            radius: sf * 0.28,
            start_deg: -80.0,
            sweep_deg: 155.0,
            width: stroke_w,
        },
        main_color,
    );

    // Central neural spine + connected nodes
    stroke_line(&mut pixmap, cx, cy - sf * 0.26, cx, cy + sf * 0.26, stroke_w * 0.85, main_color);
    let node_r = (sf * 0.075).max(1.3);
    fill_circle(&mut pixmap, cx, cy - sf * 0.16, node_r, main_color);
    fill_circle(&mut pixmap, cx - sf * 0.16, cy + sf * 0.04, node_r, main_color);
    fill_circle(&mut pixmap, cx + sf * 0.16, cy + sf * 0.04, node_r, main_color);
    stroke_line(&mut pixmap, cx, cy - sf * 0.16, cx - sf * 0.16, cy + sf * 0.04, stroke_w * 0.65, main_color);
    stroke_line(&mut pixmap, cx, cy - sf * 0.16, cx + sf * 0.16, cy + sf * 0.04, stroke_w * 0.65, main_color);

    // Status corner badge for Alarming or Busy
    if is_alarming {
        let dot_r = (sf * 0.14).max(2.5);
        fill_circle(&mut pixmap, sf * 0.82, sf * 0.20, dot_r + 1.0, Color::from_rgba8(20, 20, 22, 220));
        fill_circle(&mut pixmap, sf * 0.82, sf * 0.20, dot_r, Color::from_rgba8(239, 68, 68, 255));
    } else if state.status == HindsightBadgeStatus::Busy {
        if state.show_queue_badge && state.queue_count > 0 && s >= 22 {
            let badge_r = (sf * 0.21).max(4.5);
            let bx = sf - badge_r - 0.5;
            let by = badge_r + 0.5;
            fill_circle(&mut pixmap, bx, by, badge_r + 1.0, Color::from_rgba8(20, 20, 22, 220));
            fill_circle(&mut pixmap, bx, by, badge_r, accent_color(theme));
            let glyph = if state.queue_count > 9 {
                '+'
            } else {
                char::from(b'0' + state.queue_count as u8)
            };
            draw_micro_glyph(&mut pixmap, bx, by, glyph, Color::from_rgba8(255, 255, 255, 255));
        } else {
            let dot_r = (sf * 0.14).max(2.5);
            fill_circle(&mut pixmap, sf * 0.82, sf * 0.20, dot_r + 1.0, Color::from_rgba8(20, 20, 22, 220));
            fill_circle(&mut pixmap, sf * 0.82, sf * 0.20, dot_r, accent_color(theme));
        }
    }

    pixmap_to_rgba(&pixmap)
}

fn draw_micro_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, ch: char, color: Color) {
    // 3x5 pixel bitmap glyphs for crisp queue counts 1..=9 and '+'
    let rows: [u8; 5] = match ch {
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        _ => [0b000, 0b000, 0b010, 0b000, 0b000],
    };
    let scale = (pixmap.width() as f32 / 24.0).clamp(1.0, 2.0);
    let ox = (cx - 1.5 * scale).round();
    let oy = (cy - 2.5 * scale).round();
    let paint = make_paint(color);
    for (ry, bits) in rows.iter().enumerate() {
        for rx in 0..3 {
            if (bits >> (2 - rx)) & 1 == 1 {
                if let Some(rect) = Rect::from_xywh(
                    ox + rx as f32 * scale,
                    oy + ry as f32 * scale,
                    scale,
                    scale,
                ) {
                    let path = PathBuilder::from_rect(rect);
                    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
                }
            }
        }
    }
}

/// Render the minimal Traylet emblem used when all modules are disabled.
pub fn render_neutral_icon(size: u32, theme: IconTheme, state: TrayletNeutralIconState) -> RgbaIcon {
    let s = size.max(16);
    let mut pixmap = Pixmap::new(s, s).expect("valid icon size");
    let sf = s as f32;
    let color = if state.active {
        accent_color(theme)
    } else {
        fg_color(theme, 220)
    };

    // Rounded square frame with inner tray dot
    let inset = sf * 0.18;
    let side = sf - inset * 2.0;
    if let Some(rect) = Rect::from_xywh(inset, inset, side, side) {
        let path = PathBuilder::from_rect(rect);
        let stroke = Stroke {
            width: (sf * 0.10).max(1.5),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &make_paint(color), &stroke, Transform::identity(), None);
    }
    fill_circle(&mut pixmap, sf * 0.5, sf * 0.5, sf * 0.14, color);

    pixmap_to_rgba(&pixmap)
}
