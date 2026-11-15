//! Glossy "media-player skin" painting helpers.
//!
//! egui has no gradient fill, so panels and buttons get their brushed-chrome
//! look from a two-stop vertical gradient mesh, a translucent gloss band over
//! the top, and light/dark bevel edges. Everything here returns or paints
//! plain `Shape`s so callers can drop a panel background into a reserved paint
//! slot (behind content) or paint a button inline.

use egui::{pos2, Color32, Mesh, Painter, Pos2, Rect, Rounding, Shape, Stroke};

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// A vertical two-stop gradient across `rect`, as a mesh (square corners).
pub fn vgrad(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    Shape::Mesh(mesh)
}

/// A left-to-right gradient through an arbitrary list of colours, as a mesh
/// strip - used to render a custom scene's palette as a tile background.
pub fn hgrad_multi(rect: Rect, colors: &[Color32]) -> Shape {
    if colors.is_empty() {
        return Shape::Noop;
    }
    if colors.len() == 1 {
        return Shape::rect_filled(rect, Rounding::ZERO, colors[0]);
    }
    let mut mesh = Mesh::default();
    let n = colors.len();
    for (i, &c) in colors.iter().enumerate() {
        let x = rect.min.x + rect.width() * i as f32 / (n - 1) as f32;
        mesh.colored_vertex(pos2(x, rect.min.y), c);
        mesh.colored_vertex(pos2(x, rect.max.y), c);
    }
    for i in 0..(n - 1) as u32 {
        let l = i * 2;
        mesh.add_triangle(l, l + 1, l + 2);
        mesh.add_triangle(l + 1, l + 3, l + 2);
    }
    Shape::Mesh(mesh)
}

/// A vertically-shaded filled disc (top lighter, bottom darker) as a triangle
/// fan - a round metallic bezel that leaves the corners transparent so it
/// blends into whatever is behind it, unlike the square [`vgrad`].
///
/// Meshes aren't anti-aliased by egui (only its own shapes are), so the rim
/// gets a one-pixel feather: an outer ring of vertices fading to transparent.
/// Without it small discs - the colour dots especially - look stair-stepped.
pub fn vgrad_circle(center: Pos2, radius: f32, top: Color32, bottom: Color32) -> Shape {
    let mut mesh = Mesh::default();
    fan(&mut mesh, center, radius, lerp_color(top, bottom, 0.5), |p| {
        let t = (p.y - (center.y - radius)) / (2.0 * radius); // 0 top .. 1 bottom
        lerp_color(top, bottom, t)
    });
    Shape::Mesh(mesh)
}

/// A filled disc whose rim colour is `rim(angle 0..1 clockwise from 12
/// o'clock)` and whose centre is `mid` - a hue wheel, for instance - with the
/// same feathered edge as [`vgrad_circle`].
pub fn wheel(center: Pos2, radius: f32, mid: Color32, rim: impl Fn(f32) -> Color32) -> Shape {
    let mut mesh = Mesh::default();
    fan(&mut mesh, center, radius, mid, |p| {
        let a = (p.x - center.x).atan2(-(p.y - center.y)) / std::f32::consts::TAU;
        rim(a.rem_euclid(1.0))
    });
    Shape::Mesh(mesh)
}

/// Triangle fan plus a feathered rim. `col` gives the colour at a rim point.
fn fan(mesh: &mut Mesh, c: Pos2, radius: f32, mid: Color32, col: impl Fn(Pos2) -> Color32) {
    // Enough segments that the polygon never shows, even on big knobs.
    let seg = ((radius * 2.5) as u32).clamp(32, 128);
    let feather = 0.6;
    mesh.colored_vertex(c, mid);
    for i in 0..=seg {
        let a = std::f32::consts::TAU * i as f32 / seg as f32;
        let (cs, sn) = (a.cos(), a.sin());
        let inner = pos2(c.x + (radius - feather) * cs, c.y + (radius - feather) * sn);
        let outer = pos2(c.x + (radius + feather) * cs, c.y + (radius + feather) * sn);
        let k = col(pos2(c.x + radius * cs, c.y + radius * sn));
        mesh.colored_vertex(inner, k);
        mesh.colored_vertex(outer, Color32::TRANSPARENT);
    }
    for i in 0..seg {
        let (a, b) = (1 + i * 2, 1 + (i + 1) * 2); // inner vertices
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b + 1, b);
    }
}

/// A glossy beveled panel background bundled as one `Shape`, suitable for a
/// reserved paint slot so it renders behind the panel's content:
///
/// ```ignore
/// let slot = ui.painter().add(Shape::Noop);
/// let r = Frame::none().inner_margin(m).show(ui, |ui| { ... });
/// ui.painter().set(slot, skin::panel(r.response.rect, top, bot, edge));
/// ```
pub fn panel(rect: Rect, top: Color32, bottom: Color32, edge: Color32) -> Shape {
    let gloss = Rect::from_min_max(
        rect.min,
        pos2(rect.max.x, rect.min.y + rect.height() * 0.42),
    );
    Shape::Vec(vec![
        vgrad(rect, top, bottom),
        // sheen across the top
        vgrad(
            gloss,
            Color32::from_white_alpha(24),
            Color32::from_white_alpha(0),
        ),
        // bright top bevel, dark bottom bevel
        Shape::line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, Color32::from_white_alpha(38)),
        ),
        Shape::line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, Color32::from_black_alpha(130)),
        ),
        Shape::rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0, edge)),
    ])
}

/// Paint a glossy, beveled, rectangular button in `rect` (period-authentic
/// media-player buttons are square with bevels, which also sidesteps the
/// gradient mesh's square corners).
pub fn button(
    painter: &Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
    edge: Color32,
    gloss_alpha: u8,
    glow: Option<Color32>,
) {
    painter.add(vgrad(rect, top, bottom));
    let gloss = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y));
    painter.add(vgrad(
        gloss,
        Color32::from_white_alpha(gloss_alpha),
        Color32::from_white_alpha(0),
    ));
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, Color32::from_white_alpha(gloss_alpha.saturating_add(24))),
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, Color32::from_black_alpha(140)),
    );
    if let Some(g) = glow {
        painter.rect_stroke(rect.expand(1.0), Rounding::ZERO, Stroke::new(1.0, g));
    }
    painter.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.0, edge));
}
