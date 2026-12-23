//! SVG export of a resolved page.

use std::fmt::Write as _;

use super::controls::control_parts;
use super::icons::op_icon_path;
use super::style::{OpColor, OpImageFit, OpPaint, OpStops, OpStrokeAlign, OpStrokeStyle};
use super::{fmt_f32 as f, xml_escape, OpNodeKind, ResolvedOpNode};

const DEFAULT_INK: OpColor = OpColor::rgb(0x1F, 0x23, 0x29);

/// Work left for when a node's descendants are written.
enum Pending<'a> {
    CloseGroup,
    Border(&'a ResolvedOpNode),
}

/// Pending work, each with the depth of the node that opened it.
type Open<'a> = Vec<(usize, Pending<'a>)>;

#[derive(Default)]
struct Writer {
    defs: String,
    body: String,
    next_id: usize,
}

/// Renders `nodes`, which must be in paint order with parents before children.
pub fn render(nodes: &[ResolvedOpNode]) -> String {
    let visible: Vec<&ResolvedOpNode> = nodes.iter().filter(|node| node.visible).collect();
    let bounds = page_bounds(&visible);
    let mut writer = Writer::default();
    let mut open = Vec::new();
    for &node in &visible {
        writer.leave_to(&mut open, node.depth);
        writer.node(node, &mut open);
    }
    writer.leave_to(&mut open, 0);

    let [x, y, w, h] = bounds.map(f);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x} {y} {w} {h}\" width=\"{w}\" height=\"{h}\">\n"
    );
    if !writer.defs.is_empty() {
        let _ = writeln!(svg, "<defs>\n{}</defs>", writer.defs);
    }
    svg.push_str(&writer.body);
    svg.push_str("</svg>\n");
    svg
}

/// The artboards' extent, always including the page origin.
fn page_bounds(visible: &[&ResolvedOpNode]) -> [f32; 4] {
    if visible.is_empty() {
        return [0.0, 0.0, 800.0, 600.0];
    }
    let (mut x0, mut y0, mut x1, mut y1) = (0.0_f32, 0.0_f32, 1.0_f32, 1.0_f32);
    let mut clip_depth: Option<usize> = None;
    for node in visible {
        if clip_depth.is_some_and(|depth| node.depth > depth) {
            continue;
        }
        clip_depth = node.style.clip.then_some(node.depth);
        x0 = x0.min(node.x);
        y0 = y0.min(node.y);
        x1 = x1.max(node.x + node.width);
        y1 = y1.max(node.y + node.height);
    }
    [x0, y0, x1 - x0, y1 - y0]
}

fn stop_list(stops: &OpStops) -> String {
    stops
        .iter()
        .fold(String::new(), |mut out, (offset, color)| {
            let _ = write!(
                out,
                "<stop offset=\"{}\" stop-color=\"{}\" stop-opacity=\"{}\"/>",
                f(*offset),
                color.hex(),
                f(color.a)
            );
            out
        })
}

fn alpha_attr(name: &str, alpha: f32) -> String {
    if alpha < 0.999 {
        format!(" {name}=\"{}\"", f(alpha))
    } else {
        String::new()
    }
}

/// Rounded-rectangle outline with its own radius per corner.
fn round_rect_path([x, y, w, h]: [f32; 4], radii: [f32; 4]) -> String {
    let limit = w.min(h) / 2.0;
    let [tl, tr, br, bl] = radii.map(|radius| radius.clamp(0.0, limit.max(0.0)));
    format!(
        "M{} {}H{}A{tr} {tr} 0 0 1 {} {}V{}A{br} {br} 0 0 1 {} {}H{}A{bl} {bl} 0 0 1 {} {}V{}A{tl} {tl} 0 0 1 {} {}Z",
        f(x + tl), f(y),
        f(x + w - tr), f(x + w), f(y + tr),
        f(y + h - br), f(x + w - br), f(y + h),
        f(x + bl), f(x), f(y + h - bl),
        f(y + tl), f(x + tl), f(y),
        tl = f(tl), tr = f(tr), br = f(br), bl = f(bl),
    )
}

impl Writer {
    fn id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}{}", self.next_id)
    }

    /// Finishes every node that does not contain one at `depth`.
    fn leave_to(&mut self, open: &mut Open<'_>, depth: usize) {
        while let Some((_, pending)) = open.pop_if(|(opened, _)| depth <= *opened) {
            match pending {
                Pending::CloseGroup => self.body.push_str("</g>\n"),
                Pending::Border(node) => {
                    if let Some(stroke) = &node.style.stroke {
                        let geometry = self.geometry(node);
                        self.stroke(node, stroke, &geometry, "");
                    }
                }
            }
        }
    }

    fn node<'a>(&mut self, node: &'a ResolvedOpNode, open: &mut Open<'a>) {
        let style = &node.style;
        let (cx, cy) = (node.x + node.width / 2.0, node.y + node.height / 2.0);
        if style.is_transformed() || style.blur > 0.0 {
            let mut attrs = String::new();
            if style.is_transformed() {
                let _ = write!(
                    attrs,
                    " transform=\"rotate({} {} {})",
                    f(style.rotation),
                    f(cx),
                    f(cy)
                );
                if style.flip_x || style.flip_y {
                    let (sx, sy) = (
                        if style.flip_x { -1 } else { 1 },
                        if style.flip_y { -1 } else { 1 },
                    );
                    let _ = write!(
                        attrs,
                        " translate({} {}) scale({sx} {sy}) translate({} {})",
                        f(cx),
                        f(cy),
                        f(-cx),
                        f(-cy)
                    );
                }
                attrs.push('"');
            }
            if style.blur > 0.0 {
                let id = self.id("blur");
                let _ = writeln!(
                    self.defs,
                    "<filter id=\"{id}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\"><feGaussianBlur stdDeviation=\"{}\"/></filter>",
                    f(style.blur / 2.0)
                );
                let _ = write!(attrs, " filter=\"url(#{id})\"");
            }
            let _ = writeln!(self.body, "<g{attrs}>");
            open.push((node.depth, Pending::CloseGroup));
        }
        self.shadows(node);
        if style.control.is_some() {
            for part in control_parts(node) {
                self.shape(&part);
            }
        } else {
            self.shape(node);
        }
        if style.stroke_on_top && style.stroke.is_some() {
            open.push((node.depth, Pending::Border(node)));
        }
        if style.clip {
            let id = self.id("clip");
            let d = round_rect_path([node.x, node.y, node.width, node.height], style.radii);
            let _ = writeln!(
                self.defs,
                "<clipPath id=\"{id}\"><path d=\"{d}\"/></clipPath>"
            );
            let _ = writeln!(self.body, "<g clip-path=\"url(#{id})\">");
            open.push((node.depth, Pending::CloseGroup));
        }
    }

    fn shadows(&mut self, node: &ResolvedOpNode) {
        for shadow in node.style.shadows.iter().filter(|shadow| !shadow.inner) {
            if matches!(
                node.kind,
                OpNodeKind::Text | OpNodeKind::IconFont | OpNodeKind::Path
            ) {
                continue;
            }
            let id = self.id("shadow");
            let _ = writeln!(
                self.defs,
                "<filter id=\"{id}\" x=\"-100%\" y=\"-100%\" width=\"300%\" height=\"300%\"><feGaussianBlur stdDeviation=\"{}\"/></filter>",
                f(shadow.blur / 2.0)
            );
            let grow = shadow.spread;
            let bounds = [
                node.x + shadow.dx - grow,
                node.y + shadow.dy - grow,
                (node.width + grow * 2.0).max(0.0),
                (node.height + grow * 2.0).max(0.0),
            ];
            let radii = if node.kind == OpNodeKind::Ellipse {
                [bounds[2].min(bounds[3]) / 2.0; 4]
            } else {
                node.style.radii.map(|radius| {
                    if radius > 0.0 {
                        (radius + grow).max(0.0)
                    } else {
                        0.0
                    }
                })
            };
            let _ = writeln!(
                self.body,
                "<path d=\"{}\" fill=\"{}\" fill-opacity=\"{}\" filter=\"url(#{id})\"/>",
                round_rect_path(bounds, radii),
                shadow.color.hex(),
                f(shadow.color.a * node.opacity)
            );
        }
    }

    /// The node's outline as an element without its closing `/>`.
    fn geometry(&self, node: &ResolvedOpNode) -> String {
        let (x, y, w, h) = (node.x, node.y, node.width, node.height);
        let style = &node.style;
        match (&node.kind, &node.path_d) {
            (OpNodeKind::Ellipse, _) if style.arc.is_none() => format!(
                "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                f(x + w / 2.0),
                f(y + h / 2.0),
                f(w / 2.0),
                f(h / 2.0)
            ),
            (OpNodeKind::Ellipse, _) => format!("<path d=\"{}\"", points_path(&arc_points(node))),
            (OpNodeKind::Polygon, _) => {
                let points: Vec<String> = polygon_points(node)
                    .iter()
                    .map(|(x, y)| format!("{},{}", f(*x), f(*y)))
                    .collect();
                format!("<polygon points=\"{}\"", points.join(" "))
            }
            (OpNodeKind::Path, Some(d)) => {
                let rule = if style.even_odd {
                    " fill-rule=\"evenodd\""
                } else {
                    ""
                };
                let transform = match path_bounds(d) {
                    // Drawn to fill the box, whatever units the outline uses.
                    Some([px, py, pw, ph]) => {
                        let sx = if pw > 0.01 { w / pw } else { 1.0 };
                        let sy = if ph > 0.01 { h / ph } else { 1.0 };
                        format!(
                            "translate({} {}) scale({} {}) translate({} {})",
                            f(x),
                            f(y),
                            f4(sx),
                            f4(sy),
                            f(-px),
                            f(-py)
                        )
                    }
                    None => format!("translate({} {})", f(x), f(y)),
                };
                format!(
                    "<path d=\"{}\" transform=\"{transform}\" vector-effect=\"non-scaling-stroke\"{rule}",
                    xml_escape(d)
                )
            }
            _ if style.radii.iter().any(|radius| *radius != style.radii[0]) => {
                format!("<path d=\"{}\"", round_rect_path([x, y, w, h], style.radii))
            }
            _ => {
                let mut out = format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                    f(x),
                    f(y),
                    f(w),
                    f(h)
                );
                let radius = style.radii[0].min(w.min(h) / 2.0);
                if radius > 0.0 {
                    let _ = write!(out, " rx=\"{}\"", f(radius));
                }
                out
            }
        }
    }

    fn shape(&mut self, node: &ResolvedOpNode) {
        let id_attr = format!(" id=\"{}\"", xml_escape(&node.id));
        match &node.kind {
            OpNodeKind::Text => return self.text(node, &id_attr),
            OpNodeKind::IconFont => return self.icon(node, &id_attr),
            OpNodeKind::Line => return self.line(node, &id_attr),
            _ => {}
        }
        let geometry = self.geometry(node);
        let mut id_attr = Some(id_attr);
        for paint in &node.style.fills {
            let id = id_attr.take().unwrap_or_default();
            match paint {
                OpPaint::Image { src, fit, opacity } => {
                    self.image(node, &geometry, src, *fit, opacity * node.opacity, &id);
                }
                OpPaint::Mesh { rows, cols, colors } => {
                    self.mesh(node, &geometry, *rows, *cols, colors, &id)
                }
                paint => {
                    let fill = self.paint_attr(node, paint);
                    let _ = writeln!(self.body, "{geometry}{id}{fill}/>");
                }
            }
        }
        if let Some(stroke) = node
            .style
            .stroke
            .as_ref()
            .filter(|_| !node.style.stroke_on_top)
        {
            self.stroke(node, stroke, &geometry, &id_attr.take().unwrap_or_default());
        }
    }

    fn paint_attr(&mut self, node: &ResolvedOpNode, paint: &OpPaint) -> String {
        let (gradient, id) = match paint {
            OpPaint::Solid(color) => {
                let alpha = alpha_attr("fill-opacity", color.a * node.opacity);
                return format!(" fill=\"{}\"{alpha}", color.hex());
            }
            OpPaint::Linear { angle, stops } => {
                // 0° points up; the line spans the box along that direction.
                let (sin, cos) = angle.to_radians().sin_cos();
                let (dx, dy) = (sin, -cos);
                let half = (node.width * dx.abs() + node.height * dy.abs()) / 2.0;
                let (cx, cy) = (node.x + node.width / 2.0, node.y + node.height / 2.0);
                let id = self.id("paint");
                let element = format!(
                    "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}</linearGradient>",
                    f(cx - dx * half), f(cy - dy * half), f(cx + dx * half), f(cy + dy * half),
                    stop_list(stops)
                );
                (element, id)
            }
            OpPaint::Radial {
                cx,
                cy,
                radius,
                stops,
            } => {
                let id = self.id("paint");
                let element = format!(
                    "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">{}</radialGradient>",
                    f(node.x + node.width * cx),
                    f(node.y + node.height * cy),
                    f((node.width.max(node.height) * radius).max(0.01)),
                    stop_list(stops)
                );
                (element, id)
            }
            OpPaint::Mesh { .. } | OpPaint::Image { .. } => return " fill=\"none\"".to_string(),
        };
        let _ = writeln!(self.defs, "{gradient}");
        format!(
            " fill=\"url(#{id})\"{}",
            alpha_attr("fill-opacity", node.opacity)
        )
    }

    /// A clip path following the node's outline.
    fn outline_clip(&mut self, geometry: &str) -> String {
        let id = self.id("clip");
        let _ = writeln!(self.defs, "<clipPath id=\"{id}\">{geometry}/></clipPath>");
        id
    }

    fn image(
        &mut self,
        node: &ResolvedOpNode,
        geometry: &str,
        src: &str,
        fit: OpImageFit,
        alpha: f32,
        id: &str,
    ) {
        // Only self-contained pictures: a saved file must not call out to a
        // server, and a local path would not resolve for whoever opens it.
        if !src.starts_with("data:image/") {
            let _ = writeln!(self.body, "{geometry}{id} fill=\"#E5E7EB\"/>");
            return;
        }
        let clip = self.outline_clip(geometry);
        let aspect = match fit {
            OpImageFit::Contain => "xMidYMid meet",
            OpImageFit::Stretch => "none",
            OpImageFit::Cover | OpImageFit::Tile => "xMidYMid slice",
        };
        let _ = writeln!(
            self.body,
            "<image{id} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"{aspect}\" clip-path=\"url(#{clip})\"{} href=\"{}\"/>",
            f(node.x), f(node.y), f(node.width), f(node.height),
            alpha_attr("opacity", alpha),
            xml_escape(src)
        );
    }

    /// SVG has no mesh fill; blurred cells of the same colours stand in.
    fn mesh(
        &mut self,
        node: &ResolvedOpNode,
        geometry: &str,
        rows: u32,
        cols: u32,
        colors: &[OpColor],
        id: &str,
    ) {
        let clip = self.outline_clip(geometry);
        let blur = self.id("blur");
        let (w, h) = (node.width / cols as f32, node.height / rows as f32);
        let _ = writeln!(
            self.defs,
            "<filter id=\"{blur}\" x=\"-20%\" y=\"-20%\" width=\"140%\" height=\"140%\"><feGaussianBlur stdDeviation=\"{} {}\"/></filter>",
            f(w / 3.0), f(h / 3.0)
        );
        let _ = write!(
            self.body,
            "<g{id} clip-path=\"url(#{clip})\"><g filter=\"url(#{blur})\">"
        );
        for (index, color) in colors.iter().enumerate() {
            let (row, col) = (index as u32 / cols, index as u32 % cols);
            // Edge cells overhang so the blur does not fade the border.
            let left = if col == 0 { w } else { 0.0 };
            let right = if col + 1 == cols { w } else { 0.0 };
            let top = if row == 0 { h } else { 0.0 };
            let bottom = if row + 1 == rows { h } else { 0.0 };
            let _ = write!(
                self.body,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"{}/>",
                f(node.x + w * col as f32 - left),
                f(node.y + h * row as f32 - top),
                f(w + left + right),
                f(h + top + bottom),
                color.hex(),
                alpha_attr("fill-opacity", color.a * node.opacity)
            );
        }
        self.body.push_str("</g></g>\n");
    }

    fn stroke(&mut self, node: &ResolvedOpNode, stroke: &OpStrokeStyle, geometry: &str, id: &str) {
        let paint = |width: f32| {
            let mut out = format!(
                " stroke=\"{}\" stroke-width=\"{}\"{}",
                stroke.color.hex(),
                f(width),
                alpha_attr("stroke-opacity", stroke.color.a * node.opacity)
            );
            if !stroke.dash.is_empty() {
                let dash: Vec<String> = stroke.dash.iter().map(|part| f(*part)).collect();
                let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
            }
            out
        };
        let (x0, y0) = (node.x, node.y);
        let (x1, y1) = (x0 + node.width, y0 + node.height);
        if !stroke.is_uniform() {
            let [top, right, bottom, left] = stroke.sides;
            let edges = [
                (top, x0, y0 + top / 2.0, x1, y0 + top / 2.0),
                (right, x1 - right / 2.0, y0, x1 - right / 2.0, y1),
                (bottom, x0, y1 - bottom / 2.0, x1, y1 - bottom / 2.0),
                (left, x0 + left / 2.0, y0, x0 + left / 2.0, y1),
            ];
            for (width, ax, ay, bx, by) in edges.into_iter().filter(|edge| edge.0 > 0.0) {
                let _ = writeln!(
                    self.body,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{}/>",
                    f(ax),
                    f(ay),
                    f(bx),
                    f(by),
                    paint(width)
                );
            }
            return;
        }
        let width = stroke.width();
        let shift = match stroke.align {
            OpStrokeAlign::Inside => -width / 2.0,
            OpStrokeAlign::Outside => width / 2.0,
            OpStrokeAlign::Center => 0.0,
        };
        let boxed = !matches!(node.kind, OpNodeKind::Path | OpNodeKind::Polygon)
            && node.style.arc.is_none();
        let shifted = (shift != 0.0 && boxed).then(|| {
            let mut moved = node.clone();
            moved.x -= shift;
            moved.y -= shift;
            moved.width = (moved.width + shift * 2.0).max(0.0);
            moved.height = (moved.height + shift * 2.0).max(0.0);
            moved.style.radii = moved.style.radii.map(|radius| {
                if radius > 0.0 {
                    (radius + shift).max(0.0)
                } else {
                    0.0
                }
            });
            self.geometry(&moved)
        });
        let outline = shifted.as_deref().unwrap_or(geometry);
        let _ = writeln!(self.body, "{outline}{id} fill=\"none\"{}/>", paint(width));
    }

    fn line(&mut self, node: &ResolvedOpNode, id: &str) {
        let stroke = node.style.stroke.as_ref();
        let color = stroke
            .map(|s| s.color)
            .or_else(|| node.style.ink())
            .unwrap_or(DEFAULT_INK);
        let width = stroke.map_or(1.5, OpStrokeStyle::width);
        let _ = writeln!(
            self.body,
            "<line{id} x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"{}/>",
            f(node.x), f(node.y), f(node.x + node.width), f(node.y + node.height),
            color.hex(), f(width), alpha_attr("stroke-opacity", color.a * node.opacity)
        );
    }

    fn icon(&mut self, node: &ResolvedOpNode, id: &str) {
        let Some((family, name)) = &node.style.icon else {
            return;
        };
        let Some(icon) = op_icon_path(family, name) else {
            return;
        };
        let size = node.width.min(node.height);
        let color = node.style.ink().unwrap_or(DEFAULT_INK);
        let alpha = color.a * node.opacity;
        let paint = if icon.filled {
            format!(
                "fill=\"{}\"{}",
                color.hex(),
                alpha_attr("fill-opacity", alpha)
            )
        } else {
            format!(
                "fill=\"none\" stroke=\"{}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}",
                color.hex(), alpha_attr("stroke-opacity", alpha)
            )
        };
        let _ = writeln!(
            self.body,
            "<path{id} d=\"{}\" transform=\"translate({} {}) scale({})\" {paint}/>",
            icon.d,
            f(node.x + (node.width - size) / 2.0),
            f(node.y + (node.height - size) / 2.0),
            f4(size / icon.viewbox)
        );
    }

    fn text(&mut self, node: &ResolvedOpNode, id: &str) {
        let Some(text) = node
            .style
            .text
            .as_ref()
            .filter(|text| !text.text.is_empty())
        else {
            return;
        };
        let ink = node.style.ink().unwrap_or(DEFAULT_INK);
        let family = match text.family.as_str() {
            "" => "Inter, sans-serif".to_string(),
            family => format!("{}, Inter, sans-serif", xml_escape(family)),
        };
        let spacing = if text.letter_spacing.abs() > 0.001 {
            format!(" letter-spacing=\"{}\"", f(text.letter_spacing))
        } else {
            String::new()
        };
        let _ = write!(
            self.body,
            "<text{id} xml:space=\"preserve\" font-family=\"{family}\" font-size=\"{}\" font-weight=\"{}\" fill=\"{}\"{}{spacing}>",
            f(text.size),
            text.runs.first().map_or(400, |run| run.weight),
            ink.hex(),
            alpha_attr("fill-opacity", ink.a * node.opacity)
        );
        // Centre the glyphs in the line box: ascent and descent of a typical
        // sans take 0.97 and 0.24 em.
        let first = node.y + (text.line_advance() - text.size * 1.21) / 2.0 + text.size * 0.97;
        // Real advances come from the viewer's font, so anchor each line where
        // its alignment says instead of at an estimated left edge.
        let (anchor, anchor_x) = match text.align {
            super::OpTextAlign::Center => ("middle", node.x + node.width / 2.0),
            super::OpTextAlign::Right => ("end", node.x + node.width),
            _ => ("start", node.x),
        };
        for (index, line) in text.lines.iter().enumerate() {
            let y = first + text.line_advance() * index as f32;
            let _ = write!(
                self.body,
                "<tspan x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\">",
                f(anchor_x),
                f(y)
            );
            for run in text.runs_in(line.start, line.end) {
                let slice = xml_escape(&text.text[run.start..run.end]);
                let attrs = self.run_attrs(&run, text.size, text.runs[0].weight);
                if attrs.is_empty() {
                    self.body.push_str(&slice);
                } else {
                    let _ = write!(self.body, "<tspan{attrs}>{slice}</tspan>");
                }
            }
            self.body.push_str("</tspan>");
        }
        self.body.push_str("</text>\n");
    }

    fn run_attrs(&self, run: &super::OpTextRun, size: f32, weight: u16) -> String {
        let mut out = String::new();
        if (run.size - size).abs() > 0.01 {
            let _ = write!(out, " font-size=\"{}\"", f(run.size));
        }
        if run.weight != weight {
            let _ = write!(out, " font-weight=\"{}\"", run.weight);
        }
        if run.italic {
            out.push_str(" font-style=\"italic\"");
        }
        match (run.underline, run.strikethrough) {
            (true, true) => out.push_str(" text-decoration=\"underline line-through\""),
            (true, false) => out.push_str(" text-decoration=\"underline\""),
            (false, true) => out.push_str(" text-decoration=\"line-through\""),
            _ => {}
        }
        if let Some(color) = run.color {
            let _ = write!(out, " fill=\"{}\"", color.hex());
        }
        out
    }
}

/// Scale factors need more precision than coordinates.
fn f4(value: f32) -> String {
    let text = format!("{value:.5}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn points_path(points: &[(f32, f32)]) -> String {
    let mut out = String::new();
    for (index, (x, y)) in points.iter().enumerate() {
        let _ = write!(
            out,
            "{}{} {}",
            if index == 0 { "M" } else { "L" },
            f(*x),
            f(*y)
        );
    }
    out.push('Z');
    out
}

/// Corners of a regular polygon inscribed in the node's box, first one on top.
pub fn polygon_points(node: &ResolvedOpNode) -> Vec<(f32, f32)> {
    let sides = node.style.polygon_sides.max(3);
    let (rx, ry) = (node.width / 2.0, node.height / 2.0);
    (0..sides)
        .map(|index| {
            let turn = std::f32::consts::TAU * index as f32 / sides as f32;
            (node.x + rx + rx * turn.sin(), node.y + ry - ry * turn.cos())
        })
        .collect()
}

/// Outline of a pie or ring.
pub fn arc_points(node: &ResolvedOpNode) -> Vec<(f32, f32)> {
    let Some(arc) = node.style.arc else {
        return Vec::new();
    };
    let (rx, ry) = (node.width / 2.0, node.height / 2.0);
    let steps = ((arc.sweep.abs() / 4.0).ceil() as usize).clamp(2, 128);
    let point = |step: usize, scale: f32| {
        let angle = (arc.start + arc.sweep * step as f32 / steps as f32).to_radians();
        (
            node.x + rx + rx * scale * angle.cos(),
            node.y + ry + ry * scale * angle.sin(),
        )
    };
    let mut out: Vec<(f32, f32)> = (0..=steps).map(|step| point(step, 1.0)).collect();
    if arc.inner > 0.001 {
        out.extend((0..=steps).rev().map(|step| point(step, arc.inner)));
    } else if arc.sweep.abs() < 359.9 {
        out.push((node.x + rx, node.y + ry));
    }
    out
}

/// Extent of an SVG path's points, or `None` when it cannot be read.
fn path_bounds(d: &str) -> Option<[f32; 4]> {
    super::path::bounds(d)
}
