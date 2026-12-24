//! Low-level painting helpers: gradient fills, glows and vector icons.
//!
//! egui fills shapes with one colour; the aurora gradient and soft glows are
//! built here as small vertex-coloured meshes with a one-pixel feathered edge
//! for anti-aliasing. Icons are drawn as vectors so they stay crisp at any
//! scale and match the type weight.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use eframe::egui::{
    epaint::{CubicBezierShape, Mesh, PathShape, PathStroke},
    pos2, vec2, Color32, Painter, Pos2, Rect, Shadow, Shape, Stroke, Vec2,
};

use crate::theme::{fade, Tokens};

/// Outline of a rounded rectangle, clockwise from the top-left corner.
pub fn rounded_rect_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    if r < 0.5 {
        return vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    }
    let segments = ((r * 0.6).ceil() as usize).clamp(3, 16);
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), PI),
        (pos2(rect.right() - r, rect.top() + r), PI + FRAC_PI_2),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
    ];
    let mut points = Vec::with_capacity(4 * (segments + 1));
    for (center, start) in corners {
        for i in 0..=segments {
            let a = start + FRAC_PI_2 * i as f32 / segments as f32;
            points.push(center + r * Vec2::angled(a));
        }
    }
    points
}

/// Per-vertex outward normals of a closed, clockwise polygon (screen coordinates).
fn outward_normals(points: &[Pos2]) -> Vec<Vec2> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let prev = points[(i + n - 1) % n];
            let next = points[(i + 1) % n];
            let d = (next - prev).normalized();
            // Clockwise in a y-down space: the outward normal is (dy, -dx).
            vec2(d.y, -d.x)
        })
        .collect()
}

/// Stroke a closed polygon with a colour that varies by position.
pub fn stroke_closed(painter: &Painter, points: &[Pos2], width: f32, color_at: impl Fn(Pos2) -> Color32) {
    if points.len() < 3 {
        return;
    }
    let feather = 1.0 / painter.ctx().pixels_per_point();
    let normals = outward_normals(points);
    let n = points.len() as u32;
    let half = width * 0.5;
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(points.len() * 4);
    for (p, nrm) in points.iter().zip(&normals) {
        let c = color_at(*p);
        mesh.colored_vertex(*p + *nrm * (half + feather), Color32::TRANSPARENT);
        mesh.colored_vertex(*p + *nrm * half, c);
        mesh.colored_vertex(*p - *nrm * half, c);
        mesh.colored_vertex(*p - *nrm * (half + feather), Color32::TRANSPARENT);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        for k in 0..3 {
            let (a, b) = (4 * i + k, 4 * i + k + 1);
            let (c, d) = (4 * j + k, 4 * j + k + 1);
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// Fill a rounded rectangle with a colour that varies by position.
///
/// The interior is built from vertical strips (so multi-stop horizontal
/// gradients interpolate correctly, without the bow-tie artefacts of a
/// centre fan), and the outline gets a one-pixel feather for anti-aliasing.
pub fn fill_rounded(painter: &Painter, rect: Rect, radius: f32, color_at: impl Fn(Pos2) -> Color32) {
    if rect.width() < 0.5 || rect.height() < 0.5 {
        return;
    }
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let feather = 1.0 / painter.ctx().pixels_per_point();
    let outline = rounded_rect_points(rect, r);
    // Column positions: every outline x (corner arcs) plus regular interior steps.
    let mut xs: Vec<f32> = outline.iter().map(|p| p.x).collect();
    let step = 6.0;
    let mut x = rect.left() + r;
    while x < rect.right() - r {
        xs.push(x);
        x += step;
    }
    xs.push(rect.left());
    xs.push(rect.right());
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    let extent = |x: f32| {
        let dx = if x < rect.left() + r {
            rect.left() + r - x
        } else if x > rect.right() - r {
            x - (rect.right() - r)
        } else {
            0.0
        };
        let inset = r - (r * r - dx.min(r) * dx.min(r)).max(0.0).sqrt();
        (rect.top() + inset, rect.bottom() - inset)
    };
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(xs.len() * 2 + outline.len() * 2);
    for &x in &xs {
        let (y0, y1) = extent(x);
        mesh.colored_vertex(pos2(x, y0), color_at(pos2(x, y0)));
        mesh.colored_vertex(pos2(x, y1), color_at(pos2(x, y1)));
    }
    for i in 0..xs.len().saturating_sub(1) as u32 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    // Anti-aliasing feather around the outline.
    let base = mesh.vertices.len() as u32;
    let normals = outward_normals(&outline);
    for (p, n) in outline.iter().zip(&normals) {
        mesh.colored_vertex(*p, color_at(*p));
        mesh.colored_vertex(*p + *n * feather, Color32::TRANSPARENT);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b, c, d) = (base + 2 * i, base + 2 * i + 1, base + 2 * j, base + 2 * j + 1);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// The aurora gradient across `rect` from left to right, with an optional
/// slight diagonal so it reads as light rather than a flat band.
pub fn aurora_at(tokens: &Tokens, rect: Rect, alpha: f32) -> impl Fn(Pos2) -> Color32 + '_ {
    move |p: Pos2| fade(tokens.aurora(diagonal(rect, p)), alpha)
}

/// Where `p` lies along the gradient across `rect`: 0..1, slightly tilted.
fn diagonal(rect: Rect, p: Pos2) -> f32 {
    ((p.x - rect.left()) / rect.width().max(1.0)) * 0.85
        + ((p.y - rect.top()) / rect.height().max(1.0)) * 0.15
}

/// Like [`aurora_rect`], in the shades that carry button text.
pub fn aurora_button(painter: &Painter, tokens: &Tokens, rect: Rect, radius: f32, alpha: f32) {
    fill_rounded(painter, rect, radius, |p| fade(tokens.aurora_fill(diagonal(rect, p)), alpha));
}

/// A rounded rectangle filled with the aurora gradient.
pub fn aurora_rect(painter: &Painter, tokens: &Tokens, rect: Rect, radius: f32, alpha: f32) {
    fill_rounded(painter, rect, radius, aurora_at(tokens, rect, alpha));
}

/// A rounded rectangle outlined with the aurora gradient.
pub fn aurora_outline(painter: &Painter, tokens: &Tokens, rect: Rect, radius: f32, width: f32) {
    stroke_closed(painter, &rounded_rect_points(rect, radius), width, aurora_at(tokens, rect, 1.0));
}

/// A soft round glow: bright centre, smooth falloff to transparent.
pub fn radial_glow(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    if radius <= 0.5 || color.a() == 0 {
        return;
    }
    // Rings at these radii/intensities approximate a Gaussian with few vertices.
    const RINGS: [(f32, f32); 4] = [(0.0, 1.0), (0.3, 0.62), (0.62, 0.22), (1.0, 0.0)];
    let segments = 40u32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for &(r, k) in &RINGS[1..] {
        for s in 0..segments {
            let a = TAU * s as f32 / segments as f32;
            mesh.colored_vertex(center + radius * r * Vec2::angled(a), fade(color, k));
        }
    }
    for s in 0..segments {
        let t = (s + 1) % segments;
        mesh.add_triangle(0, 1 + s, 1 + t);
        for ring in 0..2 {
            let base = 1 + ring * segments;
            let next = base + segments;
            mesh.add_triangle(base + s, next + s, base + t);
            mesh.add_triangle(base + t, next + s, next + t);
        }
    }
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// A blurred rounded rectangle, used as coloured glow or soft shadow.
pub fn soft_rect(painter: &Painter, rect: Rect, radius: u8, blur: u8, spread: u8, color: Color32) {
    let shadow = Shadow { offset: [0, 0], blur, spread, color };
    painter.add(shadow.as_shape(rect, radius));
}

/// Vector icons, drawn on a 24-unit grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Equalizer bars: "now playing".
    NowPlaying,
    /// 2x2 tiles: gallery.
    Gallery,
    /// A monitor: instances.
    Screens,
    /// Sliders: tune.
    Tune,
    /// Gear: settings.
    Settings,
    /// Previous.
    Prev,
    /// Next.
    Next,
    /// Play / resume.
    Play,
    /// Pause.
    Pause,
    /// Shuffle / random.
    Shuffle,
    /// Enter full screen.
    Fullscreen,
    /// Add.
    Plus,
    /// Stop.
    Stop,
    /// Search.
    Search,
    /// Done.
    Check,
    /// Close / clear.
    Close,
    /// Reset to default.
    Reset,
    /// Power: start.
    Power,
    /// Open externally.
    External,
    /// A desktop layer (screen with a band at the bottom).
    DesktopLayer,
    /// A window.
    Window,
    /// A four-point sparkle.
    Sparkle,
    /// A pencil: edit.
    Edit,
    /// A pin: keep this one.
    Pin,
    /// A line chart: usage history.
    Usage,
}

/// Paint `icon` centred in `rect`, sized to the smaller side.
pub fn icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height());
    let scale = size / 24.0;
    let origin = rect.center() - vec2(12.0, 12.0) * scale;
    let p = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let w = (1.8 * scale).max(1.2);
    let stroke = Stroke::new(w, color);
    let line = |pts: Vec<Pos2>| {
        painter.add(PathShape::line(pts, PathStroke::new(w, color)));
    };
    let closed = |pts: Vec<Pos2>| {
        painter.add(PathShape::closed_line(pts, PathStroke::new(w, color)));
    };
    let fill = |pts: Vec<Pos2>| {
        painter.add(PathShape::convex_polygon(pts, color, Stroke::NONE));
    };
    let bar = |x: f32, y0: f32, y1: f32| {
        painter.line_segment([p(x, y0), p(x, y1)], Stroke::new(w * 1.25, color));
        painter.circle_filled(p(x, y0), w * 0.62, color);
        painter.circle_filled(p(x, y1), w * 0.62, color);
    };
    match icon {
        Icon::NowPlaying => {
            bar(6.5, 9.0, 15.0);
            bar(12.0, 5.0, 19.0);
            bar(17.5, 8.0, 16.0);
        }
        Icon::Gallery => {
            for (x, y) in [(4.0, 4.0), (13.0, 4.0), (4.0, 13.0), (13.0, 13.0)] {
                let r = Rect::from_min_size(p(x, y), vec2(7.0, 7.0) * scale);
                painter.rect_stroke(r, 2.0 * scale, stroke, eframe::egui::StrokeKind::Middle);
            }
        }
        Icon::Screens => {
            let r = Rect::from_min_max(p(3.0, 4.5), p(21.0, 16.5));
            painter.rect_stroke(r, 2.5 * scale, stroke, eframe::egui::StrokeKind::Middle);
            line(vec![p(12.0, 16.5), p(12.0, 19.5)]);
            line(vec![p(8.0, 19.5), p(16.0, 19.5)]);
        }
        Icon::Tune => {
            for (y, knob) in [(6.0, 15.0), (12.0, 8.0), (18.0, 13.0)] {
                line(vec![p(4.0, y), p(20.0, y)]);
                painter.circle_filled(p(knob, y), 2.6 * scale, color);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(p(12.0, 12.0), 3.2 * scale, stroke);
            painter.circle_stroke(p(12.0, 12.0), 6.8 * scale, stroke);
            for i in 0..8 {
                let a = TAU * i as f32 / 8.0;
                let d = Vec2::angled(a);
                painter.line_segment(
                    [p(12.0, 12.0) + d * 6.8 * scale, p(12.0, 12.0) + d * 9.4 * scale],
                    Stroke::new(w * 1.4, color),
                );
            }
        }
        Icon::Prev => {
            fill(vec![p(18.5, 6.0), p(18.5, 18.0), p(8.5, 12.0)]);
            bar(6.0, 6.5, 17.5);
        }
        Icon::Next => {
            fill(vec![p(5.5, 6.0), p(15.5, 12.0), p(5.5, 18.0)]);
            bar(18.0, 6.5, 17.5);
        }
        Icon::Play => fill(vec![p(7.5, 5.0), p(19.0, 12.0), p(7.5, 19.0)]),
        Icon::Pause => {
            for x in [8.0, 16.0] {
                let r = Rect::from_min_max(p(x - 2.0, 5.5), p(x + 2.0, 18.5));
                painter.rect_filled(r, 1.2 * scale, color);
            }
        }
        Icon::Shuffle => {
            let curve = |a: Pos2, b: Pos2| {
                let mid = (b.x - a.x) * 0.5;
                painter.add(CubicBezierShape::from_points_stroke(
                    [a, pos2(a.x + mid, a.y), pos2(b.x - mid, b.y), b],
                    false,
                    Color32::TRANSPARENT,
                    PathStroke::new(w, color),
                ));
            };
            curve(p(3.5, 7.0), p(18.5, 17.0));
            curve(p(3.5, 17.0), p(18.5, 7.0));
            line(vec![p(16.0, 4.5), p(19.5, 7.0), p(16.0, 9.5)]);
            line(vec![p(16.0, 14.5), p(19.5, 17.0), p(16.0, 19.5)]);
        }
        Icon::Fullscreen => {
            line(vec![p(4.0, 9.0), p(4.0, 4.0), p(9.0, 4.0)]);
            line(vec![p(15.0, 4.0), p(20.0, 4.0), p(20.0, 9.0)]);
            line(vec![p(20.0, 15.0), p(20.0, 20.0), p(15.0, 20.0)]);
            line(vec![p(9.0, 20.0), p(4.0, 20.0), p(4.0, 15.0)]);
        }
        Icon::Plus => {
            line(vec![p(12.0, 5.0), p(12.0, 19.0)]);
            line(vec![p(5.0, 12.0), p(19.0, 12.0)]);
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_min_max(p(6.5, 6.5), p(17.5, 17.5)), 2.5 * scale, color);
        }
        Icon::Search => {
            painter.circle_stroke(p(10.5, 10.5), 5.8 * scale, stroke);
            line(vec![p(15.0, 15.0), p(19.5, 19.5)]);
        }
        Icon::Check => {
            line(vec![p(5.0, 12.5), p(10.0, 17.5), p(19.0, 7.0)]);
        }
        Icon::Close => {
            line(vec![p(6.5, 6.5), p(17.5, 17.5)]);
            line(vec![p(17.5, 6.5), p(6.5, 17.5)]);
        }
        Icon::Edit => {
            // A pencil leaning right: body, tip, and the line it draws.
            line(vec![p(15.5, 5.0), p(19.0, 8.5), p(9.0, 18.5), p(5.0, 19.0), p(5.5, 15.0), p(15.5, 5.0)]);
            line(vec![p(13.0, 7.5), p(16.5, 11.0)]);
        }
        Icon::Reset => {
            let c = p(12.0, 12.0);
            let r = 6.8 * scale;
            let pts: Vec<Pos2> =
                (0..=20).map(|i| c + r * Vec2::angled(-PI * 0.95 + 1.55 * PI * i as f32 / 20.0)).collect();
            line(pts);
            let tip = c + r * Vec2::angled(-PI * 0.95);
            line(vec![tip + vec2(-0.5, -4.2) * scale, tip, tip + vec2(4.0, -0.8) * scale]);
        }
        Icon::Power => {
            let c = p(12.0, 13.0);
            let r = 7.0 * scale;
            let pts: Vec<Pos2> =
                (0..=24).map(|i| c + r * Vec2::angled(-PI * 0.32 + 1.64 * PI * i as f32 / 24.0)).collect();
            line(pts);
            line(vec![p(12.0, 3.5), p(12.0, 11.0)]);
        }
        Icon::External => {
            line(vec![p(11.0, 5.0), p(5.0, 5.0), p(5.0, 19.0), p(19.0, 19.0), p(19.0, 13.0)]);
            line(vec![p(14.0, 5.0), p(19.0, 5.0), p(19.0, 10.0)]);
            line(vec![p(19.0, 5.0), p(11.5, 12.5)]);
        }
        Icon::DesktopLayer => {
            let r = Rect::from_min_max(p(3.0, 4.5), p(21.0, 18.5));
            painter.rect_stroke(r, 2.5 * scale, stroke, eframe::egui::StrokeKind::Middle);
            painter.rect_filled(Rect::from_min_max(p(5.5, 13.0), p(18.5, 16.0)), 1.0 * scale, color);
        }
        Icon::Window => {
            let r = Rect::from_min_max(p(3.5, 5.0), p(20.5, 19.0));
            closed(rounded_rect_points(r, 2.5 * scale));
            line(vec![p(3.5, 9.0), p(20.5, 9.0)]);
        }
        Icon::Usage => {
            // Axes and a line going up and down: a history.
            line(vec![p(4.0, 4.0), p(4.0, 20.0), p(20.5, 20.0)]);
            line(vec![p(7.5, 15.5), p(11.0, 10.5), p(14.5, 13.5), p(19.5, 6.5)]);
        }
        Icon::Pin => {
            // A push pin: head, body widening to a collar, and the needle.
            line(vec![p(8.0, 3.5), p(16.0, 3.5)]);
            line(vec![p(9.5, 3.5), p(9.5, 9.5), p(6.0, 14.0), p(18.0, 14.0), p(14.5, 9.5), p(14.5, 3.5)]);
            line(vec![p(12.0, 14.0), p(12.0, 20.5)]);
        }
        Icon::Sparkle => {
            let c = p(12.0, 12.0);
            let mut pts = Vec::new();
            for i in 0..8 {
                let a = -FRAC_PI_2 + TAU * i as f32 / 8.0;
                let r = if i % 2 == 0 { 9.0 } else { 2.6 } * scale;
                pts.push(c + r * Vec2::angled(a));
            }
            // The star is concave: fill it as two triangles per point.
            for i in 0..4 {
                let tip = pts[2 * i];
                fill(vec![c, pts[(2 * i + 7) % 8], tip]);
                fill(vec![c, tip, pts[2 * i + 1]]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_points_stay_inside() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 40.0));
        let pts = rounded_rect_points(rect, 12.0);
        assert!(pts.len() > 8);
        for p in &pts {
            assert!(rect.expand(0.01).contains(*p), "{p:?} outside {rect:?}");
        }
        assert_eq!(rounded_rect_points(rect, 0.0).len(), 4);
    }

    #[test]
    fn normals_point_outward() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
        let pts = rounded_rect_points(rect, 0.0);
        let normals = outward_normals(&pts);
        for (p, n) in pts.iter().zip(normals) {
            let outside = *p + n;
            assert!(!rect.contains(outside), "normal at {p:?} points inward");
        }
    }
}
