use aqiro_core::{PatternConfig, PatternPlacement, PatternStyle};
use aqiro_theme::ThemeTokens;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};

pub fn resolve_concrete_style(
    configured: PatternStyle,
    theme_default: PatternStyle,
) -> Option<PatternStyle> {
    let style = match configured {
        PatternStyle::ThemeDefault => theme_default,
        other => other,
    };
    match style {
        PatternStyle::None | PatternStyle::ThemeDefault => None,
        concrete => Some(concrete),
    }
}

/// Renders lightweight procedural Japanese-inspired vector patterns inside `rect`.
/// Caller ensures text/controls sit above this layer and opacity remains subtle.
pub fn render_pattern_overlay(
    painter: &egui::Painter,
    rect: Rect,
    tokens: &ThemeTokens,
    pattern: &PatternConfig,
    theme_default_pattern: PatternStyle,
    phase: f32,
) {
    if !pattern.enabled {
        return;
    }
    let Some(style) = resolve_concrete_style(pattern.style, theme_default_pattern) else {
        return;
    };

    let base_opacity = pattern.opacity.clamp(0.0, 0.45);
    let intensity = pattern.intensity.clamp(0.0, 1.5);
    let effective_alpha = ((base_opacity * intensity).clamp(0.01, 0.45) * 255.0) as u8;
    if effective_alpha == 0 {
        return;
    }
    let scale = pattern.scale.clamp(0.5, 2.5);

    let p_clip = match pattern.placement {
        PatternPlacement::FullCanvas => rect,
        PatternPlacement::HeaderAndMargins => Rect::from_min_max(
            rect.min,
            Pos2::new(rect.right(), (rect.top() + 112.0).min(rect.bottom())),
        ),
        PatternPlacement::SubtleCorner => {
            let w = (rect.width() * 0.44).max(160.0);
            let h = (rect.height() * 0.48).max(140.0);
            Rect::from_min_max(
                Pos2::new(rect.right() - w, rect.top()),
                Pos2::new(rect.right(), rect.top() + h),
            )
        }
        PatternPlacement::BehindInput => Rect::from_min_max(
            Pos2::new(rect.left(), (rect.top() + 48.0).min(rect.bottom())),
            Pos2::new(rect.right(), (rect.top() + 114.0).min(rect.bottom())),
        ),
    };

    let clipped = painter.with_clip_rect(p_clip.intersect(rect));
    let drift = if pattern.animate {
        phase.sin() * 6.0
    } else {
        0.0
    };

    let primary_c = Color32::from_rgba_unmultiplied(
        tokens.accent.primary.r,
        tokens.accent.primary.g,
        tokens.accent.primary.b,
        effective_alpha,
    );
    let secondary_c = Color32::from_rgba_unmultiplied(
        tokens.accent.secondary.r,
        tokens.accent.secondary.g,
        tokens.accent.secondary.b,
        (effective_alpha as f32 * 0.85) as u8,
    );
    let tertiary_c = Color32::from_rgba_unmultiplied(
        tokens.accent.tertiary.r,
        tokens.accent.tertiary.g,
        tokens.accent.tertiary.b,
        (effective_alpha as f32 * 0.72) as u8,
    );
    let rule_c = Color32::from_rgba_unmultiplied(
        tokens.border.default.r,
        tokens.border.default.g,
        tokens.border.default.b,
        (effective_alpha as f32 * 0.90) as u8,
    );

    match style {
        PatternStyle::Seigaiha => {
            draw_seigaiha(&clipped, p_clip, scale, drift, primary_c, secondary_c)
        }
        PatternStyle::Asanoha => draw_asanoha(&clipped, p_clip, scale, drift, rule_c, primary_c),
        PatternStyle::InkWash => {
            draw_ink_wash(&clipped, p_clip, scale, drift, primary_c, tertiary_c)
        }
        PatternStyle::Bamboo => draw_bamboo(&clipped, p_clip, scale, drift, primary_c, secondary_c),
        PatternStyle::PaperGrain => draw_paper_grain(&clipped, p_clip, scale, rule_c, secondary_c),
        PatternStyle::RetroGrid => draw_retro_grid(
            &clipped, p_clip, scale, drift, primary_c, tertiary_c, rule_c,
        ),
        PatternStyle::MochiCircles => {
            draw_mochi_circles(&clipped, p_clip, scale, drift, primary_c, tertiary_c)
        }
        PatternStyle::Brushstroke => draw_brushstrokes(
            &clipped, p_clip, scale, drift, primary_c, tertiary_c, rule_c,
        ),
        PatternStyle::ThemeDefault | PatternStyle::None => {}
    }

    if pattern.placement == PatternPlacement::HeaderAndMargins && rect.height() > 180.0 {
        let bottom_strip =
            Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 84.0), rect.max);
        let bottom_clipped = painter.with_clip_rect(bottom_strip.intersect(rect));
        if matches!(style, PatternStyle::Seigaiha) {
            draw_seigaiha(
                &bottom_clipped,
                bottom_strip,
                scale,
                -drift,
                primary_c,
                secondary_c,
            );
        } else if matches!(style, PatternStyle::RetroGrid) {
            draw_retro_grid(
                &bottom_clipped,
                bottom_strip,
                scale,
                -drift,
                primary_c,
                tertiary_c,
                rule_c,
            );
        }
    }
}

fn draw_seigaiha(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    c1: Color32,
    c2: Color32,
) {
    let radius = 34.0 * scale;
    let step_x = radius * 2.0;
    let step_y = radius * 0.95;
    let mut row = 0_i32;
    let mut y = rect.top() + radius * 0.6;
    while y < rect.bottom() + radius {
        let offset = if row % 2 == 0 { 0.0 } else { radius };
        let mut x = rect.left() - radius + offset + drift;
        while x < rect.right() + radius {
            for (ring, col) in [(1.0, c1), (0.66, c2), (0.34, c1)] {
                draw_upper_arc(painter, Pos2::new(x, y), radius * ring, 1.0, col);
            }
            x += step_x;
        }
        row += 1;
        y += step_y;
    }
}

fn draw_upper_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    stroke_w: f32,
    color: Color32,
) {
    const SEGS: usize = 14;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let angle = std::f32::consts::PI * (i as f32 / SEGS as f32);
        pts.push(Pos2::new(
            center.x - angle.cos() * radius,
            center.y - angle.sin() * radius,
        ));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, color)));
}

fn draw_asanoha(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    c1: Color32,
    c2: Color32,
) {
    let cell = 64.0 * scale;
    let stroke_outer = Stroke::new(0.85, c1);
    let stroke_inner = Stroke::new(0.65, c2);
    let mut row = 0_i32;
    let mut y = rect.top();
    while y < rect.bottom() + cell {
        let x_off = if row % 2 == 0 { 0.0 } else { cell * 0.5 };
        let mut x = rect.left() - cell * 0.5 + x_off + drift;
        while x < rect.right() + cell {
            let center = Pos2::new(x + cell * 0.5, y + cell * 0.5);
            let mut hex_pts = [Pos2::ZERO; 6];
            for (k, pt) in hex_pts.iter_mut().enumerate() {
                let ang = (k as f32) * std::f32::consts::FRAC_PI_3;
                *pt = Pos2::new(
                    center.x + ang.cos() * cell * 0.5,
                    center.y + ang.sin() * cell * 0.5,
                );
            }
            for k in 0..6 {
                painter.line_segment([hex_pts[k], hex_pts[(k + 1) % 6]], stroke_outer);
                painter.line_segment([center, hex_pts[k]], stroke_inner);
            }
            x += cell;
        }
        row += 1;
        y += cell * 0.866;
    }
}

fn draw_ink_wash(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    ink_c: Color32,
    seal_c: Color32,
) {
    let w = rect.width().max(120.0);
    let h = rect.height().max(120.0);
    // Soft translucent mist ellipses + distant mountain ridges
    let mist_a = ink_c.gamma_multiply(0.45);
    painter.circle_filled(
        Pos2::new(rect.right() - w * 0.18 + drift, rect.top() + h * 0.24),
        74.0 * scale,
        mist_a,
    );
    painter.circle_filled(
        Pos2::new(
            rect.left() + w * 0.22 - drift * 0.6,
            rect.bottom() - h * 0.16,
        ),
        96.0 * scale,
        mist_a,
    );

    // Distant suibokuga mountain silhouettes along bottom edge
    let base_y = rect.bottom();
    let ridge_pts = [
        Pos2::new(rect.left(), base_y),
        Pos2::new(rect.left() + w * 0.16, base_y - h * 0.12 * scale.min(1.4)),
        Pos2::new(rect.left() + w * 0.34, base_y - h * 0.06 * scale.min(1.4)),
        Pos2::new(rect.left() + w * 0.56, base_y - h * 0.16 * scale.min(1.4)),
        Pos2::new(rect.left() + w * 0.78, base_y - h * 0.09 * scale.min(1.4)),
        Pos2::new(rect.right(), base_y - h * 0.13 * scale.min(1.4)),
        Pos2::new(rect.right(), base_y),
    ];
    painter.add(egui::Shape::convex_polygon(
        ridge_pts.to_vec(),
        ink_c.gamma_multiply(0.32),
        Stroke::NONE,
    ));

    // Restrained vermilion seal mark in upper right corner
    let seal_pos = Pos2::new(rect.right() - 28.0, rect.top() + 30.0);
    painter.rect_stroke(
        Rect::from_center_size(seal_pos, Vec2::splat(16.0 * scale.min(1.4))),
        egui::CornerRadius::same(2),
        Stroke::new(1.1, seal_c),
        egui::StrokeKind::Inside,
    );
}

fn draw_bamboo(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    c1: Color32,
    c2: Color32,
) {
    let spacing = 92.0 * scale;
    let node_step = 68.0 * scale;
    let mut idx = 0_usize;
    let mut x = rect.left() + 44.0 + drift;
    while x < rect.right() {
        let sway = ((idx as f32) * 1.3).sin() * 4.0;
        let col = if idx.is_multiple_of(2) { c1 } else { c2 };
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x + sway, rect.bottom())],
            Stroke::new(1.1, col),
        );
        let mut y = rect.top() + 34.0 + ((idx % 3) as f32 * 18.0);
        while y < rect.bottom() {
            let t = (y - rect.top()) / rect.height().max(1.0);
            let nx = x + sway * t;
            painter.line_segment(
                [Pos2::new(nx - 4.5, y), Pos2::new(nx + 4.5, y)],
                Stroke::new(1.4, col),
            );
            // Minimal botanical leaf strokes on alternate nodes
            if (idx + (y as usize)).is_multiple_of(2) {
                painter.line_segment(
                    [
                        Pos2::new(nx, y),
                        Pos2::new(nx + 18.0 * scale, y - 9.0 * scale),
                    ],
                    Stroke::new(0.9, c2),
                );
            }
            y += node_step;
        }
        idx += 1;
        x += spacing;
    }
}

fn draw_paper_grain(painter: &egui::Painter, rect: Rect, scale: f32, c1: Color32, c2: Color32) {
    let step = (36.0 * scale).max(20.0);
    let mut seed: u32 = 0x9E37_79B9;
    let mut y = rect.top() + 12.0;
    while y < rect.bottom() {
        let mut x = rect.left() + 12.0;
        while x < rect.right() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let dx = ((seed & 0xFF) as f32 / 255.0 - 0.5) * 18.0 * scale;
            let dy = (((seed >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 6.0 * scale;
            let len = 8.0 + (((seed >> 16) & 0xF) as f32) * 0.9 * scale;
            let col = if (seed >> 24) & 1 == 0 { c1 } else { c2 };
            painter.line_segment(
                [
                    Pos2::new(x + dx, y + dy),
                    Pos2::new(x + dx + len, y + dy + 1.5),
                ],
                Stroke::new(0.7, col),
            );
            x += step;
        }
        y += step * 0.85;
    }
}

fn draw_retro_grid(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    sunset_c: Color32,
    teal_c: Color32,
    grid_c: Color32,
) {
    // Sunset disc in top-right quadrant
    let sun_center = Pos2::new(rect.right() - 120.0, rect.top() + rect.height() * 0.34);
    let sun_r = 44.0 * scale.min(1.5);
    painter.circle_filled(sun_center, sun_r, sunset_c.gamma_multiply(0.50));

    // Fine retro horizontal scanlines across height
    let scan_step = (12.0 * scale).max(8.0);
    let mut y = rect.top() + (drift.abs() % scan_step);
    while y < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(0.5, grid_c.gamma_multiply(0.55)),
        );
        y += scan_step;
    }

    // Subtle orthogonal poster grid in lower third
    let horizon = rect.bottom() - rect.height() * 0.30;
    let col_step = 56.0 * scale;
    let mut x = rect.left() + drift;
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, horizon), Pos2::new(x, rect.bottom())],
            Stroke::new(0.7, teal_c.gamma_multiply(0.65)),
        );
        x += col_step;
    }
}

fn draw_mochi_circles(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    rose_c: Color32,
    lav_c: Color32,
) {
    // Stationery dot grid
    let dot_step = (26.0 * scale).max(16.0);
    let dot_c = rose_c.gamma_multiply(0.55);
    let mut y = rect.top() + 18.0;
    while y < rect.bottom() {
        let mut x = rect.left() + 18.0;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.1, dot_c);
            x += dot_step;
        }
        y += dot_step;
    }

    // Soft organic circles & sakura petal motifs
    let bubbles = [
        (0.14, 0.25, 28.0, rose_c),
        (0.86, 0.22, 34.0, lav_c),
        (0.76, 0.78, 42.0, rose_c),
        (0.24, 0.80, 22.0, lav_c),
    ];
    for (fx, fy, r, col) in bubbles {
        painter.circle_filled(
            Pos2::new(
                rect.left() + rect.width() * fx + drift * 0.5,
                rect.top() + rect.height() * fy,
            ),
            r * scale.min(1.5),
            col.gamma_multiply(0.35),
        );
    }
}

fn draw_brushstrokes(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    drift: f32,
    crimson_c: Color32,
    cyan_c: Color32,
    grid_c: Color32,
) {
    // Subtle Japanese city grid lines
    let cell = 72.0 * scale;
    let mut x = rect.left() + drift;
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(0.6, grid_c.gamma_multiply(0.65)),
        );
        x += cell;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(0.6, grid_c.gamma_multiply(0.65)),
        );
        y += cell;
    }

    // Restrained katana diagonal strokes & crisp edge neon lines
    let slash_w = rect.height() * 0.65;
    painter.line_segment(
        [
            Pos2::new(rect.right() - 180.0 * scale + drift, rect.top() + 20.0),
            Pos2::new(
                rect.right() - 180.0 * scale - slash_w * 0.55 + drift,
                rect.top() + 20.0 + slash_w,
            ),
        ],
        Stroke::new(1.8, crimson_c),
    );
    painter.line_segment(
        [
            Pos2::new(rect.right() - 152.0 * scale + drift, rect.top() + 42.0),
            Pos2::new(
                rect.right() - 152.0 * scale - slash_w * 0.45 + drift,
                rect.top() + 42.0 + slash_w * 0.8,
            ),
        ],
        Stroke::new(1.0, cyan_c),
    );
}
