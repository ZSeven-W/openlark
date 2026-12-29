//! Shared paint vocabulary for both source and note graphs. Geometry is in
//! logical pixels so text, node bounds and pointer hit tests share a scale.
use crate::theme::OpenLarkTheme;
use jian_ui::{prelude::*, Painter};
use jian_widgets::TextLayout;

pub(crate) fn grid(p: &mut dyn Painter, b: Rect, t: OpenLarkTheme) {
    let ink = t.kit.text_muted.with_alpha(0.19);
    for y in (12..b.size.y as usize).step_by(22) {
        for x in (12..b.size.x as usize).step_by(22) {
            let at = b.origin + Point2D::new(x as f32, y as f32);
            p.fill_round_rect(Rect::xywh(at.x, at.y, 1.6, 1.6), 0.8, ink);
        }
    }
}

pub(crate) fn wire(
    p: &mut dyn Painter,
    a: Point2D,
    b: Point2D,
    half_width: f32,
    ink: Color,
    dashed: bool,
) {
    if a == b {
        return;
    }
    let delta = b - a;
    let horizontal = delta.x.abs() > half_width * 2. + 8.;
    let side = if horizontal {
        Point2D::new(delta.x.signum(), 0.)
    } else {
        Point2D::new(0., delta.y.signum())
    };
    let gap = if horizontal { half_width + 1. } else { 27. };
    let port = if horizontal && delta.y.abs() > 12. {
        Point2D::new(0., delta.y.signum() * 11.)
    } else {
        Point2D::ZERO
    };
    let start = a + side * gap + port;
    let end = b - side * gap - port;
    let reach = if horizontal {
        (start.x - end.x).abs()
    } else {
        (start.y - end.y).abs()
    };
    let arm = side * reach * 0.48;
    let mut path = [Point2D::ZERO; 25];
    for (i, point) in path.iter_mut().enumerate() {
        let t = i as f32 / 24.;
        let u = 1. - t;
        *point = start * (u * u * u)
            + (start + arm) * (3. * u * u * t)
            + (end - arm) * (3. * u * t * t)
            + end * (t * t * t);
    }
    if dashed {
        for chunk in path.chunks(4) {
            if chunk.len() > 2 {
                p.stroke_polyline(&chunk[..3], ink.with_alpha(0.75), 1.5);
            }
        }
    } else {
        p.stroke_polyline(&path, ink.with_alpha(0.55), 1.6);
    }
    let normal = Point2D::new(-side.y, side.x);
    let tip = end - side * 2.;
    p.stroke_polyline(
        &[
            tip - side * 5. + normal * 3.2,
            tip,
            tip - side * 5. - normal * 3.2,
        ],
        ink,
        1.7,
    );
    p.fill_round_rect(Rect::xywh(start.x - 2.5, start.y - 2.5, 5., 5.), 2.5, ink);
}

#[derive(Clone, Copy)]
pub(crate) enum Glyph {
    Code,
    Note,
    Test,
}
pub(crate) struct Tile<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub ink: Color,
    pub selected: bool,
    pub glyph: Glyph,
}

fn fitted(p: &mut dyn Painter, label: &str, width: f32, size: f32, weight: u16) -> String {
    let mut s = String::new();
    if p.measure_text_family_styled(label, size, "sans-serif", weight, false) <= width {
        return label.to_string();
    }
    for ch in label.chars() {
        s.push(ch);
        if p.measure_text_family_styled(&s, size, "sans-serif", weight, false) > width - size {
            s.pop();
            break;
        }
    }
    s.push('…');
    s
}

pub(crate) fn tile(
    p: &mut dyn Painter,
    t: OpenLarkTheme,
    center: Point2D,
    width: f32,
    style: Tile<'_>,
) {
    let x = center.x - width / 2.;
    let y = center.y - 26.;
    let ink = if style.selected {
        t.kit.accent
    } else {
        style.ink
    };
    let stroke = if style.selected { ink } else { t.kit.border };
    let frame = |inset: f32| Rect::xywh(x + inset, y + inset, width - inset * 2., 52. - inset * 2.);
    if style.selected {
        p.fill_round_rect(frame(-4.), 14., ink.with_alpha(0.11));
    }
    p.fill_round_rect(
        Rect::xywh(x, y + 2., width, 52.),
        10.,
        t.kit.text_primary.with_alpha(0.055),
    );
    p.fill_round_rect(frame(0.), 10., stroke);
    p.fill_round_rect(
        frame(if style.selected { 1.6 } else { 1. }),
        9.,
        t.surface_card,
    );
    let icon = width >= 138.;
    if icon {
        let c = Point2D::new(x + 24., y + 26.);
        p.fill_round_rect(
            Rect::xywh(c.x - 14., c.y - 14., 28., 28.),
            8.,
            ink.with_alpha(0.10),
        );
        let mut path = |points: &[(f32, f32)]| {
            let pts = points
                .iter()
                .map(|&(u, v)| c + Point2D::new(u, v))
                .collect::<Vec<_>>();
            p.stroke_polyline(&pts, ink, 1.55);
        };
        match style.glyph {
            Glyph::Code => {
                path(&[(-4., -4.), (-8., 0.), (-4., 4.)]);
                path(&[(4., -4.), (8., 0.), (4., 4.)]);
                path(&[(-1.5, 6.), (1.5, -6.)]);
            }
            Glyph::Test => {
                path(&[(-5., 0.), (-1., 4.), (6., -4.)]);
            }
            Glyph::Note => {
                path(&[
                    (-5.5, -7.),
                    (2., -7.),
                    (5.5, -3.5),
                    (5.5, 7.),
                    (-5.5, 7.),
                    (-5.5, -7.),
                ]);
                path(&[(-2.5, -1.), (2.5, -1.)]);
                path(&[(-2.5, 2.5), (1., 2.5)]);
            }
        }
    }
    let padding = if icon { 48. } else { 9. };
    for (label, size, weight, dy, color) in [
        (
            style.title,
            13.,
            630,
            -17.,
            if style.selected {
                t.kit.accent
            } else {
                t.kit.text_primary
            },
        ),
        (style.detail, 11.5, 450, 2., t.kit.text_secondary),
    ] {
        let s = fitted(p, label, width - padding - 9., size, weight);
        let line = TextLayout::single_run(&s, "sans-serif", size, color.to_jian(), Point2D::ZERO)
            .with_font_weight(weight);
        p.draw_text(&line, Point2D::new(x + padding, center.y + dy));
    }
}
