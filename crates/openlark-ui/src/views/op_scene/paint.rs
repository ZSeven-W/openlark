//! Paints resolved nodes: fills, effects, text, icons, and controls.

use jian_ui::prelude::*;
use jian_ui::Painter;
use jian_widgets::{ImageAdjustments, ImageDrawMode, TextBaselineRequest, TextLayout};
use openlark_core::openpencil::{
    arc_points, control_parts, op_icon_path, polygon_points, OpColor, OpImageFit, OpNodeKind,
    OpPaint, OpStops, OpStrokeAlign, OpStrokeStyle, OpTextRun, ResolvedOpNode,
};

use super::family::available_family;
use super::image::picture;
use crate::views::op_canvas::OpCanvasTransform;

const DEFAULT_INK: OpColor = OpColor::rgb(0x1F, 0x23, 0x29);
/// Below this many device pixels, letters are drawn as a bar.
const UNREADABLE_TEXT: f32 = 3.0;

/// Work left for when a node's descendants are painted.
enum Pending<'a> {
    /// Undo a clip, transform, or layer.
    Restore,
    /// The border of a container.
    Border(&'a ResolvedOpNode),
}

/// Walks a scene, keeping clips and transforms open around descendants.
pub struct ScenePainter<'a> {
    canvas: Rect,
    transform: OpCanvasTransform,
    /// Each with the depth of the node that opened it.
    open: Vec<(usize, Pending<'a>)>,
}

struct Pen<'a> {
    painter: &'a mut dyn Painter,
    transform: OpCanvasTransform,
    origin: Point2D,
    zoom: f32,
}

impl<'a> ScenePainter<'a> {
    pub fn new(canvas: Rect, transform: OpCanvasTransform) -> Self {
        Self {
            canvas,
            transform,
            open: Vec::new(),
        }
    }

    fn pen<'p>(&self, painter: &'p mut dyn Painter) -> Pen<'p> {
        Pen {
            painter,
            transform: self.transform,
            origin: self.canvas.origin,
            zoom: self.transform.zoom.max(0.001),
        }
    }

    /// Finishes every node that does not contain one at `depth`.
    pub fn leave_to(&mut self, painter: &mut dyn Painter, depth: usize) {
        while let Some((_, pending)) = self.open.pop_if(|(opened, _)| depth <= *opened) {
            match pending {
                Pending::Restore => painter.restore(),
                Pending::Border(node) => {
                    let mut pen = self.pen(painter);
                    if let Some(stroke) = &node.style.stroke {
                        pen.stroke(node, pen.rect(node), stroke);
                    }
                }
            }
        }
    }

    pub fn finish(mut self, painter: &mut dyn Painter) {
        self.leave_to(painter, 0);
    }

    /// Paints one node. Call in scene order, after [`Self::leave_to`].
    pub fn node(&mut self, painter: &mut dyn Painter, node: &'a ResolvedOpNode) {
        let canvas = self.canvas;
        let mut pen = self.pen(painter);
        let rect = pen.rect(node);
        let style = &node.style;
        if style.is_transformed() {
            let center = Point2D::new(
                rect.origin.x + rect.size.x / 2.0,
                rect.origin.y + rect.size.y / 2.0,
            );
            pen.painter.save();
            pen.painter.rotate(style.rotation.to_radians(), center);
            if style.flip_x || style.flip_y {
                let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
                pen.painter
                    .scale(Point2D::new(sign(style.flip_x), sign(style.flip_y)), center);
            }
            self.open.push((node.depth, Pending::Restore));
        }
        let sigma = style.blur * 0.5 * pen.zoom;
        if sigma * pen.painter.dpi_scale() >= 0.5 {
            pen.painter.push_blur_layer(sigma);
            self.open.push((node.depth, Pending::Restore));
        }
        // Effects reach outside the box; rotated boxes cover more than their own.
        let reach = style
            .shadows
            .iter()
            .map(|s| s.blur + s.spread.max(0.0) + s.dx.abs().max(s.dy.abs()))
            .fold(style.blur, f32::max)
            * pen.zoom;
        if on_screen(rect, canvas, reach + 24.0) || style.is_transformed() {
            pen.shadows(node, rect);
            if style.control.is_some() {
                for part in control_parts(node) {
                    pen.shape(&part);
                }
            } else {
                pen.shape(node);
            }
        }
        if style.stroke_on_top && style.stroke.is_some() {
            self.open.push((node.depth, Pending::Border(node)));
        }
        if style.clip {
            pen.painter.save();
            let radii = pen.radii(node, rect);
            if radii.iter().all(|radius| *radius < 0.25) {
                pen.painter.clip_rect(rect);
            } else {
                pen.painter.clip_round_rect_per_corner(rect, radii);
            }
            self.open.push((node.depth, Pending::Restore));
        }
    }
}

fn on_screen(rect: Rect, canvas: Rect, margin: f32) -> bool {
    rect.origin.x <= canvas.origin.x + canvas.size.x + margin
        && rect.origin.y <= canvas.origin.y + canvas.size.y + margin
        && rect.origin.x + rect.size.x >= canvas.origin.x - margin
        && rect.origin.y + rect.size.y >= canvas.origin.y - margin
}

fn ink(color: OpColor, alpha: f32) -> Color {
    Color::rgba_u8(color.r, color.g, color.b, (color.a * alpha).clamp(0.0, 1.0))
}

fn stops(stops: &OpStops) -> Vec<(f32, Color)> {
    stops
        .iter()
        .map(|(at, color)| (*at, ink(*color, 1.0)))
        .collect()
}

fn grown(rect: Rect, by: f32) -> Rect {
    Rect::xywh(
        rect.origin.x - by,
        rect.origin.y - by,
        (rect.size.x + by * 2.0).max(0.0),
        (rect.size.y + by * 2.0).max(0.0),
    )
}

impl Pen<'_> {
    fn point(&self, x: f32, y: f32) -> Point2D {
        self.transform
            .doc_to_screen(self.origin, Point2D::new(x, y))
    }

    fn rect(&self, node: &ResolvedOpNode) -> Rect {
        let at = self.point(node.x, node.y);
        Rect::xywh(at.x, at.y, node.width * self.zoom, node.height * self.zoom)
    }

    fn radii(&self, node: &ResolvedOpNode, rect: Rect) -> [f32; 4] {
        let limit = rect.size.x.min(rect.size.y) * 0.5;
        node.style
            .radii
            .map(|radius| (radius * self.zoom).clamp(0.0, limit.max(0.0)))
    }

    fn outline(&self, node: &ResolvedOpNode) -> Option<Vec<Point2D>> {
        let points = match node.kind {
            OpNodeKind::Polygon => polygon_points(node),
            OpNodeKind::Ellipse if node.style.arc.is_some() => arc_points(node),
            _ => return None,
        };
        Some(points.into_iter().map(|(x, y)| self.point(x, y)).collect())
    }

    fn shadows(&mut self, node: &ResolvedOpNode, rect: Rect) {
        // Letters and outlines have no box to cast a shadow from.
        if matches!(
            node.kind,
            OpNodeKind::Text | OpNodeKind::IconFont | OpNodeKind::Path
        ) {
            return;
        }
        for shadow in node.style.shadows.iter().filter(|shadow| !shadow.inner) {
            let mut cast = grown(rect, shadow.spread * self.zoom);
            cast.origin.x += shadow.dx * self.zoom;
            cast.origin.y += shadow.dy * self.zoom;
            let radius = if node.kind == OpNodeKind::Ellipse {
                cast.size.x.min(cast.size.y) * 0.5
            } else {
                let widest = self.radii(node, rect).into_iter().fold(0.0, f32::max);
                if widest > 0.0 {
                    (widest + shadow.spread * self.zoom).max(0.0)
                } else {
                    0.0
                }
            };
            let color = ink(shadow.color, node.opacity);
            self.painter
                .fill_drop_shadow(cast, radius, shadow.blur * self.zoom, color);
        }
    }

    fn shape(&mut self, node: &ResolvedOpNode) {
        let rect = self.rect(node);
        match node.kind {
            OpNodeKind::Text => return self.text(node, rect),
            OpNodeKind::IconFont => return self.icon(node, rect),
            OpNodeKind::Line => return self.line(node, rect),
            _ => {}
        }
        for paint in &node.style.fills {
            self.fill(node, rect, paint);
        }
        if let Some(stroke) = node
            .style
            .stroke
            .as_ref()
            .filter(|_| !node.style.stroke_on_top)
        {
            self.stroke(node, rect, stroke);
        }
    }

    fn fill(&mut self, node: &ResolvedOpNode, rect: Rect, paint: &OpPaint) {
        if let (OpNodeKind::Path, Some(d)) = (&node.kind, &node.path_d) {
            return self.fill_path(node, rect, d, paint);
        }
        let radii = self.radii(node, rect);
        if let OpPaint::Solid(color) = paint {
            let color = ink(*color, node.opacity);
            if let Some(points) = self.outline(node) {
                self.painter.fill_polygon(&points, color);
            } else if node.kind == OpNodeKind::Ellipse {
                self.painter.fill_oval(rect, color);
            } else {
                self.painter.fill_round_rect_per_corner(rect, radii, color);
            }
            return;
        }
        // Gradients and pictures fill a box, so other shapes clip that box.
        let points = self.outline(node);
        let clipped = points.is_some() || node.kind == OpNodeKind::Ellipse;
        if clipped {
            self.painter.save();
            match points {
                Some(points) => self.painter.clip_polygon(&points),
                None => self.painter.clip_oval(rect),
            }
        }
        self.fill_box(node, rect, if clipped { [0.0; 4] } else { radii }, paint);
        if clipped {
            self.painter.restore();
        }
    }

    fn fill_box(&mut self, node: &ResolvedOpNode, rect: Rect, radii: [f32; 4], paint: &OpPaint) {
        match paint {
            OpPaint::Solid(_) => {}
            OpPaint::Linear { angle, stops: list } => {
                self.painter.fill_round_rect_linear_gradient_per_corner(
                    rect,
                    radii,
                    &stops(list),
                    screen_angle(*angle),
                    node.opacity,
                );
            }
            OpPaint::Radial {
                cx,
                cy,
                radius,
                stops: list,
            } => {
                self.painter.fill_round_rect_radial_gradient_per_corner(
                    rect,
                    radii,
                    &stops(list),
                    *cx,
                    *cy,
                    *radius,
                    node.opacity,
                );
            }
            OpPaint::Mesh { rows, cols, colors } => {
                let colors: Vec<Color> = colors.iter().map(|color| ink(*color, 1.0)).collect();
                self.painter.fill_round_rect_mesh_gradient_per_corner(
                    rect,
                    radii,
                    *rows,
                    *cols,
                    &colors,
                    node.opacity,
                );
            }
            OpPaint::Image { src, fit, opacity } => {
                self.image(rect, radii, src, *fit, opacity * node.opacity);
            }
        }
    }

    fn fill_path(&mut self, node: &ResolvedOpNode, rect: Rect, d: &str, paint: &OpPaint) {
        let even_odd = node.style.even_odd;
        match paint {
            OpPaint::Solid(color) => self.painter.fill_svg_path_in_rect_with_fill_rule(
                d,
                rect,
                ink(*color, node.opacity),
                even_odd,
            ),
            OpPaint::Linear { angle, stops: list } => {
                self.painter
                    .fill_svg_path_in_rect_linear_gradient_with_fill_rule(
                        d,
                        rect,
                        &stops(list),
                        screen_angle(*angle),
                        node.opacity,
                        even_odd,
                    );
            }
            OpPaint::Radial {
                cx,
                cy,
                radius,
                stops: list,
            } => {
                self.painter
                    .fill_svg_path_in_rect_radial_gradient_with_fill_rule(
                        d,
                        rect,
                        &stops(list),
                        *cx,
                        *cy,
                        *radius,
                        node.opacity,
                        even_odd,
                    );
            }
            OpPaint::Mesh { .. } | OpPaint::Image { .. } => {
                self.painter.save();
                self.painter.clip_svg_path_in_rect(d, rect, even_odd);
                self.fill_box(node, rect, [0.0; 4], paint);
                self.painter.restore();
            }
        }
    }

    fn image(&mut self, rect: Rect, radii: [f32; 4], src: &str, fit: OpImageFit, alpha: f32) {
        let Some(picture) = picture(src) else {
            // Linked or missing: hold the space instead of leaving a hole.
            let fill = Color::rgba_u8(0x8F, 0x95, 0x9E, 0.16 * alpha);
            self.painter.fill_round_rect_per_corner(rect, radii, fill);
            let side = (rect.size.x.min(rect.size.y) * 0.4).min(48.0 * self.zoom);
            if let (true, Some(icon)) = (side >= 6.0, op_icon_path("lucide", "image")) {
                let at = Point2D::new(
                    rect.origin.x + (rect.size.x - side) / 2.0,
                    rect.origin.y + (rect.size.y - side) / 2.0,
                );
                let color = Color::rgba_u8(0x8F, 0x95, 0x9E, 0.7 * alpha);
                let width = (side / 24.0 * 1.5).max(1.0);
                self.painter.stroke_svg_path(icon.d, at, side, color, width);
            }
            return;
        };
        let mode = match fit {
            OpImageFit::Cover => ImageDrawMode::Fill,
            OpImageFit::Contain => ImageDrawMode::Fit,
            OpImageFit::Stretch => ImageDrawMode::Stretch,
            OpImageFit::Tile => ImageDrawMode::Tile,
        };
        let uniform = radii.iter().all(|radius| (radius - radii[0]).abs() < 0.01);
        if !uniform {
            self.painter.save();
            self.painter.clip_round_rect_per_corner(rect, radii);
        }
        self.painter.draw_image_with_options(
            rect,
            picture.id,
            &picture.bytes,
            mode,
            ImageAdjustments::default(),
            alpha,
            if uniform { radii[0] } else { 0.0 },
        );
        if !uniform {
            self.painter.restore();
        }
    }

    fn stroke(&mut self, node: &ResolvedOpNode, rect: Rect, stroke: &OpStrokeStyle) {
        let color = ink(stroke.color, node.opacity);
        // Hairlines stay visible when zoomed out.
        let scaled = |width: f32| (width * self.zoom).max(0.5);
        if !stroke.is_uniform() || !stroke.dash.is_empty() {
            let sides = stroke
                .sides
                .map(|side| if side > 0.0 { scaled(side) } else { 0.0 });
            return self.edges(rect, sides, &stroke.dash, color);
        }
        let width = scaled(stroke.width());
        if let (OpNodeKind::Path, Some(d)) = (&node.kind, &node.path_d) {
            self.painter.stroke_svg_path_in_rect(d, rect, color, width);
            return;
        }
        if let Some(points) = self.outline(node) {
            self.painter.stroke_polygon(&points, color, width);
            return;
        }
        let shift = match stroke.align {
            OpStrokeAlign::Inside => -width / 2.0,
            OpStrokeAlign::Outside => width / 2.0,
            OpStrokeAlign::Center => 0.0,
        };
        let band = grown(rect, shift);
        if node.kind == OpNodeKind::Ellipse {
            self.painter.stroke_oval(band, color, width);
            return;
        }
        let radii = self.radii(node, rect).map(|radius| {
            if radius > 0.0 {
                (radius + shift).max(0.0)
            } else {
                0.0
            }
        });
        if radii.iter().all(|radius| *radius < 0.25) {
            self.painter.stroke_rect(band, color, width);
        } else {
            self.painter
                .stroke_round_rect_per_corner(band, radii, color, width);
        }
    }

    /// Straight edges just inside the box, each with its own width.
    fn edges(&mut self, rect: Rect, sides: [f32; 4], dash: &[f32], color: Color) {
        let (x0, y0) = (rect.origin.x, rect.origin.y);
        let (x1, y1) = (x0 + rect.size.x, y0 + rect.size.y);
        let [top, right, bottom, left] = sides;
        let lines = [
            (top, x0, y0 + top / 2.0, x1, y0 + top / 2.0),
            (right, x1 - right / 2.0, y0, x1 - right / 2.0, y1),
            (bottom, x0, y1 - bottom / 2.0, x1, y1 - bottom / 2.0),
            (left, x0 + left / 2.0, y0, x0 + left / 2.0, y1),
        ];
        for (width, ax, ay, bx, by) in lines {
            if width > 0.0 {
                self.segment(
                    Point2D::new(ax, ay),
                    Point2D::new(bx, by),
                    dash,
                    color,
                    width,
                );
            }
        }
    }

    fn segment(&mut self, from: Point2D, to: Point2D, dash: &[f32], color: Color, width: f32) {
        let length = (to.x - from.x).hypot(to.y - from.y);
        let period: f32 = dash.iter().sum::<f32>() * self.zoom;
        // Too fine to see, or so long it would mean thousands of pieces.
        if period < 1.0 || length / period > 2000.0 {
            self.painter.stroke_line(from, to, color, width);
            return;
        }
        let at = |distance: f32| {
            let t = (distance / length).min(1.0);
            Point2D::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
        };
        let mut distance = 0.0;
        let mut index = 0;
        while distance < length {
            let step = (dash[index % dash.len()] * self.zoom).max(0.1);
            if index % 2 == 0 {
                self.painter
                    .stroke_line(at(distance), at(distance + step), color, width);
            }
            distance += step;
            index += 1;
        }
    }

    fn line(&mut self, node: &ResolvedOpNode, rect: Rect) {
        let stroke = node.style.stroke.as_ref();
        let color = stroke
            .map(|s| s.color)
            .or_else(|| node.style.ink())
            .unwrap_or(DEFAULT_INK);
        let width = stroke.map_or(1.5, OpStrokeStyle::width) * self.zoom;
        let to = Point2D::new(rect.origin.x + rect.size.x, rect.origin.y + rect.size.y);
        let dash = stroke.map_or(&[][..], |stroke| &stroke.dash);
        self.segment(
            rect.origin,
            to,
            dash,
            ink(color, node.opacity),
            width.max(0.75),
        );
    }

    fn icon(&mut self, node: &ResolvedOpNode, rect: Rect) {
        let Some((family, name)) = &node.style.icon else {
            return;
        };
        let (x, y, side) =
            jian_text::icon_square(rect.origin.x, rect.origin.y, rect.size.x, rect.size.y);
        if side < 0.5 {
            return;
        }
        let at = Point2D::new(x, y);
        let color = ink(node.style.ink().unwrap_or(DEFAULT_INK), node.opacity);
        if let Some(icon) = op_icon_path(family, name) {
            if icon.filled {
                self.painter
                    .fill_svg_path(icon.d, at, side, icon.viewbox, color);
            } else {
                let width = (side / 24.0 * 2.0).max(0.75);
                self.painter.stroke_svg_path(icon.d, at, side, color, width);
            }
        } else if !jian_ops_schema::node::icon_font::is_svg_catalog_icon_family(Some(family)) {
            let glyph = jian_text::resolve_icon_glyph(family, name);
            let (d, viewbox, alpha) = glyph.paint_path();
            let color = color.with_alpha(color.a * alpha);
            self.painter.fill_svg_path(d, at, side, viewbox, color);
        }
    }

    fn text(&mut self, node: &ResolvedOpNode, rect: Rect) {
        let Some(text) = node
            .style
            .text
            .as_ref()
            .filter(|text| !text.text.is_empty())
        else {
            return;
        };
        let base = ink(node.style.ink().unwrap_or(DEFAULT_INK), node.opacity);
        let family = available_family(&text.family);
        let advance = text.line_advance() * self.zoom;
        if text.size * self.zoom * self.painter.dpi_scale() < UNREADABLE_TEXT {
            for (index, line) in text.lines.iter().enumerate() {
                let bar = Rect::xywh(
                    rect.origin.x + line.x * self.zoom,
                    rect.origin.y + advance * (index as f32 + 0.25),
                    line.width * self.zoom,
                    advance * 0.5,
                );
                self.painter.fill_rect(bar, base.with_alpha(base.a * 0.3));
            }
            return;
        }
        let weight = text.runs.first().map_or(400, |run| run.weight);
        let first = self.painter.text_first_baseline(&TextBaselineRequest {
            text: text
                .lines
                .first()
                .map_or("", |line| &text.text[line.start..line.end]),
            font_family: &family,
            font_size: text.size * self.zoom,
            font_weight: weight,
            italic: false,
            line_height: text.line_height,
        });
        for (index, line) in text.lines.iter().enumerate() {
            let baseline = rect.origin.y + first + advance * index as f32;
            // Lines above or below the canvas cost shaping time for nothing.
            let mut x = rect.origin.x + line.x * self.zoom;
            for run in text.runs_in(line.start, line.end) {
                let color = run.color.map_or(base, |color| ink(color, node.opacity));
                let slice = &text.text[run.start..run.end];
                let start = x;
                x = self.glyphs(
                    slice,
                    &family,
                    &run,
                    color,
                    x,
                    baseline,
                    text.letter_spacing,
                    line.space_extra,
                );
                self.decorate(&run, color, start, x, baseline);
            }
        }
    }

    /// Draws one styled stretch and returns where the next one starts.
    #[allow(clippy::too_many_arguments)]
    fn glyphs(
        &mut self,
        text: &str,
        family: &str,
        run: &OpTextRun,
        color: Color,
        mut x: f32,
        baseline: f32,
        spacing: f32,
        space_extra: f32,
    ) -> f32 {
        let size = run.size * self.zoom;
        let draw = |pen: &mut Self, piece: &str, x: f32| {
            let mut y = baseline;
            if !pen.painter.text_origin_is_baseline() {
                y -= pen.painter.text_first_baseline(&TextBaselineRequest {
                    text: piece,
                    font_family: family,
                    font_size: size,
                    font_weight: run.weight,
                    italic: run.italic,
                    line_height: 0.0,
                });
            }
            let layout =
                TextLayout::single_run(piece, family, size, color.to_jian(), Point2D::ZERO)
                    .with_font_weight(run.weight)
                    .with_italic(run.italic);
            pen.painter.draw_text(&layout, Point2D::new(x, y));
            pen.painter
                .measure_text_family_styled(piece, size, family, run.weight, run.italic)
        };
        if spacing.abs() < 0.001 && space_extra <= 0.0 {
            return x + draw(self, text, x);
        }
        let mut buffer = [0u8; 4];
        for ch in text.chars() {
            x += draw(self, ch.encode_utf8(&mut buffer), x) + spacing * self.zoom;
            if ch == ' ' {
                x += space_extra * self.zoom;
            }
        }
        x
    }

    fn decorate(&mut self, run: &OpTextRun, color: Color, from: f32, to: f32, baseline: f32) {
        let size = run.size * self.zoom;
        let width = (size * 0.07).max(1.0);
        let offsets = [(run.underline, 0.12), (run.strikethrough, -0.3)];
        for (_, offset) in offsets.into_iter().filter(|(on, _)| *on) {
            let y = baseline + size * offset;
            self.painter
                .stroke_line(Point2D::new(from, y), Point2D::new(to, y), color, width);
        }
    }
}

/// `.op` angles start at the top; the painter's start at the right.
fn screen_angle(op_angle: f32) -> f32 {
    op_angle - 90.0
}
