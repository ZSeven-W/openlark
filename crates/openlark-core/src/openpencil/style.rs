//! Everything needed to draw a node, resolved from its raw properties.
//!
//! The GPU canvas and the SVG exporter both paint from [`OpNodeStyle`], so a
//! design looks the same in the editor, in a doc, and in an exported file.

use serde_json::{Map, Value};

use super::text::{resolve_text, OpTextStyle};
use super::{OpDocument, OpFill, OpNode, OpNodeKind};

/// Straight-alpha colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl OpColor {
    /// Black or white, whichever reads better on this colour.
    pub fn contrast(self) -> Self {
        let luma =
            0.299 * f32::from(self.r) + 0.587 * f32::from(self.g) + 0.114 * f32::from(self.b);
        if luma > 150.0 {
            Self::rgb(0x11, 0x11, 0x11)
        } else {
            Self::rgb(0xFF, 0xFF, 0xFF)
        }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Reads `#rgb[a]`, `#rrggbb[aa]`, `rgb()`, `rgba()`, and the basic names.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Some(hex) = raw.strip_prefix('#') {
            return Self::parse_hex(hex);
        }
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "transparent" | "none" => return Some(Self::rgb(0, 0, 0).with_alpha(0.0)),
            "white" => return Some(Self::rgb(255, 255, 255)),
            "black" => return Some(Self::rgb(0, 0, 0)),
            _ => {}
        }
        let inner = lower
            .strip_prefix("rgba(")
            .or_else(|| lower.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let mut parts = inner
            .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
            .filter(|part| !part.is_empty());
        let mut channel = || -> Option<u8> {
            let part = parts.next()?;
            let value = match part.strip_suffix('%') {
                Some(percent) => percent.parse::<f32>().ok()? * 2.55,
                None => part.parse::<f32>().ok()?,
            };
            Some(value.round().clamp(0.0, 255.0) as u8)
        };
        let (r, g, b) = (channel()?, channel()?, channel()?);
        let a = match parts.next() {
            Some(part) => match part.strip_suffix('%') {
                Some(percent) => percent.parse::<f32>().ok()? / 100.0,
                None => part.parse::<f32>().ok()?,
            },
            None => 1.0,
        };
        Some(Self {
            r,
            g,
            b,
            a: a.clamp(0.0, 1.0),
        })
    }

    fn parse_hex(hex: &str) -> Option<Self> {
        if !hex.is_ascii() {
            return None;
        }
        let wide = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
        let nibble = |at: usize| {
            u8::from_str_radix(&hex[at..at + 1], 16)
                .ok()
                .map(|v| v * 17)
        };
        let (r, g, b, a) = match hex.len() {
            3 => (nibble(0)?, nibble(1)?, nibble(2)?, 255),
            4 => (nibble(0)?, nibble(1)?, nibble(2)?, nibble(3)?),
            6 => (wide(0..2)?, wide(2..4)?, wide(4..6)?, 255),
            8 => (wide(0..2)?, wide(2..4)?, wide(4..6)?, wide(6..8)?),
            _ => return None,
        };
        Some(Self {
            r,
            g,
            b,
            a: f32::from(a) / 255.0,
        })
    }

    /// Multiplies the existing alpha.
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (self.a * alpha).clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

pub type OpStops = Vec<(f32, OpColor)>;

#[derive(Debug, Clone, PartialEq)]
pub enum OpPaint {
    Solid(OpColor),
    /// `angle` is the `.op` angle: 0° points up, 90° points right.
    Linear {
        angle: f32,
        stops: OpStops,
    },
    /// Centre is a fraction of the box; `radius` a fraction of its longer side.
    Radial {
        cx: f32,
        cy: f32,
        radius: f32,
        stops: OpStops,
    },
    /// `colors` is row-major, `rows * cols` long.
    Mesh {
        rows: u32,
        cols: u32,
        colors: Vec<OpColor>,
    },
    Image {
        src: String,
        fit: OpImageFit,
        opacity: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpImageFit {
    #[default]
    Cover,
    Contain,
    Stretch,
    Tile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpStrokeAlign {
    Inside,
    #[default]
    Center,
    Outside,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpStrokeStyle {
    pub color: OpColor,
    /// `[top, right, bottom, left]`.
    pub sides: [f32; 4],
    pub align: OpStrokeAlign,
    pub dash: Vec<f32>,
}

impl OpStrokeStyle {
    pub fn width(&self) -> f32 {
        self.sides.into_iter().fold(0.0, f32::max)
    }

    pub fn is_uniform(&self) -> bool {
        self.sides
            .iter()
            .all(|side| (side - self.sides[0]).abs() < 0.001)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpShadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: OpColor,
    pub inner: bool,
}

/// Ellipse cut to a pie or ring, in degrees clockwise from the right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpArc {
    pub start: f32,
    pub sweep: f32,
    /// Hole radius as a fraction of the outer radius.
    pub inner: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpNodeStyle {
    /// Bottom layer first.
    pub fills: Vec<OpPaint>,
    pub stroke: Option<OpStrokeStyle>,
    /// `[top-left, top-right, bottom-right, bottom-left]`.
    pub radii: [f32; 4],
    pub shadows: Vec<OpShadow>,
    /// Layer blur radius.
    pub blur: f32,
    /// Degrees clockwise about the centre.
    pub rotation: f32,
    pub flip_x: bool,
    pub flip_y: bool,
    /// Children are cut to this node's box.
    pub clip: bool,
    pub text: Option<OpTextStyle>,
    /// Icon family and name.
    pub icon: Option<(String, String)>,
    pub arc: Option<OpArc>,
    pub polygon_sides: u32,
    pub even_odd: bool,
    /// Raw properties of a form control, drawn by [`super::controls`].
    pub control: Option<Map<String, Value>>,
    /// The border goes over the children, so a full-bleed child cannot hide it.
    pub stroke_on_top: bool,
    /// The document's own text colour, for labels beside a control.
    pub page_ink: Option<OpColor>,
}

impl OpNodeStyle {
    /// The first solid colour on top, for text and icons.
    pub fn ink(&self) -> Option<OpColor> {
        self.fills.iter().rev().find_map(|paint| match paint {
            OpPaint::Solid(color) => Some(*color),
            OpPaint::Linear { stops, .. } | OpPaint::Radial { stops, .. } => {
                stops.first().map(|stop| stop.1)
            }
            _ => None,
        })
    }

    pub fn is_transformed(&self) -> bool {
        self.rotation.abs() > 0.01 || self.flip_x || self.flip_y
    }
}

pub(super) const CONTROL_KINDS: [&str; 10] = [
    "text_input",
    "text_area",
    "number_input",
    "select",
    "switch",
    "checkbox",
    "slider",
    "progress",
    "radio_group",
    "tabs",
];

pub(super) fn resolve_style(doc: &OpDocument, node: &OpNode, depth: usize) -> OpNodeStyle {
    let number = |key: &str| number(&node.extra, key);
    let flag = |key: &str| node.extra.get(key).and_then(Value::as_bool);
    let string = |key: &str| node.extra.get(key).and_then(Value::as_str);

    // Authored front to back.
    let mut fills: Vec<OpPaint> = node
        .fill
        .iter()
        .rev()
        .filter_map(|fill| paint(doc, fill))
        .collect();
    let is_image = matches!(&node.node_type, OpNodeKind::Other(kind) if kind == "image");
    if is_image {
        let src = string("src").unwrap_or_default().to_string();
        let fit = image_fit(string("objectFit").or_else(|| string("mode")));
        fills.push(OpPaint::Image {
            src,
            fit,
            opacity: 1.0,
        });
    }
    let (shadows, blur) = effects(doc, &node.extra);
    let arc = (node.node_type == OpNodeKind::Ellipse).then(|| {
        let sweep = number("sweepAngle").unwrap_or(360.0);
        let inner = number("innerRadius").unwrap_or(0.0).clamp(0.0, 0.99);
        let start = number("startAngle").unwrap_or(0.0);
        (sweep.abs() < 359.9 || inner > 0.001).then_some(OpArc {
            start,
            sweep,
            inner,
        })
    });
    let control = match &node.node_type {
        OpNodeKind::Other(kind) if CONTROL_KINDS.contains(&kind.as_str()) => {
            Some(node.extra.clone())
        }
        _ => None,
    };
    OpNodeStyle {
        fills,
        stroke: stroke(doc, node),
        radii: node
            .corner_radius
            .map_or([0.0; 4], |radius| radius.to_array()),
        shadows,
        blur,
        rotation: node.rotation,
        flip_x: flag("flipX").unwrap_or(false),
        flip_y: flag("flipY").unwrap_or(false),
        // A root frame is an artboard, which clips unless told otherwise.
        clip: flag("clipContent").unwrap_or(depth == 0 && node.node_type == OpNodeKind::Frame),
        text: (node.node_type == OpNodeKind::Text).then(|| resolve_text(doc, node)),
        icon: (node.node_type == OpNodeKind::IconFont).then(|| {
            (
                string("iconFontFamily")
                    .unwrap_or("lucide")
                    .trim()
                    .to_string(),
                string("iconFontName")
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
        }),
        arc: arc.flatten(),
        polygon_sides: number("polygonCount")
            .map_or(3, |sides| sides as u32)
            .clamp(3, 64),
        even_odd: string("fillRule").is_some_and(|rule| rule.eq_ignore_ascii_case("evenodd")),
        stroke_on_top: control.is_none() && node.children.iter().any(|child| child.visible),
        page_ink: control
            .is_some()
            .then(|| OpColor::parse(&doc.resolve_color("$--foreground")))
            .flatten(),
        control,
    }
}

pub(super) fn number(map: &Map<String, Value>, key: &str) -> Option<f32> {
    map.get(key).and_then(Value::as_f64).map(|v| v as f32)
}

pub(super) fn color(doc: &OpDocument, raw: &str) -> Option<OpColor> {
    OpColor::parse(&doc.resolve_color(raw))
}

fn gradient_stops(
    doc: &OpDocument,
    stops: &[super::OpGradientStop],
    alpha: f32,
) -> Option<OpStops> {
    let stops: OpStops = stops
        .iter()
        .filter_map(|stop| Some((stop.offset, color(doc, &stop.color)?.with_alpha(alpha))))
        .collect();
    (!stops.is_empty()).then_some(stops)
}

fn image_fit(mode: Option<&str>) -> OpImageFit {
    match mode.unwrap_or_default() {
        "fit" | "contain" => OpImageFit::Contain,
        "stretch" => OpImageFit::Stretch,
        "tile" => OpImageFit::Tile,
        _ => OpImageFit::Cover,
    }
}

fn paint(doc: &OpDocument, fill: &OpFill) -> Option<OpPaint> {
    if !fill.is_enabled() {
        return None;
    }
    match fill {
        OpFill::Solid {
            color: raw,
            opacity,
            ..
        } => Some(OpPaint::Solid(
            color(doc, raw)?.with_alpha(opacity.unwrap_or(1.0)),
        )),
        OpFill::LinearGradient {
            angle,
            stops,
            opacity,
            ..
        } => Some(OpPaint::Linear {
            angle: angle.unwrap_or(0.0),
            stops: gradient_stops(doc, stops, opacity.unwrap_or(1.0))?,
        }),
        OpFill::RadialGradient {
            cx,
            cy,
            radius,
            stops,
            opacity,
            ..
        } => Some(OpPaint::Radial {
            cx: cx.unwrap_or(0.5),
            cy: cy.unwrap_or(0.5),
            radius: radius.unwrap_or(0.5),
            stops: gradient_stops(doc, stops, opacity.unwrap_or(1.0))?,
        }),
        OpFill::Image {
            url,
            mode,
            opacity,
            extra,
            ..
        } => {
            let src = if url.is_empty() {
                extra.get("src").and_then(Value::as_str).unwrap_or_default()
            } else {
                url
            };
            Some(OpPaint::Image {
                src: src.to_string(),
                fit: image_fit(mode.as_deref()),
                opacity: opacity.unwrap_or(1.0),
            })
        }
        OpFill::Other(raw) => other_paint(doc, raw),
    }
}

fn other_paint(doc: &OpDocument, raw: &Map<String, Value>) -> Option<OpPaint> {
    let alpha = number(raw, "opacity").unwrap_or(1.0);
    if raw.get("type").and_then(Value::as_str) != Some("mesh_gradient") {
        // Shaders need the GPU program OP Studio ships; show their plain colour.
        let fallback = raw.get("fallback").or_else(|| raw.get("color"))?.as_str()?;
        return Some(OpPaint::Solid(color(doc, fallback)?.with_alpha(alpha)));
    }
    let count = |key: &str| number(raw, key).map_or(0, |v| v as u32).min(16);
    let (rows, cols) = (count("rows"), count("cols"));
    let stops = raw.get("stops")?.as_array()?;
    let first = stops.first()?.get("color")?.as_str()?;
    let base = color(doc, first)?.with_alpha(alpha);
    if rows == 0 || cols == 0 {
        return Some(OpPaint::Solid(base));
    }
    let mut colors = vec![base; (rows * cols) as usize];
    for stop in stops {
        let at = |key: &str| stop.get(key).and_then(Value::as_u64).map(|v| v as u32);
        let (Some(row), Some(col)) = (at("row"), at("col")) else {
            continue;
        };
        let value = stop
            .get("color")
            .and_then(Value::as_str)
            .and_then(|raw| color(doc, raw));
        if let (true, Some(value)) = (row < rows && col < cols, value) {
            colors[(row * cols + col) as usize] = value.with_alpha(alpha);
        }
    }
    Some(OpPaint::Mesh { rows, cols, colors })
}

fn stroke(doc: &OpDocument, node: &OpNode) -> Option<OpStrokeStyle> {
    let stroke = node.stroke.as_ref()?;
    let sides = stroke.thickness.sides();
    let color = color(doc, stroke.primary_color()?)?;
    if sides.iter().all(|side| *side <= 0.0) || color.a <= 0.0 {
        return None;
    }
    let dash = stroke.extra.get("dashPattern").and_then(Value::as_array);
    Some(OpStrokeStyle {
        color,
        sides,
        align: match stroke.align.as_deref() {
            Some("inside") => OpStrokeAlign::Inside,
            Some("outside") => OpStrokeAlign::Outside,
            _ => OpStrokeAlign::Center,
        },
        dash: dash
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_f64().map(|v| v as f32))
            .collect(),
    })
}

fn effects(doc: &OpDocument, extra: &Map<String, Value>) -> (Vec<OpShadow>, f32) {
    let mut shadows = Vec::new();
    let mut blur = 0.0_f32;
    let list = extra.get("effects").and_then(Value::as_array);
    for effect in list.into_iter().flatten().filter_map(Value::as_object) {
        if effect.get("visible").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let get = |key: &str| number(effect, key).unwrap_or(0.0);
        match effect.get("type").and_then(Value::as_str) {
            Some("shadow" | "drop-shadow") => {
                let raw = effect
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("#00000040");
                let Some(color) = color(doc, raw) else {
                    continue;
                };
                shadows.push(OpShadow {
                    dx: get("offsetX"),
                    dy: get("offsetY"),
                    blur: get("blur").max(0.0),
                    spread: get("spread"),
                    color,
                    inner: effect
                        .get("inner")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                });
            }
            Some("blur") => blur = blur.max(get("radius")),
            _ => {}
        }
    }
    (shadows, blur)
}
