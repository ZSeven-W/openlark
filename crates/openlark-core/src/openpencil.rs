//! Canonical OpenPencil (`.op` / `PenDocument`) Rust engine for OpenLark.
//!
//! Pure Rust, zero external runtime dependencies beyond workspace `serde`/`serde_json`,
//! 100% compatible with `wasm32-unknown-unknown` and `aarch64-unknown-linux-ohos`.
//!
//! Provides:
//! - Lossless `.op` document data model & JSON codec (`OpDocument`, `OpPage`, `OpNode`, `OpVariable`)
//! - Design variable resolution (`$var`, `var(--var)`)
//! - Flexbox + absolute layout resolution (`compute_scene_rects`)
//! - Pure interactive document mutations & hit-testing
//! - SVG rendering (`render_op_to_svg`) & multi-target Design-to-Code (`export_op_code`)
//! - Automated Design Lint (`lint_op_document`)
//! - Built-in starter templates (`create_starter_op_doc`)
//! - Live OpenPencil MCP JSON-RPC 2.0 client bridge (behind `native-http` on non-wasm targets)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::fmt::Write as _;

use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod controls;
mod icons;
mod path;
mod style;
mod svg;
mod text;
mod wire;

pub use controls::control_parts;
pub use icons::{op_icon_path, OpIconPath};
pub use style::{
    OpArc, OpColor, OpImageFit, OpNodeStyle, OpPaint, OpShadow, OpStops, OpStrokeAlign,
    OpStrokeStyle,
};
pub use svg::{arc_points, polygon_points};
pub use text::{estimate_width, MeasureText, OpTextAlign, OpTextLine, OpTextRun, OpTextStyle};
pub use wire::OpThickness;

const DEFAULT_OP_VERSION: &str = "0.8.5";

fn default_version() -> String {
    DEFAULT_OP_VERSION.to_string()
}

fn default_page_id() -> String {
    "page-1".to_string()
}

fn default_page_name() -> String {
    "Page 1".to_string()
}

fn default_opacity() -> f32 {
    1.0
}

fn is_default_opacity(v: &f32) -> bool {
    (*v - 1.0).abs() < f32::EPSILON
}

fn is_zero_f32(v: &f32) -> bool {
    v.abs() < f32::EPSILON
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn is_false(v: &bool) -> bool {
    !*v
}

// ---------------------------------------------------------------------------
// 1. Canonical OpenPencil `.op` Data Model & Codec
// ---------------------------------------------------------------------------

/// Design token variable stored under `variables` in an `.op` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpVariable {
    #[serde(rename = "type")]
    pub var_type: String,
    pub value: Value,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl OpVariable {
    pub fn color(hex: impl Into<String>) -> Self {
        Self {
            var_type: "color".to_string(),
            value: Value::String(hex.into()),
            extra: Map::new(),
        }
    }

    pub fn number(val: f32) -> Self {
        Self {
            var_type: "number".to_string(),
            value: serde_json::json!(val),
            extra: Map::new(),
        }
    }

    pub fn string(val: impl Into<String>) -> Self {
        Self {
            var_type: "string".to_string(),
            value: Value::String(val.into()),
            extra: Map::new(),
        }
    }
}

/// Canonical OpenPencil node kind, with `Other(String)` for forward compatibility
/// (e.g. `text_input` in real `.op` files).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum OpNodeKind {
    Frame,
    Group,
    Rectangle,
    Ellipse,
    Polygon,
    Line,
    Text,
    Path,
    IconFont,
    Ref,
    Other(String),
}

impl OpNodeKind {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Frame => "frame",
            Self::Group => "group",
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Polygon => "polygon",
            Self::Line => "line",
            Self::Text => "text",
            Self::Path => "path",
            Self::IconFont => "icon_font",
            Self::Ref => "ref",
            Self::Other(s) => s.as_str(),
        }
    }

    pub fn from_type_str(s: &str) -> Self {
        match s {
            "frame" => Self::Frame,
            "group" => Self::Group,
            "rectangle" => Self::Rectangle,
            "ellipse" => Self::Ellipse,
            "polygon" => Self::Polygon,
            "line" => Self::Line,
            "text" => Self::Text,
            "path" => Self::Path,
            "icon_font" | "iconFont" => Self::IconFont,
            "ref" => Self::Ref,
            other => Self::Other(other.to_string()),
        }
    }
}

impl Serialize for OpNodeKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OpNodeKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_type_str(&s))
    }
}

/// Sizing specification for an OpenPencil node axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpSize {
    Fixed(f32),
    FitContent,
    FillContainer(Option<f32>),
}

impl OpSize {
    fn parse_str(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed == "fit_content" || trimmed.starts_with("fit_content(") {
            return Self::FitContent;
        }
        if trimmed == "fill_container" {
            return Self::FillContainer(None);
        }
        if let Some(inner) = trimmed
            .strip_prefix("fill_container(")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            return Self::FillContainer(inner.trim().parse::<f32>().ok());
        }
        if let Ok(v) = trimmed.parse::<f32>() {
            return Self::Fixed(v);
        }
        Self::FitContent
    }
}

impl Serialize for OpSize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Fixed(v) => serializer.serialize_f32(*v),
            Self::FitContent => serializer.serialize_str("fit_content"),
            Self::FillContainer(None) => serializer.serialize_str("fill_container"),
            Self::FillContainer(Some(v)) => serializer.serialize_str(&format!("fill_container({v})")),
        }
    }
}

impl<'de> Deserialize<'de> for OpSize {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OpSizeVisitor;

        impl<'de> Visitor<'de> for OpSizeVisitor {
            type Value = OpSize;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a number or an OpenPencil size string ('fit_content', 'fill_container')")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(OpSize::Fixed(v as f32))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(OpSize::Fixed(v as f32))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(OpSize::Fixed(v as f32))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(OpSize::parse_str(v))
            }
        }

        deserializer.deserialize_any(OpSizeVisitor)
    }
}

/// Auto-layout mode for container nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpLayout {
    #[default]
    None,
    Horizontal,
    Vertical,
}

/// Padding specification supporting uniform number, 2-value `[v, h]`, or 4-value `[t, r, b, l]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpPadding {
    Uniform(f32),
    Pair(f32, f32),
    Sides([f32; 4]),
}

impl OpPadding {
    /// Returns `[top, right, bottom, left]`.
    pub fn to_trbl(&self) -> [f32; 4] {
        match *self {
            Self::Uniform(v) => [v, v, v, v],
            Self::Pair(v, h) => [v, h, v, h],
            Self::Sides(s) => s,
        }
    }
}

impl Serialize for OpPadding {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Uniform(v) => serializer.serialize_f32(*v),
            Self::Pair(v, h) => [*v, *h].serialize(serializer),
            Self::Sides(arr) => arr.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for OpPadding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let val = Value::deserialize(deserializer)?;
        match val {
            Value::Number(n) => Ok(Self::Uniform(n.as_f64().unwrap_or(0.0) as f32)),
            Value::Array(arr) => {
                let nums: Vec<f32> = arr
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(0.0) as f32)
                    .collect();
                match nums.as_slice() {
                    [] => Ok(Self::Uniform(0.0)),
                    [a] => Ok(Self::Uniform(*a)),
                    [v, h] => Ok(Self::Pair(*v, *h)),
                    [t, r, b] => Ok(Self::Sides([*t, *r, *b, *r])),
                    [t, r, b, l, ..] => Ok(Self::Sides([*t, *r, *b, *l])),
                }
            }
            _ => Err(de::Error::custom("expected number or array for padding")),
        }
    }
}

/// Corner radius specification: uniform float or 4-corner `[tl, tr, br, bl]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpCornerRadius {
    Uniform(f32),
    Corners([f32; 4]),
}

impl OpCornerRadius {
    pub fn to_array(&self) -> [f32; 4] {
        match *self {
            Self::Uniform(r) => [r, r, r, r],
            Self::Corners(c) => c,
        }
    }

    pub fn primary(&self) -> f32 {
        match *self {
            Self::Uniform(r) => r,
            Self::Corners([tl, tr, br, bl]) => tl.max(tr).max(br).max(bl),
        }
    }
}

impl Serialize for OpCornerRadius {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Uniform(v) => serializer.serialize_f32(*v),
            Self::Corners(arr) => arr.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for OpCornerRadius {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let val = Value::deserialize(deserializer)?;
        match val {
            Value::Number(n) => Ok(Self::Uniform(n.as_f64().unwrap_or(0.0) as f32)),
            Value::Array(arr) => {
                let nums: Vec<f32> = arr
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(0.0) as f32)
                    .collect();
                match nums.as_slice() {
                    [] => Ok(Self::Uniform(0.0)),
                    [a] => Ok(Self::Uniform(*a)),
                    [a, b] => Ok(Self::Corners([*a, *b, *a, *b])),
                    [a, b, c] => Ok(Self::Corners([*a, *b, *c, *b])),
                    [tl, tr, br, bl, ..] => Ok(Self::Corners([*tl, *tr, *br, *bl])),
                }
            }
            _ => Err(de::Error::custom("expected number or array for cornerRadius")),
        }
    }
}

/// Gradient stop used in `LinearGradient` and `RadialGradient` fills.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpGradientStop {
    pub offset: f32,
    pub color: String,
}

/// Fill layer on an OpenPencil node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum OpFill {
    #[serde(rename = "solid")]
    Solid {
        color: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
        extra: Map<String, Value>,
    },
    #[serde(rename = "linear_gradient")]
    LinearGradient {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle: Option<f32>,
        #[serde(default)]
        stops: Vec<OpGradientStop>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
        extra: Map<String, Value>,
    },
    #[serde(rename = "radial_gradient")]
    RadialGradient {
        /// Centre and radius as fractions of the box; `None` means `0.5`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cx: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cy: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f32>,
        #[serde(default)]
        stops: Vec<OpGradientStop>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
        extra: Map<String, Value>,
    },
    #[serde(rename = "image")]
    Image {
        #[serde(default)]
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
        extra: Map<String, Value>,
    },
    /// Mesh gradients, shaders, and fill kinds this version does not know yet.
    /// Kept verbatim so saving never drops them.
    #[serde(untagged)]
    Other(Map<String, Value>),
}

impl OpFill {
    pub fn solid(color: impl Into<String>) -> Self {
        Self::Solid {
            color: color.into(),
            opacity: None,
            enabled: None,
            extra: Map::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Solid { enabled, .. }
            | Self::LinearGradient { enabled, .. }
            | Self::RadialGradient { enabled, .. }
            | Self::Image { enabled, .. } => enabled.unwrap_or(true),
            Self::Other(raw) => raw.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        }
    }

    pub fn primary_color(&self) -> Option<&str> {
        if !self.is_enabled() {
            return None;
        }
        match self {
            Self::Solid { color, .. } => Some(color.as_str()),
            Self::LinearGradient { stops, .. } | Self::RadialGradient { stops, .. } => {
                stops.first().map(|s| s.color.as_str())
            }
            Self::Image { .. } => None,
            Self::Other(raw) => raw
                .get("stops")
                .and_then(Value::as_array)
                .and_then(|stops| stops.first())
                .and_then(|stop| stop.get("color"))
                .and_then(Value::as_str),
        }
    }
}

fn deserialize_fills<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<OpFill>, D::Error> {
    let val = Value::deserialize(deserializer)?;
    match val {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if let Ok(fill) = serde_json::from_value::<OpFill>(item) {
                    out.push(fill);
                }
            }
            Ok(out)
        }
        Value::Object(_) => match serde_json::from_value::<OpFill>(val) {
            Ok(fill) => Ok(vec![fill]),
            Err(_) => Ok(Vec::new()),
        },
        Value::String(hex) => Ok(vec![OpFill::solid(hex)]),
        _ => Ok(Vec::new()),
    }
}

fn deserialize_opt_font_weight<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u16>, D::Error> {
    let val = Option::<Value>::deserialize(deserializer)?;
    let Some(val) = val else {
        return Ok(None);
    };
    match val {
        Value::Number(n) => Ok(n.as_u64().map(|v| v as u16).or_else(|| n.as_f64().map(|v| v as u16))),
        Value::String(s) => {
            let trimmed = s.trim().to_ascii_lowercase();
            let parsed = match trimmed.as_str() {
                "thin" => Some(100),
                "extralight" | "extra-light" => Some(200),
                "light" => Some(300),
                "normal" | "regular" => Some(400),
                "medium" => Some(500),
                "semibold" | "semi-bold" => Some(600),
                "bold" => Some(700),
                "extrabold" | "extra-bold" => Some(800),
                "black" => Some(900),
                other => other.parse::<u16>().ok(),
            };
            Ok(parsed)
        }
        _ => Ok(None),
    }
}

/// Stroke specification on an OpenPencil node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpStroke {
    #[serde(default)]
    pub thickness: OpThickness,
    #[serde(default, deserialize_with = "deserialize_fills", skip_serializing_if = "Vec::is_empty")]
    pub fill: Vec<OpFill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl OpStroke {
    pub fn solid(color: impl Into<String>, thickness: f32) -> Self {
        Self {
            thickness: OpThickness::Uniform(thickness),
            fill: vec![OpFill::solid(color)],
            align: None,
            extra: Map::new(),
        }
    }

    pub fn primary_color(&self) -> Option<&str> {
        self.fill.iter().find_map(OpFill::primary_color).or_else(|| {
            self.extra.get("color").and_then(Value::as_str)
        })
    }
}

/// Canonical OpenPencil node with lossless round-trip support for unknown fields via `extra`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: OpNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<OpSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<OpSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<OpLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<OpPadding>,
    #[serde(rename = "justifyContent", default, skip_serializing_if = "Option::is_none")]
    pub justify_content: Option<String>,
    #[serde(rename = "alignItems", default, skip_serializing_if = "Option::is_none")]
    pub align_items: Option<String>,
    #[serde(rename = "cornerRadius", default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<OpCornerRadius>,
    #[serde(default, deserialize_with = "deserialize_fills", skip_serializing_if = "Vec::is_empty")]
    pub fill: Vec<OpFill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<OpStroke>,
    #[serde(default = "default_opacity", skip_serializing_if = "is_default_opacity")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub rotation: f32,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(rename = "fontFamily", default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(rename = "fontSize", default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(
        rename = "fontWeight",
        default,
        deserialize_with = "deserialize_opt_font_weight",
        skip_serializing_if = "Option::is_none"
    )]
    pub font_weight: Option<u16>,
    #[serde(rename = "lineHeight", default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(rename = "textAlign", default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OpNode>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl OpNode {
    /// A straight line from `(0, 0)` to `(x2, y2)`.
    pub fn line(id: impl Into<String>, name: impl Into<String>, x2: f32, y2: f32) -> Self {
        let mut node = Self::new(id, OpNodeKind::Line);
        node.name = Some(name.into());
        node.set_line_end(x2, y2);
        node
    }

    fn set_line_end(&mut self, x2: f32, y2: f32) {
        self.extra.insert("x2".to_string(), Value::from(x2));
        self.extra.insert("y2".to_string(), Value::from(y2));
    }

    /// Creates a new minimal node with sensible defaults.
    pub fn new(id: impl Into<String>, node_type: OpNodeKind) -> Self {
        Self {
            id: id.into(),
            node_type,
            name: None,
            x: None,
            y: None,
            width: None,
            height: None,
            layout: None,
            gap: None,
            padding: None,
            justify_content: None,
            align_items: None,
            corner_radius: None,
            fill: Vec::new(),
            stroke: None,
            opacity: 1.0,
            rotation: 0.0,
            visible: true,
            locked: false,
            content: None,
            font_family: None,
            font_size: None,
            font_weight: None,
            line_height: None,
            text_align: None,
            d: None,
            children: Vec::new(),
            extra: Map::new(),
        }
    }

    pub fn frame(id: impl Into<String>, name: impl Into<String>, w: f32, h: f32) -> Self {
        let mut n = Self::new(id, OpNodeKind::Frame);
        n.name = Some(name.into());
        n.width = Some(OpSize::Fixed(w));
        n.height = Some(OpSize::Fixed(h));
        n.layout = Some(OpLayout::None);
        n
    }

    pub fn text(
        id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
        font_size: f32,
        color: impl Into<String>,
    ) -> Self {
        let mut n = Self::new(id, OpNodeKind::Text);
        n.name = Some(name.into());
        n.width = Some(OpSize::FitContent);
        n.height = Some(OpSize::FitContent);
        n.content = Some(content.into());
        n.font_family = Some("Inter".to_string());
        n.font_size = Some(font_size);
        n.font_weight = Some(400);
        n.line_height = Some(1.5);
        n.fill = vec![OpFill::solid(color)];
        n
    }

    pub fn rect(
        id: impl Into<String>,
        name: impl Into<String>,
        w: f32,
        h: f32,
        color: impl Into<String>,
    ) -> Self {
        let mut n = Self::new(id, OpNodeKind::Rectangle);
        n.name = Some(name.into());
        n.width = Some(OpSize::Fixed(w));
        n.height = Some(OpSize::Fixed(h));
        n.fill = vec![OpFill::solid(color)];
        n
    }

    pub fn ellipse(
        id: impl Into<String>,
        name: impl Into<String>,
        w: f32,
        h: f32,
        color: impl Into<String>,
    ) -> Self {
        let mut n = Self::new(id, OpNodeKind::Ellipse);
        n.name = Some(name.into());
        n.width = Some(OpSize::Fixed(w));
        n.height = Some(OpSize::Fixed(h));
        n.fill = vec![OpFill::solid(color)];
        n
    }

    pub fn path(
        id: impl Into<String>,
        name: impl Into<String>,
        d: impl Into<String>,
        w: f32,
        h: f32,
    ) -> Self {
        let mut n = Self::new(id, OpNodeKind::Path);
        n.name = Some(name.into());
        n.d = Some(d.into());
        n.width = Some(OpSize::Fixed(w));
        n.height = Some(OpSize::Fixed(h));
        n
    }

    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(self.id.as_str())
    }

    pub fn subtree_count(&self) -> usize {
        1 + self.children.iter().map(Self::subtree_count).sum::<usize>()
    }
}

/// A single page inside an OpenPencil `.op` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpPage {
    #[serde(default = "default_page_id")]
    pub id: String,
    #[serde(default = "default_page_name")]
    pub name: String,
    #[serde(default)]
    pub children: Vec<OpNode>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl OpPage {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            children: Vec::new(),
            extra: Map::new(),
        }
    }

    pub fn node_count(&self) -> usize {
        self.children.iter().map(OpNode::subtree_count).sum()
    }
}

/// Canonical OpenPencil `.op` document supporting both single-page root `children`
/// (e.g. `design/find-replace.op`, `design/jiange.op`) and multi-page `pages`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpDocument {
    pub version: String,
    pub name: String,
    pub variables: BTreeMap<String, OpVariable>,
    pub themes: Option<Value>,
    pub pages: Vec<OpPage>,
    pub extra: Map<String, Value>,
    /// Tracks whether the document should serialize single-page content under root `children`
    /// for lossless round-tripping with OpenPencil CLI `.op` files.
    uses_root_children: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct RawOpDocument {
    #[serde(default = "default_version")]
    version: String,
    #[serde(default)]
    name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    variables: BTreeMap<String, OpVariable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    themes: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pages: Option<Vec<OpPage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    children: Option<Vec<OpNode>>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    extra: Map<String, Value>,
}

impl Serialize for OpDocument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let serialize_as_root_children = self.uses_root_children && self.pages.len() <= 1;
        let raw = if serialize_as_root_children {
            RawOpDocument {
                version: self.version.clone(),
                name: self.name.clone(),
                variables: self.variables.clone(),
                themes: self.themes.clone(),
                pages: None,
                children: Some(
                    self.pages
                        .first()
                        .map(|p| p.children.clone())
                        .unwrap_or_default(),
                ),
                extra: self.extra.clone(),
            }
        } else {
            RawOpDocument {
                version: self.version.clone(),
                name: self.name.clone(),
                variables: self.variables.clone(),
                themes: self.themes.clone(),
                pages: Some(self.pages.clone()),
                children: None,
                extra: self.extra.clone(),
            }
        };
        if wire::has_lifted_values(&self.pages) {
            // Through text, so `f32` fields keep their short decimal form.
            let mut value = serde_json::to_string(&raw)
                .and_then(|text| serde_json::from_str::<Value>(&text))
                .map_err(serde::ser::Error::custom)?;
            wire::restore_values(&mut value);
            return value.serialize(serializer);
        }
        raw.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for OpDocument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut value = Value::deserialize(deserializer)?;
        wire::lift_values(&mut value);
        let raw: RawOpDocument = serde_json::from_value(value).map_err(de::Error::custom)?;
        let (pages, uses_root_children) = match (raw.pages, raw.children) {
            (Some(pages), _) if !pages.is_empty() => (pages, false),
            (Some(pages), Some(children)) if !children.is_empty() => {
                let mut page = OpPage::new("page-1", "Page 1");
                page.children = children;
                let mut merged = pages;
                merged.push(page);
                (merged, false)
            }
            (Some(pages), _) => (pages, false),
            (None, Some(children)) => {
                let mut page = OpPage::new("page-1", "Page 1");
                page.children = children;
                (vec![page], true)
            }
            (None, None) => (vec![OpPage::new("page-1", "Page 1")], true),
        };
        Ok(Self {
            version: raw.version,
            name: raw.name,
            variables: raw.variables,
            themes: raw.themes,
            pages,
            extra: raw.extra,
            uses_root_children,
        })
    }
}

impl Default for OpDocument {
    fn default() -> Self {
        Self::new("Untitled Design")
    }
}

impl OpDocument {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            version: DEFAULT_OP_VERSION.to_string(),
            name: name.into(),
            variables: BTreeMap::new(),
            themes: None,
            pages: vec![OpPage::new("page-1", "Page 1")],
            extra: Map::new(),
            uses_root_children: true,
        }
    }

    pub fn from_op_json(input: &str) -> Result<Self, String> {
        serde_json::from_str::<Self>(input).map_err(|e| format!("Failed to parse .op JSON: {e}"))
    }

    pub fn to_op_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize .op JSON: {e}"))
    }

    pub fn to_op_json_pretty(&self) -> Result<String, String> {
        self.to_op_json()
    }

    pub fn to_op_json_compact(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| format!("Failed to serialize compact .op JSON: {e}"))
    }

    pub fn page(&self, page_idx: usize) -> Option<&OpPage> {
        self.pages.get(page_idx)
    }

    pub fn page_mut(&mut self, page_idx: usize) -> Option<&mut OpPage> {
        self.pages.get_mut(page_idx)
    }

    pub fn total_node_count(&self) -> usize {
        self.pages.iter().map(OpPage::node_count).sum()
    }

    pub fn page_node_count(&self, page_idx: usize) -> usize {
        self.pages.get(page_idx).map(OpPage::node_count).unwrap_or(0)
    }

    /// Resolves `$var-name` or `var(--var-name)` color references using `self.variables`.
    pub fn resolve_color(&self, raw: &str) -> String {
        self.resolve_color_depth(raw.trim(), 0)
    }

    fn resolve_color_depth(&self, raw: &str, depth: usize) -> String {
        if depth >= 8 {
            return raw.to_string();
        }
        let Some(var_name) = extract_var_name(raw) else {
            return raw.to_string();
        };
        let Some(var) = self.variables.get(var_name) else {
            return raw.to_string();
        };
        if let Some(s) = extract_string_from_var_value(&var.value) {
            return self.resolve_color_depth(s.trim(), depth + 1);
        }
        raw.to_string()
    }

    /// Resolves a numeric value or `$var` / `var(--var)` variable reference to `f32`.
    pub fn resolve_number(&self, raw: &Value) -> Option<f32> {
        self.resolve_number_depth(raw, 0)
    }

    fn resolve_number_depth(&self, raw: &Value, depth: usize) -> Option<f32> {
        if depth >= 8 {
            return None;
        }
        match raw {
            Value::Number(n) => n.as_f64().map(|v| v as f32),
            Value::String(s) => {
                let trimmed = s.trim();
                if let Some(var_name) = extract_var_name(trimmed) {
                    let var = self.variables.get(var_name)?;
                    return self.resolve_number_depth(&var.value, depth + 1);
                }
                trimmed.parse::<f32>().ok()
            }
            Value::Array(arr) => arr
                .first()
                .and_then(|item| item.get("value"))
                .and_then(|v| self.resolve_number_depth(v, depth + 1)),
            Value::Object(obj) => obj
                .get("default")
                .or_else(|| obj.get("value"))
                .or_else(|| obj.values().next())
                .and_then(|v| self.resolve_number_depth(v, depth + 1)),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // 3. Interactive Document Mutations & Queries
    // -----------------------------------------------------------------------

    pub fn add_node(
        &mut self,
        page_idx: usize,
        parent_id: Option<&str>,
        mut node: OpNode,
    ) -> Result<String, String> {
        if page_idx >= self.pages.len() {
            return Err(format!("Page index {page_idx} out of bounds"));
        }
        if node.id.trim().is_empty() {
            node.id = self.next_unique_id(page_idx, "n");
        }
        let inserted_id = node.id.clone();
        let page = &mut self.pages[page_idx];
        match parent_id {
            None => {
                page.children.push(node);
                Ok(inserted_id)
            }
            Some(pid) => {
                if let Some(parent) = find_node_mut_in_slice(&mut page.children, pid) {
                    parent.children.push(node);
                    Ok(inserted_id)
                } else {
                    Err(format!("Parent node '{pid}' not found on page {page_idx}"))
                }
            }
        }
    }

    /// Adds a freely placed node to the page, in front of everything on it.
    pub fn add_node_in_front(&mut self, page_idx: usize, node: OpNode) -> Result<String, String> {
        let id = self.add_node(page_idx, None, node)?;
        self.pages[page_idx].children.rotate_right(1);
        Ok(id)
    }

    pub fn delete_node(&mut self, page_idx: usize, id: &str) -> bool {
        let Some(page) = self.pages.get_mut(page_idx) else {
            return false;
        };
        delete_node_in_slice(&mut page.children, id)
    }

    pub fn duplicate_node(&mut self, page_idx: usize, id: &str) -> Option<String> {
        if page_idx >= self.pages.len() {
            return None;
        }
        let mut used_ids = HashSet::new();
        collect_ids(&self.pages[page_idx].children, &mut used_ids);
        let page = &mut self.pages[page_idx];
        duplicate_node_in_slice(&mut page.children, id, true, &mut used_ids)
    }

    pub fn move_node(&mut self, page_idx: usize, id: &str, dx: f32, dy: f32) -> bool {
        let Some(node) = self.find_node_mut(page_idx, id) else {
            return false;
        };
        node.x = Some(node.x.unwrap_or(0.0) + dx);
        node.y = Some(node.y.unwrap_or(0.0) + dy);
        true
    }

    pub fn resize_node(&mut self, page_idx: usize, id: &str, w: f32, h: f32) -> bool {
        let Some(node) = self.find_node_mut(page_idx, id) else {
            return false;
        };
        let (w, h) = (w.max(1.0), h.max(1.0));
        if let Some((x2, y2)) = line_end(node) {
            node.set_line_end(w.copysign(x2), h.copysign(y2));
        } else {
            node.width = Some(OpSize::Fixed(w));
            node.height = Some(OpSize::Fixed(h));
        }
        true
    }

    pub fn update_node_fill(&mut self, page_idx: usize, id: &str, hex: &str) -> bool {
        let Some(node) = self.find_node_mut(page_idx, id) else {
            return false;
        };
        if let Some(first) = node.fill.first_mut() {
            *first = OpFill::solid(hex);
        } else {
            node.fill.push(OpFill::solid(hex));
        }
        true
    }

    pub fn update_node_text(&mut self, page_idx: usize, id: &str, content: &str) -> bool {
        let Some(node) = self.find_node_mut(page_idx, id) else {
            return false;
        };
        node.content = Some(content.to_string());
        true
    }

    pub fn toggle_visible(&mut self, page_idx: usize, id: &str) -> Option<bool> {
        let node = self.find_node_mut(page_idx, id)?;
        node.visible = !node.visible;
        Some(node.visible)
    }

    pub fn toggle_locked(&mut self, page_idx: usize, id: &str) -> Option<bool> {
        let node = self.find_node_mut(page_idx, id)?;
        node.locked = !node.locked;
        Some(node.locked)
    }

    pub fn add_page(&mut self, name: impl Into<String>) -> usize {
        let mut idx = self.pages.len() + 1;
        let mut id = format!("page-{idx}");
        while self.pages.iter().any(|p| p.id == id) {
            idx += 1;
            id = format!("page-{idx}");
        }
        self.pages.push(OpPage::new(id, name));
        if self.pages.len() > 1 {
            self.uses_root_children = false;
        }
        self.pages.len() - 1
    }

    pub fn remove_page(&mut self, idx: usize) -> bool {
        if self.pages.len() <= 1 || idx >= self.pages.len() {
            return false;
        }
        self.pages.remove(idx);
        true
    }

    pub fn set_variable(&mut self, key: impl Into<String>, var: OpVariable) {
        self.variables.insert(key.into(), var);
    }

    pub fn find_node(&self, page_idx: usize, id: &str) -> Option<&OpNode> {
        let page = self.pages.get(page_idx)?;
        find_node_in_slice(&page.children, id)
    }

    pub fn find_node_mut(&mut self, page_idx: usize, id: &str) -> Option<&mut OpNode> {
        let page = self.pages.get_mut(page_idx)?;
        find_node_mut_in_slice(&mut page.children, id)
    }

    /// Returns the ID of the top-most visible, unlocked node at `(doc_x, doc_y)`.
    pub fn hit_test(&self, page_idx: usize, doc_x: f32, doc_y: f32) -> Option<String> {
        let rects = compute_scene_rects(self, page_idx);
        rects.into_iter().rev().find_map(|r| {
            if !r.visible || r.locked {
                return None;
            }
            let hit_x = doc_x >= r.x && doc_x <= r.x + r.width;
            let hit_y = doc_y >= r.y && doc_y <= r.y + r.height;
            if hit_x && hit_y {
                Some(r.id)
            } else {
                None
            }
        })
    }

    /// Convenience wrapper around `compute_scene_rects(self, page_idx)`.
    pub fn compute_scene_rects(&self, page_idx: usize) -> Vec<ResolvedOpNode> {
        compute_scene_rects(self, page_idx)
    }

    fn next_unique_id(&self, page_idx: usize, prefix: &str) -> String {
        let mut used = HashSet::new();
        if let Some(page) = self.pages.get(page_idx) {
            collect_ids(&page.children, &mut used);
        }
        allocate_unique_id(prefix, &mut used)
    }
}

fn extract_var_name(raw: &str) -> Option<&str> {
    if let Some(rest) = raw.strip_prefix('$') {
        let name = rest.trim();
        return if name.is_empty() { None } else { Some(name) };
    }
    if let Some(inner) = raw.strip_prefix("var(").and_then(|s| s.strip_suffix(')')) {
        let inner = inner.trim();
        let name = inner.strip_prefix("--").unwrap_or(inner).trim();
        return if name.is_empty() { None } else { Some(name) };
    }
    None
}

fn extract_string_from_var_value(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s.as_str()),
        Value::Array(arr) => arr
            .first()
            .and_then(|item| item.get("value"))
            .and_then(extract_string_from_var_value),
        Value::Object(obj) => obj
            .get("default")
            .or_else(|| obj.get("value"))
            .or_else(|| obj.values().next())
            .and_then(extract_string_from_var_value),
        _ => None,
    }
}

fn collect_ids(nodes: &[OpNode], out: &mut HashSet<String>) {
    for n in nodes {
        out.insert(n.id.clone());
        collect_ids(&n.children, out);
    }
}

fn allocate_unique_id(prefix: &str, used: &mut HashSet<String>) -> String {
    let mut counter = used.len() + 1;
    loop {
        let candidate = format!("{prefix}{counter}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}

fn reassign_ids_recursively(node: &mut OpNode, used: &mut HashSet<String>) {
    let base = if node.id.is_empty() { "n" } else { &node.id };
    let mut suffix = 2usize;
    let new_id = loop {
        let cand = format!("{base}_copy{suffix}");
        if used.insert(cand.clone()) {
            break cand;
        }
        suffix += 1;
    };
    node.id = new_id;
    for child in &mut node.children {
        reassign_ids_recursively(child, used);
    }
}

fn find_node_in_slice<'a>(nodes: &'a [OpNode], id: &str) -> Option<&'a OpNode> {
    for n in nodes {
        if n.id == id {
            return Some(n);
        }
        if let Some(found) = find_node_in_slice(&n.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_mut_in_slice<'a>(nodes: &'a mut [OpNode], id: &str) -> Option<&'a mut OpNode> {
    for n in nodes {
        if n.id == id {
            return Some(n);
        }
        if let Some(found) = find_node_mut_in_slice(&mut n.children, id) {
            return Some(found);
        }
    }
    None
}

fn delete_node_in_slice(nodes: &mut Vec<OpNode>, id: &str) -> bool {
    if let Some(pos) = nodes.iter().position(|n| n.id == id) {
        nodes.remove(pos);
        return true;
    }
    for n in nodes {
        if delete_node_in_slice(&mut n.children, id) {
            return true;
        }
    }
    false
}

fn duplicate_node_in_slice(
    nodes: &mut Vec<OpNode>,
    id: &str,
    overlapping: bool,
    used: &mut HashSet<String>,
) -> Option<String> {
    if let Some(pos) = nodes.iter().position(|n| n.id == id) {
        let mut cloned = nodes[pos].clone();
        reassign_ids_recursively(&mut cloned, used);
        cloned.x = Some(cloned.x.unwrap_or(0.0) + 16.0);
        cloned.y = Some(cloned.y.unwrap_or(0.0) + 16.0);
        if let Some(ref mut name) = cloned.name {
            name.push_str(" Copy");
        }
        let new_id = cloned.id.clone();
        // In front of the original where layers overlap, after it in a flow.
        nodes.insert(if overlapping { pos } else { pos + 1 }, cloned);
        return Some(new_id);
    }
    for n in nodes {
        let free = matches!(n.layout, None | Some(OpLayout::None));
        if let Some(new_id) = duplicate_node_in_slice(&mut n.children, id, free, used) {
            return Some(new_id);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 2. Resolved Layout & Scene Flattening
// ---------------------------------------------------------------------------

/// Flattened, layout-resolved scene node in absolute page coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedOpNode {
    pub id: String,
    pub name: String,
    pub kind: OpNodeKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub fill_hex: Option<String>,
    pub stroke_hex: Option<String>,
    pub stroke_width: f32,
    pub opacity: f32,
    pub text: Option<String>,
    pub font_size: f32,
    pub font_weight: u16,
    pub path_d: Option<String>,
    pub depth: usize,
    pub visible: bool,
    pub locked: bool,
    /// Fills, effects, and text layout for drawing. Not part of the wire format.
    #[serde(skip)]
    pub style: Box<OpNodeStyle>,
}

/// Node boxes `[x, y, width, height]` in page coordinates, keyed by node id.
pub type OpRects = HashMap<String, [f32; 4]>;

/// Computes absolute bounding rectangles for every node on `page_idx`,
/// resolving `none`, `horizontal`, and `vertical` layouts, `gap`, `padding`,
/// `fit_content`, `fill_container`, and `$var` color tokens.
pub fn compute_scene_rects(doc: &OpDocument, page_idx: usize) -> Vec<ResolvedOpNode> {
    resolve_scene(doc, page_idx, &OpRects::new(), &mut estimate_width)
}

/// Like [`compute_scene_rects`], with boxes and glyph widths from a host that
/// has a real layout engine and fonts. An artboard with a box missing from
/// `rects` keeps the built-in layout.
pub fn resolve_scene(
    doc: &OpDocument,
    page_idx: usize,
    rects: &OpRects,
    measure: &mut MeasureText<'_>,
) -> Vec<ResolvedOpNode> {
    let mut nodes = layout_scene(doc, page_idx, rects);
    for node in &mut nodes {
        if let Some(text) = &mut node.style.text {
            text.layout(node.width, measure);
        }
    }
    nodes
}

fn layout_scene(doc: &OpDocument, page_idx: usize, rects: &OpRects) -> Vec<ResolvedOpNode> {
    let Some(page) = doc.pages.get(page_idx) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for root in &page.children {
        if place_subtree(doc, root, rects, 0, Inherited::ROOT, &mut out) {
            continue;
        }
        let (rw, rh) = resolve_node_size(root, None, None);
        let rx = root.x.unwrap_or(0.0);
        let ry = root.y.unwrap_or(0.0);
        layout_subtree(doc, root, rx, ry, rw, rh, 0, 1.0, true, false, &mut out);
    }
    paint_order(out)
}

/// Reorders a preorder list so later nodes cover earlier ones.
///
/// Siblings are listed front to back in the document, as in a layer panel: the
/// first child is on top. Parents still come before their children.
fn paint_order(nodes: Vec<ResolvedOpNode>) -> Vec<ResolvedOpNode> {
    fn emit(range: Range<usize>, depths: &[usize], order: &mut Vec<usize>) {
        let Some(&top) = depths.get(range.start).filter(|_| !range.is_empty()) else {
            return;
        };
        let mut end = range.end;
        for at in range.clone().rev().filter(|at| depths[*at] == top) {
            order.push(at);
            emit(at + 1..end, depths, order);
            end = at;
        }
    }
    let depths: Vec<usize> = nodes.iter().map(|node| node.depth).collect();
    let mut order = Vec::with_capacity(nodes.len());
    emit(0..nodes.len(), &depths, &mut order);
    let mut slots: Vec<Option<ResolvedOpNode>> = nodes.into_iter().map(Some).collect();
    order.into_iter().filter_map(|at| slots[at].take()).collect()
}

/// Natural text size, or the size once wrapped to `wrap_width`.
fn estimate_text_size(node: &OpNode, wrap_width: Option<f32>) -> (f32, f32) {
    let mut style = text::resolve_text(&OpDocument::default(), node);
    style.wrap &= wrap_width.is_some();
    style.layout(wrap_width.unwrap_or(0.0), &mut estimate_width);
    let width = style.lines.iter().map(|line| line.width).fold(style.size * 0.6, f32::max);
    (width, style.lines.len().max(1) as f32 * style.line_advance())
}

fn is_wide_char(ch: char) -> bool {
    let code = ch as u32;
    (0x2E80..=0x9FFF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFF00..=0xFFEF).contains(&code)
}

fn measure_intrinsic_size(node: &OpNode) -> (f32, f32) {
    match node.node_type {
        OpNodeKind::Text => estimate_text_size(node, None),
        OpNodeKind::Line => (100.0, 2.0),
        OpNodeKind::IconFont => (24.0, 24.0),
        OpNodeKind::Other(ref s) if s == "text_input" => (200.0, 32.0),
        _ if node.children.is_empty() => (100.0, 40.0),
        _ => {
            let [pt, pr, pb, pl] = node.padding.map(|p| p.to_trbl()).unwrap_or([0.0; 4]);
            let gap = node.gap.unwrap_or(0.0);
            let layout = node.layout.unwrap_or(OpLayout::None);
            let visible_children: Vec<&OpNode> =
                node.children.iter().filter(|c| c.visible).collect();
            if visible_children.is_empty() {
                return (pl + pr, pt + pb);
            }
            match layout {
                OpLayout::Horizontal => {
                    let mut total_w = 0.0_f32;
                    let mut max_h = 0.0_f32;
                    for (idx, child) in visible_children.iter().enumerate() {
                        let (cw, ch) = resolve_node_size(child, None, None);
                        total_w += cw;
                        if idx > 0 {
                            total_w += gap;
                        }
                        max_h = max_h.max(ch);
                    }
                    (total_w + pl + pr, max_h + pt + pb)
                }
                OpLayout::Vertical => {
                    let mut max_w = 0.0_f32;
                    let mut total_h = 0.0_f32;
                    for (idx, child) in visible_children.iter().enumerate() {
                        let (cw, ch) = resolve_node_size(child, None, None);
                        max_w = max_w.max(cw);
                        total_h += ch;
                        if idx > 0 {
                            total_h += gap;
                        }
                    }
                    (max_w + pl + pr, total_h + pt + pb)
                }
                OpLayout::None => {
                    let mut max_x = 0.0_f32;
                    let mut max_y = 0.0_f32;
                    for child in &visible_children {
                        let (cw, ch) = resolve_node_size(child, None, None);
                        max_x = max_x.max(child.x.unwrap_or(0.0) + cw);
                        max_y = max_y.max(child.y.unwrap_or(0.0) + ch);
                    }
                    (max_x + pl + pr, max_y + pt + pb)
                }
            }
        }
    }
}

fn resolve_node_size(node: &OpNode, avail_w: Option<f32>, avail_h: Option<f32>) -> (f32, f32) {
    if let Some((x2, y2)) = line_end(node) {
        return (x2.abs(), y2.abs());
    }
    // A node sized to its content is laid out once, at its natural width.
    let w = match node.width {
        Some(OpSize::Fixed(v)) => Some(v),
        Some(OpSize::FillContainer(hint)) => avail_w.or(hint),
        Some(OpSize::FitContent) | None => None,
    };
    let fixed_h = match node.height {
        Some(OpSize::Fixed(v)) => Some(v),
        Some(OpSize::FillContainer(hint)) => avail_h.or(hint),
        Some(OpSize::FitContent) | None => None,
    };
    let (w, h) = match (w, fixed_h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, content_height(node, w)),
        (None, fixed_h) => {
            let (w, h) = measure_intrinsic_size(node);
            (w, fixed_h.unwrap_or(h))
        }
    };
    (w.max(0.0), h.max(0.0))
}

/// Height of a node's content once its width is known, so wrapped text counts.
fn content_height(node: &OpNode, width: f32) -> f32 {
    if node.node_type == OpNodeKind::Text {
        return estimate_text_size(node, Some(width)).1;
    }
    let children: Vec<&OpNode> = node.children.iter().filter(|child| child.visible).collect();
    if children.is_empty() {
        return measure_intrinsic_size(node).1;
    }
    let [pt, pr, pb, pl] = node.padding.map(|p| p.to_trbl()).unwrap_or([0.0; 4]);
    let gaps = node.gap.unwrap_or(0.0) * (children.len() - 1) as f32;
    let inner = (width - pl - pr).max(0.0);
    let height = |child: &OpNode, room: f32| resolve_node_size(child, Some(room), None).1;
    let content = match node.layout.unwrap_or(OpLayout::None) {
        OpLayout::Vertical => gaps + children.iter().map(|child| height(child, inner)).sum::<f32>(),
        OpLayout::Horizontal => {
            let fills = |child: &&&OpNode| matches!(child.width, Some(OpSize::FillContainer(_)));
            let taken: f32 = children
                .iter()
                .filter(|child| !fills(child))
                .map(|child| resolve_node_size(child, None, None).0)
                .sum();
            let count = children.iter().filter(fills).count().max(1);
            let share = ((inner - gaps - taken) / count as f32).max(0.0);
            children.iter().map(|child| height(child, share)).fold(0.0, f32::max)
        }
        OpLayout::None => children
            .iter()
            .map(|child| child.y.unwrap_or(0.0) + height(child, inner))
            .fold(0.0, f32::max),
    };
    content + pt + pb
}

/// Where a line ends, relative to its start.
fn line_end(node: &OpNode) -> Option<(f32, f32)> {
    let end = |key: &str| node.extra.get(key).and_then(Value::as_f64).map(|v| v as f32);
    let (x2, y2) = (end("x2"), end("y2"));
    (node.node_type == OpNodeKind::Line && (x2.is_some() || y2.is_some()))
        .then(|| (x2.unwrap_or(0.0), y2.unwrap_or(0.0)))
}

/// State a node passes on to its descendants.
#[derive(Clone, Copy)]
struct Inherited {
    opacity: f32,
    visible: bool,
    locked: bool,
}

impl Inherited {
    const ROOT: Self = Self {
        opacity: 1.0,
        visible: true,
        locked: false,
    };

    fn enter(self, node: &OpNode) -> Self {
        Self {
            opacity: (self.opacity * node.opacity).clamp(0.0, 1.0),
            visible: self.visible && node.visible,
            locked: self.locked || node.locked,
        }
    }
}

/// Builds a node whose box is already known; `inherited` includes the node.
fn resolved_node(
    doc: &OpDocument,
    node: &OpNode,
    [mut x, mut y, mut width, mut height]: [f32; 4],
    depth: usize,
    inherited: Inherited,
) -> ResolvedOpNode {
    let mut style = style::resolve_style(doc, node, depth);
    // Layout engines give a line no size of its own.
    if let Some((x2, y2)) = line_end(node) {
        (x, width) = (x + x2.min(0.0), x2.abs());
        (y, height) = (y + y2.min(0.0), y2.abs());
        style.flip_x ^= (x2 < 0.0) != (y2 < 0.0);
    } else if node.node_type == OpNodeKind::Line {
        (width, height) = resolve_node_size(node, Some(width), Some(height));
    }
    let fill_hex = node
        .fill
        .iter()
        .find_map(OpFill::primary_color)
        .map(|raw| doc.resolve_color(raw));

    let (stroke_hex, stroke_width) = match &node.stroke {
        Some(stroke) => {
            let color = stroke.primary_color().map(|raw| doc.resolve_color(raw));
            (color, stroke.thickness.max())
        }
        None => (None, 0.0),
    };

    let text = node.content.clone().or_else(|| {
        node.extra
            .get("value")
            .and_then(Value::as_str)
            .map(ToString::to_string)
    });

    ResolvedOpNode {
        id: node.id.clone(),
        name: node.display_name().to_string(),
        kind: node.node_type.clone(),
        x,
        y,
        width,
        height,
        corner_radius: node.corner_radius.map(|c| c.primary()).unwrap_or(0.0),
        fill_hex,
        stroke_hex,
        stroke_width,
        opacity: inherited.opacity,
        text,
        font_size: node.font_size.unwrap_or(14.0),
        font_weight: node.font_weight.unwrap_or(400),
        path_d: node.d.clone(),
        depth,
        visible: inherited.visible,
        locked: inherited.locked,
        style: Box::new(style),
    }
}

/// Places a subtree at the boxes a host computed. Leaves `out` as it was and
/// returns false when one is missing.
fn place_subtree(
    doc: &OpDocument,
    node: &OpNode,
    rects: &OpRects,
    depth: usize,
    inherited: Inherited,
    out: &mut Vec<ResolvedOpNode>,
) -> bool {
    let start = out.len();
    let Some(bounds) = rects.get(&node.id) else {
        return false;
    };
    let inherited = inherited.enter(node);
    out.push(resolved_node(doc, node, *bounds, depth, inherited));
    let placed = node
        .children
        .iter()
        .all(|child| place_subtree(doc, child, rects, depth + 1, inherited, out));
    if !placed {
        out.truncate(start);
    }
    placed
}

#[allow(clippy::too_many_arguments)]
fn layout_subtree(
    doc: &OpDocument,
    node: &OpNode,
    abs_x: f32,
    abs_y: f32,
    width: f32,
    height: f32,
    depth: usize,
    parent_opacity: f32,
    parent_visible: bool,
    parent_locked: bool,
    out: &mut Vec<ResolvedOpNode>,
) {
    let inherited = Inherited {
        opacity: parent_opacity,
        visible: parent_visible,
        locked: parent_locked,
    }
    .enter(node);
    let Inherited {
        opacity: effective_opacity,
        visible: effective_visible,
        locked: effective_locked,
    } = inherited;
    let bounds = [abs_x, abs_y, width, height];
    out.push(resolved_node(doc, node, bounds, depth, inherited));

    if node.children.is_empty() {
        return;
    }

    let [pt, pr, pb, pl] = node.padding.map(|p| p.to_trbl()).unwrap_or([0.0; 4]);
    let inner_x = abs_x + pl;
    let inner_y = abs_y + pt;
    let inner_w = (width - pl - pr).max(0.0);
    let inner_h = (height - pt - pb).max(0.0);
    let gap = node.gap.unwrap_or(0.0);
    let layout = node.layout.unwrap_or(OpLayout::None);

    match layout {
        OpLayout::None => {
            for child in &node.children {
                let (cw, ch) = resolve_node_size(child, Some(inner_w), Some(inner_h));
                let cx = abs_x + child.x.unwrap_or(0.0);
                let cy = abs_y + child.y.unwrap_or(0.0);
                layout_subtree(
                    doc,
                    child,
                    cx,
                    cy,
                    cw,
                    ch,
                    depth + 1,
                    effective_opacity,
                    effective_visible,
                    effective_locked,
                    out,
                );
            }
        }
        OpLayout::Horizontal => {
            let mut fixed_sum = 0.0_f32;
            let mut fill_count = 0usize;
            let mut visible_count = 0usize;
            let mut base_sizes = Vec::with_capacity(node.children.len());

            for child in &node.children {
                let is_fill_w = matches!(child.width, Some(OpSize::FillContainer(_)));
                let (iw, ih) = resolve_node_size(child, None, Some(inner_h));
                if child.visible {
                    visible_count += 1;
                    if is_fill_w {
                        fill_count += 1;
                    } else {
                        fixed_sum += iw;
                    }
                }
                base_sizes.push((is_fill_w, iw, ih));
            }

            let total_gaps = gap * visible_count.saturating_sub(1) as f32;
            let remaining = (inner_w - fixed_sum - total_gaps).max(0.0);
            let fill_share = if fill_count > 0 {
                remaining / fill_count as f32
            } else {
                0.0
            };

            let mut resolved_dims: Vec<(f32, f32)> = Vec::with_capacity(node.children.len());
            let mut used_main = 0.0_f32;
            for (child, (is_fill_w, iw, ih)) in node.children.iter().zip(base_sizes) {
                let cw = if is_fill_w {
                    if fill_share > 0.0 {
                        fill_share
                    } else if let Some(OpSize::FillContainer(Some(hint))) = child.width {
                        hint
                    } else {
                        0.0
                    }
                } else {
                    iw
                };
                let ch = match child.height {
                    Some(OpSize::FillContainer(_)) => inner_h,
                    // Its text may wrap now that the width is known.
                    _ if is_fill_w => resolve_node_size(child, Some(cw), None).1,
                    _ => ih,
                };
                if child.visible {
                    used_main += cw;
                }
                resolved_dims.push((cw, ch));
            }

            let free_space = (inner_w - used_main - total_gaps).max(0.0);
            let justify = node.justify_content.as_deref().unwrap_or("start");
            let align = node.align_items.as_deref().unwrap_or("start");

            let (start_offset, extra_gap) = match justify {
                "center" => (free_space * 0.5, 0.0),
                "end" | "flex_end" | "flex-end" => (free_space, 0.0),
                "space_between" | "space-between" if visible_count > 1 => {
                    (0.0, free_space / (visible_count - 1) as f32)
                }
                "space_around" | "space-around" if visible_count > 0 => {
                    let per = free_space / visible_count as f32;
                    (per * 0.5, per)
                }
                _ => (0.0, 0.0),
            };

            let mut cursor_x = inner_x + start_offset;
            for (child, (cw, ch)) in node.children.iter().zip(resolved_dims) {
                let cy = match align {
                    "center" => inner_y + (inner_h - ch) * 0.5,
                    "end" | "flex_end" | "flex-end" => inner_y + (inner_h - ch),
                    _ => inner_y,
                };
                let cx = cursor_x;
                if child.visible {
                    cursor_x += cw + gap + extra_gap;
                }
                layout_subtree(
                    doc,
                    child,
                    cx,
                    cy,
                    cw,
                    ch,
                    depth + 1,
                    effective_opacity,
                    effective_visible,
                    effective_locked,
                    out,
                );
            }
        }
        OpLayout::Vertical => {
            let mut fixed_sum = 0.0_f32;
            let mut fill_count = 0usize;
            let mut visible_count = 0usize;
            let mut base_sizes = Vec::with_capacity(node.children.len());

            for child in &node.children {
                let is_fill_h = matches!(child.height, Some(OpSize::FillContainer(_)));
                let (iw, ih) = resolve_node_size(child, Some(inner_w), None);
                if child.visible {
                    visible_count += 1;
                    if is_fill_h {
                        fill_count += 1;
                    } else {
                        fixed_sum += ih;
                    }
                }
                base_sizes.push((is_fill_h, iw, ih));
            }

            let total_gaps = gap * visible_count.saturating_sub(1) as f32;
            let remaining = (inner_h - fixed_sum - total_gaps).max(0.0);
            let fill_share = if fill_count > 0 {
                remaining / fill_count as f32
            } else {
                0.0
            };

            let mut resolved_dims: Vec<(f32, f32)> = Vec::with_capacity(node.children.len());
            let mut used_main = 0.0_f32;
            for (child, (is_fill_h, iw, ih)) in node.children.iter().zip(base_sizes) {
                let cw = match child.width {
                    Some(OpSize::FillContainer(_)) => inner_w,
                    _ => iw,
                };
                let ch = if is_fill_h {
                    if fill_share > 0.0 {
                        fill_share
                    } else if let Some(OpSize::FillContainer(Some(hint))) = child.height {
                        hint
                    } else {
                        0.0
                    }
                } else {
                    ih
                };
                if child.visible {
                    used_main += ch;
                }
                resolved_dims.push((cw, ch));
            }

            let free_space = (inner_h - used_main - total_gaps).max(0.0);
            let justify = node.justify_content.as_deref().unwrap_or("start");
            let align = node.align_items.as_deref().unwrap_or("start");

            let (start_offset, extra_gap) = match justify {
                "center" => (free_space * 0.5, 0.0),
                "end" | "flex_end" | "flex-end" => (free_space, 0.0),
                "space_between" | "space-between" if visible_count > 1 => {
                    (0.0, free_space / (visible_count - 1) as f32)
                }
                "space_around" | "space-around" if visible_count > 0 => {
                    let per = free_space / visible_count as f32;
                    (per * 0.5, per)
                }
                _ => (0.0, 0.0),
            };

            let mut cursor_y = inner_y + start_offset;
            for (child, (cw, ch)) in node.children.iter().zip(resolved_dims) {
                let cx = match align {
                    "center" => inner_x + (inner_w - cw) * 0.5,
                    "end" | "flex_end" | "flex-end" => inner_x + (inner_w - cw),
                    _ => inner_x,
                };
                let cy = cursor_y;
                if child.visible {
                    cursor_y += ch + gap + extra_gap;
                }
                layout_subtree(
                    doc,
                    child,
                    cx,
                    cy,
                    cw,
                    ch,
                    depth + 1,
                    effective_opacity,
                    effective_visible,
                    effective_locked,
                    out,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Exporters & Design-to-Code
// ---------------------------------------------------------------------------

/// Renders one page to a self-contained SVG string.
pub fn render_op_to_svg(doc: &OpDocument, page_idx: usize) -> String {
    svg::render(&compute_scene_rects(doc, page_idx))
}

/// Renders nodes a host already resolved with [`resolve_scene`].
pub fn render_scene_to_svg(nodes: &[ResolvedOpNode]) -> String {
    svg::render(nodes)
}

/// Target framework/format for Design-to-Code generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpCodeTarget {
    HtmlTailwind,
    ReactJsx,
    CssVariables,
    ArkTs,
}

impl OpCodeTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HtmlTailwind => "html",
            Self::ReactJsx => "react",
            Self::CssVariables => "css",
            Self::ArkTs => "arkts",
        }
    }

    pub fn from_str_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "html" | "html-tailwind" | "html_tailwind" | "tailwind" => Some(Self::HtmlTailwind),
            "react" | "jsx" | "tsx" | "react-jsx" | "react_jsx" => Some(Self::ReactJsx),
            "css" | "css-vars" | "css-variables" | "css_variables" | "tokens" => {
                Some(Self::CssVariables)
            }
            "arkts" | "ark-ts" | "ark_ts" | "harmony" | "ohos" => Some(Self::ArkTs),
            _ => None,
        }
    }
}

/// Generates clean, structured source code for `page_idx` in the requested `OpCodeTarget`.
pub fn export_op_code(doc: &OpDocument, page_idx: usize, target: OpCodeTarget) -> String {
    let Some(page) = doc.pages.get(page_idx) else {
        return String::new();
    };
    match target {
        OpCodeTarget::HtmlTailwind => export_html_tailwind(doc, page),
        OpCodeTarget::ReactJsx => export_react_jsx(doc, page),
        OpCodeTarget::CssVariables => export_css_variables(doc, page_idx),
        OpCodeTarget::ArkTs => export_arkts(doc, page),
    }
}

fn export_html_tailwind(doc: &OpDocument, page: &OpPage) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "<!-- OpenPencil Export: {} / {} -->", doc.name, page.name);
    let _ = writeln!(out, "<div class=\"relative w-full min-h-screen\">");
    for child in &page.children {
        write_html_node(doc, child, 1, false, &mut out);
    }
    out.push_str("</div>\n");
    out
}

fn export_react_jsx(doc: &OpDocument, page: &OpPage) -> String {
    let comp_name = to_pascal_ident(if page.name.trim().is_empty() {
        &doc.name
    } else {
        &page.name
    });
    let mut out = String::new();
    out.push_str("import React from \"react\";\n\n");
    let _ = writeln!(out, "export function {comp_name}() {{");
    out.push_str("  return (\n");
    out.push_str("    <div className=\"relative w-full min-h-screen\">\n");
    for child in &page.children {
        write_html_node(doc, child, 3, true, &mut out);
    }
    out.push_str("    </div>\n");
    out.push_str("  );\n");
    out.push_str("}\n");
    out
}

fn build_tailwind_classes(doc: &OpDocument, node: &OpNode) -> String {
    let mut cls = Vec::new();
    match node.layout.unwrap_or(OpLayout::None) {
        OpLayout::Horizontal => cls.push("flex flex-row".to_string()),
        OpLayout::Vertical => cls.push("flex flex-col".to_string()),
        OpLayout::None => {
            if !node.children.is_empty() {
                cls.push("relative".to_string());
            }
        }
    }
    if let Some(gap) = node.gap {
        if gap > 0.0 {
            cls.push(format!("gap-[{}px]", fmt_f32(gap)));
        }
    }
    if let Some(pad) = node.padding {
        let [t, r, b, l] = pad.to_trbl();
        if (t - r).abs() < 0.01 && (r - b).abs() < 0.01 && (b - l).abs() < 0.01 {
            if t > 0.0 {
                cls.push(format!("p-[{}px]", fmt_f32(t)));
            }
        } else {
            cls.push(format!(
                "pt-[{}px] pr-[{}px] pb-[{}px] pl-[{}px]",
                fmt_f32(t),
                fmt_f32(r),
                fmt_f32(b),
                fmt_f32(l)
            ));
        }
    }
    if let Some(jc) = node.justify_content.as_deref() {
        match jc {
            "center" => cls.push("justify-center".to_string()),
            "space_between" | "space-between" => cls.push("justify-between".to_string()),
            "end" | "flex_end" | "flex-end" => cls.push("justify-end".to_string()),
            _ => {}
        }
    }
    if let Some(ai) = node.align_items.as_deref() {
        match ai {
            "center" => cls.push("items-center".to_string()),
            "end" | "flex_end" | "flex-end" => cls.push("items-end".to_string()),
            _ => {}
        }
    }
    match node.width {
        Some(OpSize::Fixed(w)) => cls.push(format!("w-[{}px]", fmt_f32(w))),
        Some(OpSize::FillContainer(_)) => cls.push("w-full flex-1".to_string()),
        Some(OpSize::FitContent) => cls.push("w-fit".to_string()),
        None => {}
    }
    match node.height {
        Some(OpSize::Fixed(h)) => cls.push(format!("h-[{}px]", fmt_f32(h))),
        Some(OpSize::FillContainer(_)) => cls.push("h-full".to_string()),
        Some(OpSize::FitContent) => cls.push("h-fit".to_string()),
        None => {}
    }
    if node.node_type == OpNodeKind::Ellipse {
        cls.push("rounded-full".to_string());
    } else if let Some(cr) = node.corner_radius {
        let r = cr.primary();
        if r > 0.0 {
            cls.push(format!("rounded-[{}px]", fmt_f32(r)));
        }
    }
    if let Some(raw_fill) = node.fill.iter().find_map(OpFill::primary_color) {
        let color = doc.resolve_color(raw_fill);
        if node.node_type == OpNodeKind::Text {
            cls.push(format!("text-[{color}]"));
        } else {
            cls.push(format!("bg-[{color}]"));
        }
    }
    if let Some(stroke) = &node.stroke {
        if let Some(raw_sc) = stroke.primary_color() {
            let sc = doc.resolve_color(raw_sc);
            cls.push(format!("border border-[{sc}]"));
        }
    }
    if node.node_type == OpNodeKind::Text {
        if let Some(fs) = node.font_size {
            cls.push(format!("text-[{}px]", fmt_f32(fs)));
        }
        if let Some(fw) = node.font_weight {
            match fw {
                700.. => cls.push("font-bold".to_string()),
                600..=699 => cls.push("font-semibold".to_string()),
                500..=599 => cls.push("font-medium".to_string()),
                _ => {}
            }
        }
    }
    if (node.opacity - 1.0).abs() > 0.001 {
        cls.push(format!("opacity-[{}]", fmt_f32(node.opacity)));
    }
    cls.join(" ")
}

fn write_html_node(
    doc: &OpDocument,
    node: &OpNode,
    indent: usize,
    is_jsx: bool,
    out: &mut String,
) {
    if !node.visible {
        return;
    }
    let pad = "  ".repeat(indent);
    let attr = if is_jsx { "className" } else { "class" };
    let classes = build_tailwind_classes(doc, node);
    let class_part = if classes.is_empty() {
        String::new()
    } else {
        format!(" {attr}=\"{classes}\"")
    };

    match &node.node_type {
        OpNodeKind::Text => {
            let content = xml_escape(node.content.as_deref().unwrap_or(""));
            let _ = writeln!(out, "{pad}<span data-op-id=\"{}\"{class_part}>{content}</span>", xml_escape(&node.id));
        }
        OpNodeKind::Path => {
            let d = xml_escape(node.d.as_deref().unwrap_or(""));
            let stroke = node
                .stroke
                .as_ref()
                .and_then(OpStroke::primary_color)
                .map(|c| doc.resolve_color(c))
                .unwrap_or_else(|| "currentColor".to_string());
            let _ = writeln!(
                out,
                "{pad}<svg data-op-id=\"{}\"{class_part}><path d=\"{d}\" stroke=\"{}\" fill=\"none\" /></svg>",
                xml_escape(&node.id),
                xml_escape(&stroke),
            );
        }
        OpNodeKind::Other(kind) if kind == "text_input" => {
            let val = xml_escape(
                node.extra
                    .get("value")
                    .and_then(Value::as_str)
                    .or(node.content.as_deref())
                    .unwrap_or(""),
            );
            let _ = writeln!(
                out,
                "{pad}<input data-op-id=\"{}\" type=\"text\" defaultValue=\"{val}\"{class_part} />",
                xml_escape(&node.id),
            );
        }
        _ => {
            if node.children.is_empty() {
                let _ = writeln!(
                    out,
                    "{pad}<div data-op-id=\"{}\"{class_part} />",
                    xml_escape(&node.id),
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pad}<div data-op-id=\"{}\"{class_part}>",
                    xml_escape(&node.id),
                );
                for child in &node.children {
                    write_html_node(doc, child, indent + 1, is_jsx, out);
                }
                let _ = writeln!(out, "{pad}</div>");
            }
        }
    }
}

fn export_css_variables(doc: &OpDocument, page_idx: usize) -> String {
    let mut out = String::new();
    out.push_str(":root {\n");
    for (name, var) in &doc.variables {
        let css_name = sanitize_css_ident(name);
        let value_str = match &var.value {
            Value::String(s) => s.clone(),
            Value::Number(n) => {
                let formatted = n
                    .as_f64()
                    .map(|v| fmt_f32(v as f32))
                    .unwrap_or_else(|| n.to_string());
                if var.var_type == "number" {
                    format!("{formatted}px")
                } else {
                    formatted
                }
            }
            other => other.to_string(),
        };
        let _ = writeln!(out, "  --op-{css_name}: {value_str};");
    }
    out.push_str("}\n\n");

    let rects = compute_scene_rects(doc, page_idx);
    for r in rects.iter().filter(|r| r.visible) {
        let cls = sanitize_css_ident(&r.id);
        let _ = writeln!(out, ".op-{cls} {{");
        let _ = writeln!(out, "  width: {}px;", fmt_f32(r.width));
        let _ = writeln!(out, "  height: {}px;", fmt_f32(r.height));
        if let Some(fill) = &r.fill_hex {
            if r.kind == OpNodeKind::Text {
                let _ = writeln!(out, "  color: {fill};");
            } else {
                let _ = writeln!(out, "  background-color: {fill};");
            }
        }
        if let Some(sc) = &r.stroke_hex {
            let _ = writeln!(out, "  border: {}px solid {sc};", fmt_f32(r.stroke_width));
        }
        if r.corner_radius > 0.0 {
            let _ = writeln!(out, "  border-radius: {}px;", fmt_f32(r.corner_radius));
        }
        if r.kind == OpNodeKind::Text {
            let _ = writeln!(out, "  font-size: {}px;", fmt_f32(r.font_size));
            let _ = writeln!(out, "  font-weight: {};", r.font_weight);
        }
        if (r.opacity - 1.0).abs() > 0.001 {
            let _ = writeln!(out, "  opacity: {};", fmt_f32(r.opacity));
        }
        out.push_str("}\n");
    }
    out
}

fn export_arkts(doc: &OpDocument, page: &OpPage) -> String {
    let struct_name = to_pascal_ident(if page.name.trim().is_empty() {
        &doc.name
    } else {
        &page.name
    });
    let mut out = String::new();
    out.push_str("@Component\n");
    let _ = writeln!(out, "export struct {struct_name} {{");
    out.push_str("  build() {\n");
    out.push_str("    Column() {\n");
    for child in &page.children {
        write_arkts_node(doc, child, 3, &mut out);
    }
    out.push_str("    }\n");
    out.push_str("    .width('100%')\n");
    out.push_str("    .height('100%')\n");
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

fn write_arkts_node(doc: &OpDocument, node: &OpNode, indent: usize, out: &mut String) {
    if !node.visible {
        return;
    }
    let pad = "  ".repeat(indent);
    match &node.node_type {
        OpNodeKind::Text => {
            let content = node
                .content
                .as_deref()
                .unwrap_or("")
                .replace('\\', "\\\\")
                .replace('\'', "\\'");
            let _ = writeln!(out, "{pad}Text('{content}')");
            if let Some(fs) = node.font_size {
                let _ = writeln!(out, "{pad}  .fontSize({})", fmt_f32(fs));
            }
            if let Some(fw) = node.font_weight {
                if fw >= 600 {
                    let _ = writeln!(out, "{pad}  .fontWeight(FontWeight.Bold)");
                } else if fw >= 500 {
                    let _ = writeln!(out, "{pad}  .fontWeight(FontWeight.Medium)");
                }
            }
            if let Some(raw_fill) = node.fill.iter().find_map(OpFill::primary_color) {
                let color = doc.resolve_color(raw_fill);
                let _ = writeln!(out, "{pad}  .fontColor('{color}')");
            }
        }
        _ => {
            let container = match node.layout.unwrap_or(OpLayout::None) {
                OpLayout::Horizontal => {
                    if let Some(gap) = node.gap {
                        format!("Row({{ space: {} }})", fmt_f32(gap))
                    } else {
                        "Row()".to_string()
                    }
                }
                OpLayout::Vertical => {
                    if let Some(gap) = node.gap {
                        format!("Column({{ space: {} }})", fmt_f32(gap))
                    } else {
                        "Column()".to_string()
                    }
                }
                OpLayout::None => "Stack()".to_string(),
            };
            if node.children.is_empty() {
                let _ = writeln!(out, "{pad}{container} {{}}");
            } else {
                let _ = writeln!(out, "{pad}{container} {{");
                for child in &node.children {
                    write_arkts_node(doc, child, indent + 1, out);
                }
                let _ = writeln!(out, "{pad}}}");
            }
            match node.width {
                Some(OpSize::Fixed(w)) => {
                    let _ = writeln!(out, "{pad}  .width({})", fmt_f32(w));
                }
                Some(OpSize::FillContainer(_)) => {
                    let _ = writeln!(out, "{pad}  .width('100%')");
                }
                _ => {}
            }
            match node.height {
                Some(OpSize::Fixed(h)) => {
                    let _ = writeln!(out, "{pad}  .height({})", fmt_f32(h));
                }
                Some(OpSize::FillContainer(_)) => {
                    let _ = writeln!(out, "{pad}  .height('100%')");
                }
                _ => {}
            }
            if let Some(pad_spec) = node.padding {
                let [t, r, b, l] = pad_spec.to_trbl();
                let _ = writeln!(
                    out,
                    "{pad}  .padding({{ top: {}, right: {}, bottom: {}, left: {} }})",
                    fmt_f32(t),
                    fmt_f32(r),
                    fmt_f32(b),
                    fmt_f32(l)
                );
            }
            if let Some(raw_fill) = node.fill.iter().find_map(OpFill::primary_color) {
                let color = doc.resolve_color(raw_fill);
                let _ = writeln!(out, "{pad}  .backgroundColor('{color}')");
            }
            if node.node_type == OpNodeKind::Ellipse {
                let _ = writeln!(out, "{pad}  .borderRadius(9999)");
            } else if let Some(cr) = node.corner_radius {
                let r = cr.primary();
                if r > 0.0 {
                    let _ = writeln!(out, "{pad}  .borderRadius({})", fmt_f32(r));
                }
            }
            if let Some(stroke) = &node.stroke {
                if let Some(raw_sc) = stroke.primary_color() {
                    let sc = doc.resolve_color(raw_sc);
                    let _ = writeln!(
                        out,
                        "{pad}  .border({{ width: {}, color: '{sc}' }})",
                        fmt_f32(stroke.thickness.max())
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 5. Design Lint
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpLintSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpLintIssue {
    pub rule: String,
    pub severity: OpLintSeverity,
    pub node_id: String,
    pub message: String,
}

/// Runs automated design quality & accessibility lint checks on `page_idx`:
/// - WCAG AA contrast ratio on text over parent fill (`contrast-aa`)
/// - Tiny touch targets `< 24px` (`touch-target-size`)
/// - Unnamed nodes (`unnamed-node`) & duplicate/empty node IDs (`duplicate-node-id`)
/// - Off-canvas negative coordinates (`off-canvas-coords`)
/// - Hardcoded colors matching a defined design variable (`hardcoded-color-token`)
/// - Empty text nodes (`empty-text`)
pub fn lint_op_document(doc: &OpDocument, page_idx: usize) -> Vec<OpLintIssue> {
    let Some(page) = doc.pages.get(page_idx) else {
        return Vec::new();
    };
    let rects = compute_scene_rects(doc, page_idx);

    // Map normalized hex -> variable name for hardcoded-color-token detection.
    let mut color_tokens: HashMap<String, String> = HashMap::new();
    for (name, var) in &doc.variables {
        if var.var_type == "color" {
            if let Some(hex) = extract_string_from_var_value(&var.value) {
                if let Some(norm) = normalize_hex_color(hex) {
                    color_tokens.entry(norm).or_insert_with(|| name.clone());
                }
            }
        }
    }

    let mut seen_ids = HashSet::new();
    let mut issues = Vec::new();
    let mut rect_cursor = 0usize;

    for node in &page.children {
        lint_node_recursive(
            doc,
            node,
            "#FFFFFF",
            &rects,
            &mut rect_cursor,
            &color_tokens,
            &mut seen_ids,
            &mut issues,
        );
    }

    issues
}

#[allow(clippy::too_many_arguments)]
fn lint_node_recursive(
    doc: &OpDocument,
    node: &OpNode,
    inherited_bg: &str,
    rects: &[ResolvedOpNode],
    rect_cursor: &mut usize,
    color_tokens: &HashMap<String, String>,
    seen_ids: &mut HashSet<String>,
    issues: &mut Vec<OpLintIssue>,
) {
    let resolved = rects.get(*rect_cursor);
    *rect_cursor += 1;

    // 1. Duplicate / empty node ID check
    if node.id.trim().is_empty() {
        issues.push(OpLintIssue {
            rule: "duplicate-node-id".to_string(),
            severity: OpLintSeverity::Error,
            node_id: node.id.clone(),
            message: "Node has an empty ID".to_string(),
        });
    } else if !seen_ids.insert(node.id.clone()) {
        issues.push(OpLintIssue {
            rule: "duplicate-node-id".to_string(),
            severity: OpLintSeverity::Error,
            node_id: node.id.clone(),
            message: format!("Duplicate node ID '{}' found on page", node.id),
        });
    }

    // 2. Unnamed node check
    if node.name.as_deref().map(str::trim).unwrap_or("").is_empty() {
        issues.push(OpLintIssue {
            rule: "unnamed-node".to_string(),
            severity: OpLintSeverity::Info,
            node_id: node.id.clone(),
            message: format!("Node '{}' ({}) has no descriptive name", node.id, node.node_type.as_str()),
        });
    }

    // 3. Off-canvas negative coordinates check
    let raw_neg = node.x.is_some_and(|x| x < 0.0) || node.y.is_some_and(|y| y < 0.0);
    let resolved_neg = resolved.is_some_and(|r| r.x < 0.0 || r.y < 0.0);
    if raw_neg || resolved_neg {
        let (rx, ry) = resolved
            .map(|r| (r.x, r.y))
            .unwrap_or((node.x.unwrap_or(0.0), node.y.unwrap_or(0.0)));
        issues.push(OpLintIssue {
            rule: "off-canvas-coords".to_string(),
            severity: OpLintSeverity::Warning,
            node_id: node.id.clone(),
            message: format!(
                "Node '{}' has off-canvas negative coordinates ({}, {})",
                node.id,
                fmt_f32(rx),
                fmt_f32(ry)
            ),
        });
    }

    // 4. Tiny touch target check (< 24px on interactive/button-like frames)
    if node.visible && is_interactive_target(node) {
        if let Some(r) = resolved {
            if r.width < 24.0 || r.height < 24.0 {
                issues.push(OpLintIssue {
                    rule: "touch-target-size".to_string(),
                    severity: OpLintSeverity::Warning,
                    node_id: node.id.clone(),
                    message: format!(
                        "Interactive target '{}' is {}x{}px (recommended >= 24x24px)",
                        node.display_name(),
                        fmt_f32(r.width),
                        fmt_f32(r.height)
                    ),
                });
            }
        }
    }

    // 5. Hardcoded colors matching defined variables
    if !color_tokens.is_empty() {
        for raw_color in node.fill.iter().filter_map(OpFill::primary_color) {
            if extract_var_name(raw_color).is_none() {
                if let Some(norm) = normalize_hex_color(raw_color) {
                    if let Some(var_name) = color_tokens.get(&norm) {
                        issues.push(OpLintIssue {
                            rule: "hardcoded-color-token".to_string(),
                            severity: OpLintSeverity::Info,
                            node_id: node.id.clone(),
                            message: format!(
                                "Hardcoded fill color '{}' matches design variable '${}'",
                                raw_color, var_name
                            ),
                        });
                    }
                }
            }
        }
        if let Some(stroke) = &node.stroke {
            if let Some(raw_sc) = stroke.primary_color() {
                if extract_var_name(raw_sc).is_none() {
                    if let Some(norm) = normalize_hex_color(raw_sc) {
                        if let Some(var_name) = color_tokens.get(&norm) {
                            issues.push(OpLintIssue {
                                rule: "hardcoded-color-token".to_string(),
                                severity: OpLintSeverity::Info,
                                node_id: node.id.clone(),
                                message: format!(
                                    "Hardcoded stroke color '{}' matches design variable '${}'",
                                    raw_sc, var_name
                                ),
                            });
                        }
                    }
                }
            }
        }
    }

    // 6. Empty text & WCAG AA contrast ratio
    if node.node_type == OpNodeKind::Text && node.visible {
        let content = node.content.as_deref().unwrap_or("");
        if content.trim().is_empty() {
            issues.push(OpLintIssue {
                rule: "empty-text".to_string(),
                severity: OpLintSeverity::Warning,
                node_id: node.id.clone(),
                message: format!("Text node '{}' has empty content", node.id),
            });
        }

        if let Some(raw_fg) = node.fill.iter().find_map(OpFill::primary_color) {
            let fg = doc.resolve_color(raw_fg);
            if let Some(ratio) = wcag_contrast_ratio(&fg, inherited_bg) {
                let fs = node.font_size.unwrap_or(14.0);
                let fw = node.font_weight.unwrap_or(400);
                let is_large = fs >= 18.0 || (fs >= 14.0 && fw >= 700);
                let min_ratio = if is_large { 3.0 } else { 4.5 };
                if ratio < min_ratio {
                    issues.push(OpLintIssue {
                        rule: "contrast-aa".to_string(),
                        severity: OpLintSeverity::Warning,
                        node_id: node.id.clone(),
                        message: format!(
                            "Text '{}' contrast ratio {:.2}:1 ({fg} on {inherited_bg}) is below WCAG AA ({:.1}:1)",
                            node.display_name(),
                            ratio,
                            min_ratio
                        ),
                    });
                }
            }
        }
    }

    let next_bg = if node.node_type != OpNodeKind::Text {
        node.fill
            .iter()
            .find_map(OpFill::primary_color)
            .map(|raw| doc.resolve_color(raw))
            .filter(|c| parse_hex_rgb(c).is_some())
            .unwrap_or_else(|| inherited_bg.to_string())
    } else {
        inherited_bg.to_string()
    };

    for child in &node.children {
        lint_node_recursive(
            doc,
            child,
            &next_bg,
            rects,
            rect_cursor,
            color_tokens,
            seen_ids,
            issues,
        );
    }
}

fn is_interactive_target(node: &OpNode) -> bool {
    if let Some(role) = node.extra.get("role").and_then(Value::as_str) {
        let r = role.to_ascii_lowercase();
        if matches!(
            r.as_str(),
            "button" | "btn" | "search-bar" | "input" | "tab" | "link" | "chip" | "toggle"
        ) {
            return true;
        }
    }
    if node.node_type == OpNodeKind::Frame {
        if let Some(name) = node.name.as_deref() {
            let low = name.to_ascii_lowercase();
            if low.contains("button")
                || low.contains("btn")
                || low.contains("tab")
                || low.contains("close")
                || low.contains("cta")
            {
                return true;
            }
        }
    }
    false
}

/// Computes WCAG 2.1 contrast ratio between two hex colors (e.g. `#1F2329` and `#FFFFFF`).
pub fn wcag_contrast_ratio(fg_hex: &str, bg_hex: &str) -> Option<f32> {
    let fg = parse_hex_rgb(fg_hex)?;
    let bg = parse_hex_rgb(bg_hex)?;
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Some((hi + 0.05) / (lo + 0.05))
}

fn relative_luminance((r, g, b): (u8, u8, u8)) -> f32 {
    fn channel(c: u8) -> f32 {
        let s = c as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some((r, g, b))
        }
        6 | 8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some((r, g, b))
        }
        _ => None,
    }
}

fn normalize_hex_color(raw: &str) -> Option<String> {
    let (r, g, b) = parse_hex_rgb(raw)?;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

// ---------------------------------------------------------------------------
// 6. Starter Templates
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpTemplateKind {
    UiCard,
    MobileScreen,
    LandingHero,
    ArchitectureDiagram,
    ComponentKit,
}

impl OpTemplateKind {
    pub fn all() -> &'static [OpTemplateKind] {
        &[
            Self::UiCard,
            Self::MobileScreen,
            Self::LandingHero,
            Self::ArchitectureDiagram,
            Self::ComponentKit,
        ]
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::UiCard => "ui-card",
            Self::MobileScreen => "mobile-screen",
            Self::LandingHero => "landing-hero",
            Self::ArchitectureDiagram => "architecture-diagram",
            Self::ComponentKit => "component-kit",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::UiCard => "UI Metric Card",
            Self::MobileScreen => "Mobile App Screen",
            Self::LandingHero => "Landing Page Hero",
            Self::ArchitectureDiagram => "System Architecture Diagram",
            Self::ComponentKit => "UI Component Kit",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::UiCard => "KPI metric card with trend badge, sparkline path, and primary CTA button",
            Self::MobileScreen => "iOS-sized mobile inbox screen with search bar, list cards, and bottom tabs",
            Self::LandingHero => "1280x720 desktop landing hero with navbar, dual CTAs, and canvas preview",
            Self::ArchitectureDiagram => "Multi-tier system architecture diagram with service nodes and connectors",
            Self::ComponentKit => "Design system token swatches, button variants, text input, and alert banner",
        }
    }

    pub fn from_str_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "ui-card" | "uicard" | "card" | "metric-card" => Some(Self::UiCard),
            "mobile-screen" | "mobilescreen" | "mobile" | "ios" => Some(Self::MobileScreen),
            "landing-hero" | "landinghero" | "landing" | "hero" => Some(Self::LandingHero),
            "architecture-diagram" | "architecturediagram" | "architecture" | "arch" | "diagram" => {
                Some(Self::ArchitectureDiagram)
            }
            "component-kit" | "componentkit" | "kit" | "components" | "design-system" => {
                Some(Self::ComponentKit)
            }
            _ => None,
        }
    }
}

/// Creates a rich, visually clean starter `.op` document ready for OpenPencil Studio
/// or embedding into OpenLark Cloud Docs.
pub fn create_starter_op_doc(kind: OpTemplateKind) -> OpDocument {
    match kind {
        OpTemplateKind::UiCard => template_ui_card(),
        OpTemplateKind::MobileScreen => template_mobile_screen(),
        OpTemplateKind::LandingHero => template_landing_hero(),
        OpTemplateKind::ArchitectureDiagram => template_architecture_diagram(),
        OpTemplateKind::ComponentKit => template_component_kit(),
    }
}

fn add_standard_tokens(doc: &mut OpDocument) {
    doc.set_variable("primary", OpVariable::color("#3370FF"));
    doc.set_variable("primary-subtle", OpVariable::color("#E1EAFF"));
    doc.set_variable("canvas", OpVariable::color("#FFFFFF"));
    doc.set_variable("surface", OpVariable::color("#F5F6F7"));
    doc.set_variable("border", OpVariable::color("#DEE0E3"));
    doc.set_variable("text", OpVariable::color("#1F2329"));
    doc.set_variable("text-secondary", OpVariable::color("#646A73"));
    doc.set_variable("success", OpVariable::color("#00B42A"));
    doc.set_variable("radius", OpVariable::number(12.0));
}

fn template_ui_card() -> OpDocument {
    let mut doc = OpDocument::new("UI Metric Card");
    add_standard_tokens(&mut doc);

    let mut card = OpNode::frame("card-root", "Metric Card", 380.0, 240.0);
    card.x = Some(24.0);
    card.y = Some(24.0);
    card.layout = Some(OpLayout::Vertical);
    card.gap = Some(14.0);
    card.padding = Some(OpPadding::Uniform(24.0));
    card.corner_radius = Some(OpCornerRadius::Uniform(12.0));
    card.fill = vec![OpFill::solid("$canvas")];
    card.stroke = Some(OpStroke::solid("$border", 1.0));

    let mut header = OpNode::frame("card-header", "Header Row", 332.0, 28.0);
    header.width = Some(OpSize::FillContainer(None));
    header.height = Some(OpSize::FitContent);
    header.layout = Some(OpLayout::Horizontal);
    header.justify_content = Some("space_between".to_string());
    header.align_items = Some("center".to_string());

    let mut title = OpNode::text("card-title", "Card Title", "Active Workspaces", 15.0, "$text-secondary");
    title.font_weight = Some(500);

    let mut badge = OpNode::frame("card-badge", "Trend Badge", 72.0, 24.0);
    badge.width = Some(OpSize::FitContent);
    badge.height = Some(OpSize::FitContent);
    badge.layout = Some(OpLayout::Horizontal);
    badge.padding = Some(OpPadding::Pair(4.0, 10.0));
    badge.corner_radius = Some(OpCornerRadius::Uniform(999.0));
    badge.fill = vec![OpFill::solid("$primary-subtle")];
    let mut badge_lbl = OpNode::text("card-badge-text", "Trend Label", "+18.4%", 12.0, "$primary");
    badge_lbl.font_weight = Some(600);
    badge.children.push(badge_lbl);

    header.children.push(title);
    header.children.push(badge);

    let mut kpi = OpNode::text("card-kpi", "KPI Value", "12,480", 36.0, "$text");
    kpi.font_weight = Some(700);

    let mut spark = OpNode::path(
        "card-sparkline",
        "Sparkline",
        "M 0 32 L 54 24 L 112 28 L 168 12 L 228 16 L 290 4",
        290.0,
        36.0,
    );
    spark.stroke = Some(OpStroke::solid("$primary", 2.5));

    let mut cta = OpNode::frame("card-cta", "Primary Button", 140.0, 36.0);
    cta.layout = Some(OpLayout::Horizontal);
    cta.justify_content = Some("center".to_string());
    cta.align_items = Some("center".to_string());
    cta.corner_radius = Some(OpCornerRadius::Uniform(8.0));
    cta.fill = vec![OpFill::solid("$primary")];
    cta.extra.insert("role".to_string(), Value::String("button".to_string()));
    let mut cta_txt = OpNode::text("card-cta-label", "CTA Text", "View Analytics", 13.0, "$canvas");
    cta_txt.font_weight = Some(600);
    cta.children.push(cta_txt);

    card.children = vec![header, kpi, spark, cta];
    doc.pages[0].children.push(card);
    doc
}

fn template_mobile_screen() -> OpDocument {
    let mut doc = OpDocument::new("Mobile App Screen");
    add_standard_tokens(&mut doc);

    let mut screen = OpNode::frame("mobile-root", "iOS Screen", 390.0, 844.0);
    screen.x = Some(0.0);
    screen.y = Some(0.0);
    screen.layout = Some(OpLayout::Vertical);
    screen.gap = Some(16.0);
    screen.padding = Some(OpPadding::Sides([44.0, 20.0, 24.0, 20.0]));
    screen.corner_radius = Some(OpCornerRadius::Uniform(32.0));
    screen.fill = vec![OpFill::solid("$surface")];
    screen.stroke = Some(OpStroke::solid("$border", 1.0));

    let mut nav = OpNode::frame("mobile-nav", "Top Bar", 350.0, 44.0);
    nav.width = Some(OpSize::FillContainer(None));
    nav.layout = Some(OpLayout::Horizontal);
    nav.justify_content = Some("space_between".to_string());
    nav.align_items = Some("center".to_string());
    let mut nav_title = OpNode::text("mobile-title", "Screen Title", "OpenLark Inbox", 22.0, "$text");
    nav_title.font_weight = Some(700);
    let avatar = OpNode::ellipse("mobile-avatar", "User Avatar", 34.0, 34.0, "$primary");
    nav.children = vec![nav_title, avatar];

    let mut search = OpNode::frame("mobile-search", "Search Bar", 350.0, 40.0);
    search.width = Some(OpSize::FillContainer(None));
    search.layout = Some(OpLayout::Horizontal);
    search.align_items = Some("center".to_string());
    search.padding = Some(OpPadding::Pair(0.0, 14.0));
    search.corner_radius = Some(OpCornerRadius::Uniform(10.0));
    search.fill = vec![OpFill::solid("$canvas")];
    search.stroke = Some(OpStroke::solid("$border", 1.0));
    search.extra.insert("role".to_string(), Value::String("search-bar".to_string()));
    search.children.push(OpNode::text(
        "mobile-search-hint",
        "Placeholder",
        "Search docs, chats, designs...",
        14.0,
        "$text-secondary",
    ));

    let mut list = OpNode::frame("mobile-list", "Message List", 350.0, 560.0);
    list.width = Some(OpSize::FillContainer(None));
    list.height = Some(OpSize::FillContainer(None));
    list.layout = Some(OpLayout::Vertical);
    list.gap = Some(12.0);

    for (idx, (title, subtitle)) in [
        ("Product Spec v2.4", "Updated 2m ago · 4 collaborators"),
        ("Q4 Design System", "OpenPencil tokens synced"),
        ("Release Checklist", "All CI checks passing"),
    ]
    .iter()
    .enumerate()
    {
        let mut item = OpNode::frame(format!("mobile-card-{idx}"), format!("Item {idx}"), 350.0, 76.0);
        item.width = Some(OpSize::FillContainer(None));
        item.layout = Some(OpLayout::Vertical);
        item.gap = Some(6.0);
        item.padding = Some(OpPadding::Uniform(14.0));
        item.corner_radius = Some(OpCornerRadius::Uniform(12.0));
        item.fill = vec![OpFill::solid("$canvas")];
        item.stroke = Some(OpStroke::solid("$border", 1.0));
        let mut t = OpNode::text(format!("mobile-item-t-{idx}"), "Title", *title, 15.0, "$text");
        t.font_weight = Some(600);
        let sub = OpNode::text(format!("mobile-item-s-{idx}"), "Subtitle", *subtitle, 13.0, "$text-secondary");
        item.children = vec![t, sub];
        list.children.push(item);
    }

    let mut tabbar = OpNode::frame("mobile-tabbar", "Bottom Tabs", 350.0, 56.0);
    tabbar.width = Some(OpSize::FillContainer(None));
    tabbar.layout = Some(OpLayout::Horizontal);
    tabbar.justify_content = Some("space_around".to_string());
    tabbar.align_items = Some("center".to_string());
    tabbar.corner_radius = Some(OpCornerRadius::Uniform(16.0));
    tabbar.fill = vec![OpFill::solid("$canvas")];
    tabbar.stroke = Some(OpStroke::solid("$border", 1.0));
    for (idx, label) in ["Chats", "Docs", "Studio", "Me"].iter().enumerate() {
        let color = if idx == 0 { "$primary" } else { "$text-secondary" };
        let mut tab = OpNode::text(format!("mobile-tab-{idx}"), format!("Tab {label}"), *label, 13.0, color);
        tab.font_weight = Some(if idx == 0 { 600 } else { 400 });
        tabbar.children.push(tab);
    }

    screen.children = vec![nav, search, list, tabbar];
    doc.pages[0].children.push(screen);
    doc
}

fn template_landing_hero() -> OpDocument {
    let mut doc = OpDocument::new("Landing Page Hero");
    add_standard_tokens(&mut doc);

    let mut hero = OpNode::frame("hero-root", "Hero Section", 1280.0, 720.0);
    hero.x = Some(0.0);
    hero.y = Some(0.0);
    hero.layout = Some(OpLayout::Vertical);
    hero.gap = Some(40.0);
    hero.padding = Some(OpPadding::Sides([32.0, 72.0, 56.0, 72.0]));
    hero.fill = vec![OpFill::solid("$canvas")];

    let mut nav = OpNode::frame("hero-nav", "Navbar", 1136.0, 52.0);
    nav.width = Some(OpSize::FillContainer(None));
    nav.layout = Some(OpLayout::Horizontal);
    nav.justify_content = Some("space_between".to_string());
    nav.align_items = Some("center".to_string());
    let mut brand = OpNode::text("hero-brand", "Brand", "OpenLark Studio", 20.0, "$text");
    brand.font_weight = Some(700);
    let mut nav_cta = OpNode::frame("hero-nav-cta", "Get Started Button", 132.0, 38.0);
    nav_cta.layout = Some(OpLayout::Horizontal);
    nav_cta.justify_content = Some("center".to_string());
    nav_cta.align_items = Some("center".to_string());
    nav_cta.corner_radius = Some(OpCornerRadius::Uniform(8.0));
    nav_cta.fill = vec![OpFill::solid("$primary")];
    nav_cta.extra.insert("role".to_string(), Value::String("button".to_string()));
    let mut nav_cta_lbl = OpNode::text("hero-nav-cta-text", "Button Label", "Get Started", 14.0, "$canvas");
    nav_cta_lbl.font_weight = Some(600);
    nav_cta.children.push(nav_cta_lbl);
    nav.children = vec![brand, nav_cta];

    let mut body = OpNode::frame("hero-body", "Hero Columns", 1136.0, 520.0);
    body.width = Some(OpSize::FillContainer(None));
    body.height = Some(OpSize::FillContainer(None));
    body.layout = Some(OpLayout::Horizontal);
    body.gap = Some(48.0);
    body.align_items = Some("center".to_string());

    let mut left = OpNode::frame("hero-copy", "Hero Copy", 540.0, 360.0);
    left.height = Some(OpSize::FitContent);
    left.layout = Some(OpLayout::Vertical);
    left.gap = Some(20.0);

    let mut headline = OpNode::text(
        "hero-h1",
        "Headline",
        // Text nodes don't auto-wrap; break explicitly so the copy fits its 540px column.
        "Design, Write,\nand Ship Together",
        44.0,
        "$text",
    );
    headline.font_weight = Some(700);
    let subtitle = OpNode::text(
        "hero-sub",
        "Subtitle",
        "Open-source collaborative docs, vector design canvas,\nand instant code export in one workspace.",
        18.0,
        "$text-secondary",
    );

    let mut actions = OpNode::frame("hero-actions", "CTA Row", 360.0, 44.0);
    actions.width = Some(OpSize::FitContent);
    actions.height = Some(OpSize::FitContent);
    actions.layout = Some(OpLayout::Horizontal);
    actions.gap = Some(12.0);

    let mut btn_primary = OpNode::frame("hero-btn-primary", "Launch CTA", 160.0, 44.0);
    btn_primary.layout = Some(OpLayout::Horizontal);
    btn_primary.justify_content = Some("center".to_string());
    btn_primary.align_items = Some("center".to_string());
    btn_primary.corner_radius = Some(OpCornerRadius::Uniform(10.0));
    btn_primary.fill = vec![OpFill::solid("$primary")];
    btn_primary.extra.insert("role".to_string(), Value::String("button".to_string()));
    let mut bp_lbl = OpNode::text("hero-btn-primary-lbl", "Label", "Start Designing", 15.0, "$canvas");
    bp_lbl.font_weight = Some(600);
    btn_primary.children.push(bp_lbl);

    let mut btn_secondary = OpNode::frame("hero-btn-secondary", "Docs CTA", 148.0, 44.0);
    btn_secondary.layout = Some(OpLayout::Horizontal);
    btn_secondary.justify_content = Some("center".to_string());
    btn_secondary.align_items = Some("center".to_string());
    btn_secondary.corner_radius = Some(OpCornerRadius::Uniform(10.0));
    btn_secondary.fill = vec![OpFill::solid("$surface")];
    btn_secondary.stroke = Some(OpStroke::solid("$border", 1.0));
    btn_secondary.extra.insert("role".to_string(), Value::String("button".to_string()));
    let mut bs_lbl = OpNode::text("hero-btn-secondary-lbl", "Label", "Read Docs", 15.0, "$text");
    bs_lbl.font_weight = Some(500);
    btn_secondary.children.push(bs_lbl);

    actions.children = vec![btn_primary, btn_secondary];
    left.children = vec![headline, subtitle, actions];

    let mut preview = OpNode::frame("hero-preview", "Canvas Preview", 548.0, 400.0);
    preview.width = Some(OpSize::FillContainer(None));
    preview.height = Some(OpSize::Fixed(400.0));
    preview.layout = Some(OpLayout::Vertical);
    preview.padding = Some(OpPadding::Uniform(24.0));
    preview.gap = Some(16.0);
    preview.corner_radius = Some(OpCornerRadius::Uniform(16.0));
    preview.fill = vec![OpFill::solid("$surface")];
    preview.stroke = Some(OpStroke::solid("$border", 1.0));
    let preview_bar = OpNode::rect("hero-preview-bar", "Toolbar", 480.0, 28.0, "$canvas");
    let mut preview_box = OpNode::rect("hero-preview-box", "Artboard", 480.0, 280.0, "$primary-subtle");
    preview_box.corner_radius = Some(OpCornerRadius::Uniform(10.0));
    preview.children = vec![preview_bar, preview_box];

    body.children = vec![left, preview];
    hero.children = vec![nav, body];
    doc.pages[0].children.push(hero);
    doc
}

fn template_architecture_diagram() -> OpDocument {
    let mut doc = OpDocument::new("System Architecture Diagram");
    add_standard_tokens(&mut doc);

    let mut canvas = OpNode::frame("arch-root", "Architecture Canvas", 960.0, 520.0);
    canvas.x = Some(0.0);
    canvas.y = Some(0.0);
    canvas.layout = Some(OpLayout::None);
    canvas.fill = vec![OpFill::solid("$surface")];

    let mut heading = OpNode::text("arch-title", "Diagram Title", "OpenLark Multi-Tier Architecture", 22.0, "$text");
    heading.x = Some(36.0);
    heading.y = Some(28.0);
    heading.font_weight = Some(700);
    canvas.children.push(heading);

    let boxes = [
        ("arch-client", "Client Apps", "Web / Desktop / OHOS", 40.0, 180.0, "$canvas", "$primary"),
        ("arch-gateway", "API Gateway", "Auth · Rate Limit · WS", 300.0, 180.0, "$primary-subtle", "$primary"),
        ("arch-engine", "Collab & Design", "CRDT · OpenPencil Engine", 560.0, 100.0, "$canvas", "$border"),
        ("arch-storage", "Storage Layer", "SQLite / Postgres / S3", 560.0, 270.0, "$canvas", "$border"),
    ];

    for (id, title, sub, x, y, bg, border) in boxes {
        let mut node = OpNode::frame(id, title, 210.0, 108.0);
        node.x = Some(x);
        node.y = Some(y);
        node.layout = Some(OpLayout::Vertical);
        node.gap = Some(8.0);
        node.padding = Some(OpPadding::Uniform(18.0));
        node.corner_radius = Some(OpCornerRadius::Uniform(12.0));
        node.fill = vec![OpFill::solid(bg)];
        node.stroke = Some(OpStroke::solid(border, 1.5));

        let mut t = OpNode::text(format!("{id}-t"), "Box Title", title, 16.0, "$text");
        t.font_weight = Some(700);
        let s = OpNode::text(format!("{id}-s"), "Box Detail", sub, 13.0, "$text-secondary");
        node.children = vec![t, s];
        canvas.children.push(node);
    }

    let mut link1 = OpNode::line("arch-link-1", "Client to Gateway", 50.0, 0.0);
    link1.x = Some(250.0);
    link1.y = Some(234.0);
    link1.stroke = Some(OpStroke::solid("$primary", 2.0));
    canvas.children.push(link1);

    let mut link2 = OpNode::path(
        "arch-link-2",
        "Gateway to Engine",
        "M 0 56 L 50 0",
        50.0,
        56.0,
    );
    link2.x = Some(510.0);
    link2.y = Some(154.0);
    link2.stroke = Some(OpStroke::solid("$primary", 2.0));
    canvas.children.push(link2);

    let mut link3 = OpNode::path(
        "arch-link-3",
        "Gateway to Storage",
        "M 0 0 L 50 68",
        50.0,
        68.0,
    );
    link3.x = Some(510.0);
    link3.y = Some(256.0);
    link3.stroke = Some(OpStroke::solid("$primary", 2.0));
    canvas.children.push(link3);

    doc.pages[0].children.push(canvas);
    doc
}

fn template_component_kit() -> OpDocument {
    let mut doc = OpDocument::new("UI Component Kit");
    add_standard_tokens(&mut doc);

    let mut kit = OpNode::frame("kit-root", "Component Kit", 920.0, 560.0);
    kit.x = Some(0.0);
    kit.y = Some(0.0);
    kit.layout = Some(OpLayout::Vertical);
    kit.gap = Some(28.0);
    kit.padding = Some(OpPadding::Uniform(36.0));
    kit.fill = vec![OpFill::solid("$canvas")];

    let mut title = OpNode::text("kit-title", "Kit Heading", "OpenLark Design System Tokens & Controls", 26.0, "$text");
    title.font_weight = Some(700);

    // Color swatches row
    let mut swatches = OpNode::frame("kit-swatches", "Color Swatches", 848.0, 84.0);
    swatches.width = Some(OpSize::FillContainer(None));
    swatches.height = Some(OpSize::FitContent);
    swatches.layout = Some(OpLayout::Horizontal);
    swatches.gap = Some(16.0);
    for (id, label, token) in [
        ("sw-primary", "Primary", "$primary"),
        ("sw-subtle", "Subtle", "$primary-subtle"),
        ("sw-success", "Success", "$success"),
        ("sw-surface", "Surface", "$surface"),
        ("sw-text", "Ink", "$text"),
    ] {
        let mut sw = OpNode::frame(id, label, 120.0, 76.0);
        sw.layout = Some(OpLayout::Vertical);
        sw.gap = Some(6.0);
        let mut chip = OpNode::rect(format!("{id}-chip"), "Swatch Color", 120.0, 48.0, token);
        chip.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        chip.stroke = Some(OpStroke::solid("$border", 1.0));
        let lbl = OpNode::text(format!("{id}-lbl"), "Swatch Name", label, 13.0, "$text-secondary");
        sw.children = vec![chip, lbl];
        swatches.children.push(sw);
    }

    // Buttons row
    let mut buttons = OpNode::frame("kit-buttons", "Buttons Row", 848.0, 44.0);
    buttons.width = Some(OpSize::FillContainer(None));
    buttons.height = Some(OpSize::FitContent);
    buttons.layout = Some(OpLayout::Horizontal);
    buttons.gap = Some(14.0);
    for (id, label, bg, fg, bordered) in [
        ("btn-primary", "Primary Button", "$primary", "$canvas", false),
        ("btn-secondary", "Secondary Button", "$surface", "$text", true),
        ("btn-ghost", "Ghost Button", "$canvas", "$primary", false),
    ] {
        let mut btn = OpNode::frame(id, label, 156.0, 40.0);
        btn.layout = Some(OpLayout::Horizontal);
        btn.justify_content = Some("center".to_string());
        btn.align_items = Some("center".to_string());
        btn.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        btn.fill = vec![OpFill::solid(bg)];
        if bordered {
            btn.stroke = Some(OpStroke::solid("$border", 1.0));
        }
        btn.extra.insert("role".to_string(), Value::String("button".to_string()));
        let mut lbl = OpNode::text(format!("{id}-lbl"), "Label", label, 14.0, fg);
        lbl.font_weight = Some(600);
        btn.children.push(lbl);
        buttons.children.push(btn);
    }

    // Input + Alert banner
    let mut input = OpNode::frame("kit-input", "Text Field", 360.0, 40.0);
    input.layout = Some(OpLayout::Horizontal);
    input.align_items = Some("center".to_string());
    input.padding = Some(OpPadding::Pair(0.0, 12.0));
    input.corner_radius = Some(OpCornerRadius::Uniform(8.0));
    input.fill = vec![OpFill::solid("$canvas")];
    input.stroke = Some(OpStroke::solid("$primary", 1.5));
    input.extra.insert("role".to_string(), Value::String("input".to_string()));
    input.children.push(OpNode::text("kit-input-val", "Input Value", "design-system@openlark.dev", 14.0, "$text"));

    let mut alert = OpNode::frame("kit-alert", "Info Banner", 640.0, 52.0);
    alert.layout = Some(OpLayout::Horizontal);
    alert.align_items = Some("center".to_string());
    alert.padding = Some(OpPadding::Pair(12.0, 16.0));
    alert.corner_radius = Some(OpCornerRadius::Uniform(10.0));
    alert.fill = vec![OpFill::solid("$primary-subtle")];
    alert.children.push(OpNode::text(
        "kit-alert-msg",
        "Alert Text",
        "All design tokens stay synchronized across Web, Desktop, and HarmonyOS.",
        14.0,
        "$text",
    ));

    kit.children = vec![title, swatches, buttons, input, alert];
    doc.pages[0].children.push(kit);
    doc
}

// ---------------------------------------------------------------------------
// 7. Live OpenPencil MCP Client Bridge (native-http only)
// ---------------------------------------------------------------------------

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod mcp {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use reqwest::blocking::Client;
    use serde_json::{json, Value};

    use super::{OpDocument, OpVariable};

    /// Blocking JSON-RPC 2.0 client communicating with a live OpenPencil Desktop/Web MCP server
    /// (typically listening at `http://127.0.0.1:<port>/mcp`).
    #[derive(Debug)]
    pub struct OpenPencilMcpClient {
        endpoint_url: String,
        client: Client,
        next_id: AtomicU64,
    }

    impl OpenPencilMcpClient {
        pub fn new(endpoint_url: impl Into<String>) -> Result<Self, String> {
            Self::with_timeout(endpoint_url, Duration::from_secs(5))
        }

        pub fn with_timeout(
            endpoint_url: impl Into<String>,
            timeout: Duration,
        ) -> Result<Self, String> {
            let url = endpoint_url.into().trim().to_string();
            if url.is_empty() {
                return Err("MCP endpoint URL must not be empty".to_string());
            }
            let client = Client::builder()
                .timeout(timeout)
                .build()
                .map_err(|e| format!("Failed to construct MCP HTTP client: {e}"))?;
            Ok(Self {
                endpoint_url: url,
                client,
                next_id: AtomicU64::new(1),
            })
        }

        pub fn endpoint_url(&self) -> &str {
            &self.endpoint_url
        }

        /// Sends a raw JSON-RPC 2.0 request and returns the unwrapped `result` field.
        pub fn call_rpc(&self, method: &str, params: Value) -> Result<Value, String> {
            let req_id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let payload = json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": method,
                "params": params,
            });
            let resp = self
                .client
                .post(&self.endpoint_url)
                .header("Content-Type", "application/json")
                .header("Accept", "application/json")
                .json(&payload)
                .send()
                .map_err(|e| format!("MCP request '{method}' failed: {e}"))?;

            let status = resp.status();
            let body = resp
                .text()
                .map_err(|e| format!("Failed to read MCP response body: {e}"))?;

            if !status.is_success() {
                return Err(format!("MCP HTTP {} for '{method}': {body}", status.as_u16()));
            }

            let envelope: Value = serde_json::from_str(&body)
                .map_err(|e| format!("Invalid JSON-RPC response for '{method}': {e}"))?;

            if let Some(err) = envelope.get("error").filter(|v| !v.is_null()) {
                let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000);
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown MCP error");
                return Err(format!("MCP JSON-RPC error {code} on '{method}': {msg}"));
            }

            envelope
                .get("result")
                .cloned()
                .ok_or_else(|| format!("MCP response for '{method}' missing 'result' field"))
        }

        /// Calls an MCP tool via standard `tools/call`.
        pub fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String> {
            self.call_rpc(
                "tools/call",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            )
        }

        /// Verifies liveness of the OpenPencil MCP server via JSON-RPC `ping`.
        pub fn ping(&self) -> Result<bool, String> {
            let _ = self.call_rpc("ping", json!({}))?;
            Ok(true)
        }

        /// Fetches nodes/document structure via OpenPencil MCP `batch_get`.
        pub fn batch_get(&self, file_path: &str) -> Result<Value, String> {
            self.call_tool("batch_get", json!({ "filePath": file_path }))
        }

        /// Fetches design variables from the live OpenPencil session via `get_variables`.
        pub fn get_variables(&self) -> Result<BTreeMap<String, OpVariable>, String> {
            let raw = self.call_tool("get_variables", json!({}))?;
            if let Some(vars_val) = raw.get("variables") {
                if let Ok(map) = serde_json::from_value::<BTreeMap<String, OpVariable>>(vars_val.clone()) {
                    return Ok(map);
                }
            }
            if let Some(text) = extract_mcp_text_content(&raw) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                    if let Some(vars_val) = parsed.get("variables") {
                        if let Ok(map) =
                            serde_json::from_value::<BTreeMap<String, OpVariable>>(vars_val.clone())
                        {
                            return Ok(map);
                        }
                    }
                    if let Ok(map) = serde_json::from_value::<BTreeMap<String, OpVariable>>(parsed) {
                        return Ok(map);
                    }
                }
            }
            serde_json::from_value::<BTreeMap<String, OpVariable>>(raw)
                .map_err(|e| format!("Failed to decode variables from MCP response: {e}"))
        }

        /// Requests code generation in `format` (e.g. `"react"`, `"html"`, `"css"`, `"arkts"`).
        pub fn export_code(&self, format: &str) -> Result<String, String> {
            let raw = self.call_tool("export_code", json!({ "format": format }))?;
            if let Some(code) = raw.get("code").and_then(Value::as_str) {
                return Ok(code.to_string());
            }
            if let Some(text) = extract_mcp_text_content(&raw) {
                return Ok(text);
            }
            if let Some(s) = raw.as_str() {
                return Ok(s.to_string());
            }
            Ok(raw.to_string())
        }

        /// Pushes an `OpDocument` to the live OpenPencil MCP server.
        pub fn push_op_document(&self, doc: &OpDocument) -> Result<Value, String> {
            let doc_value = serde_json::to_value(doc)
                .map_err(|e| format!("Failed to encode OpDocument for MCP push: {e}"))?;
            self.call_tool(
                "push_document",
                json!({
                    "name": doc.name,
                    "document": doc_value,
                }),
            )
        }
    }

    fn extract_mcp_text_content(result: &Value) -> Option<String> {
        let content = result.get("content")?.as_array()?;
        let mut combined = String::new();
        for item in content {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                combined.push_str(t);
            }
        }
        if combined.is_empty() {
            None
        } else {
            Some(combined)
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub use mcp::OpenPencilMcpClient;

// ---------------------------------------------------------------------------
// 8. Indexing, Markdown Embed Codec, Built-in Harness Offline Generator & DTOs
// ---------------------------------------------------------------------------

/// Extracts all searchable text from an `OpDocument` (document name, page names,
/// node names, text node contents, and `text_input` values) for workspace search,
/// RAG indexing, and DLP scanning.
pub fn extract_op_text_index(doc: &OpDocument) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !doc.name.trim().is_empty() {
        parts.push(doc.name.trim().to_string());
    }
    for page in &doc.pages {
        if !page.name.trim().is_empty() {
            parts.push(page.name.trim().to_string());
        }
        collect_node_text(&page.children, &mut parts);
    }
    parts.join(" ")
}

fn collect_node_text(nodes: &[OpNode], out: &mut Vec<String>) {
    for node in nodes {
        if let Some(name) = node.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out.push(name.to_string());
        }
        if let Some(content) = node
            .content
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push(content.to_string());
        }
        if let Some(val) = node
            .extra
            .get("value")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push(val.to_string());
        }
        collect_node_text(&node.children, out);
    }
}

/// Structural region inside an OpenPencil `.op` top-level module frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpDslRegion {
    pub id: String,
    pub name: String,
    pub node_type: String,
    pub layout: String,
    pub width: String,
    pub height: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    pub child_count: usize,
    pub subtree_nodes: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OpDslRegion>,
}

/// Top-level screen/page module extracted from an `.op` document via its DSL tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpDslModule {
    pub id: String,
    pub name: String,
    pub page_name: String,
    pub layout: String,
    pub width: String,
    pub height: String,
    pub layout_pattern: String,
    pub node_count: usize,
    pub regions: Vec<OpDslRegion>,
}

/// Full structured DSL decomposition of an `.op` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpDslAnalysis {
    pub document_name: String,
    pub source_label: String,
    pub page_count: usize,
    pub module_count: usize,
    pub total_nodes: usize,
    pub variable_count: usize,
    pub variables: Vec<String>,
    pub layout_counts: BTreeMap<String, usize>,
    pub modules: Vec<OpDslModule>,
    pub dsl_tree: String,
}

fn format_op_size(sz: Option<&OpSize>) -> String {
    match sz {
        Some(OpSize::Fixed(v)) => format!("{v:.0}px"),
        Some(OpSize::FillContainer(_)) => "fill".to_string(),
        Some(OpSize::FitContent) => "fit".to_string(),
        None => "auto".to_string(),
    }
}

fn format_op_layout(layout: Option<OpLayout>) -> &'static str {
    match layout {
        Some(OpLayout::Horizontal) => "horizontal",
        Some(OpLayout::Vertical) => "vertical",
        Some(OpLayout::None) | None => "none",
    }
}

fn clean_op_node_name(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && *s != "None" && !s.starts_with("c#"))
}

fn infer_region_name(node: &OpNode, idx: usize, parent_is_main: bool) -> String {
    if let Some(name) = clean_op_node_name(node.name.as_deref()) {
        return name.to_string();
    }
    if let Some(role) = node
        .extra
        .get("role")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return role.to_string();
    }
    let layout = format_op_layout(node.layout);
    let fixed_w = match node.width {
        Some(OpSize::Fixed(w)) => Some(w),
        _ => None,
    };
    let fixed_h = match node.height {
        Some(OpSize::Fixed(h)) => Some(h),
        _ => None,
    };
    if layout == "vertical" && fixed_w.is_some_and(|w| (180.0..=300.0).contains(&w)) {
        return "Sidebar".to_string();
    }
    if parent_is_main && idx == 0 && layout == "horizontal" {
        return "TopBar".to_string();
    }
    if layout == "horizontal" && fixed_h.is_some_and(|h| (32.0..=72.0).contains(&h)) {
        return "TopBar".to_string();
    }
    if let Some(first_named) = node
        .children
        .iter()
        .find_map(|c| clean_op_node_name(c.name.as_deref()))
    {
        if first_named == "LoginCard" {
            return "LoginPanel".to_string();
        }
        return format!("{first_named}Wrap");
    }
    if parent_is_main {
        return if idx == 1 {
            "Content".to_string()
        } else {
            format!("Section{}", idx + 1)
        };
    }
    if layout == "vertical" && matches!(node.width, Some(OpSize::FillContainer(_)) | None) {
        return "Main".to_string();
    }
    format!("Region{}", idx + 1)
}

fn build_dsl_region(node: &OpNode, idx: usize, depth: usize, parent_is_main: bool) -> OpDslRegion {
    let name = infer_region_name(node, idx, parent_is_main);
    let is_main = name == "Main" || name == "MainWrap";
    let children = if depth < 2 {
        node.children
            .iter()
            .enumerate()
            .take(6)
            .map(|(i, c)| build_dsl_region(c, i, depth + 1, is_main))
            .collect()
    } else {
        Vec::new()
    };
    OpDslRegion {
        id: node.id.clone(),
        name,
        node_type: node.node_type.as_str().to_string(),
        layout: format_op_layout(node.layout).to_string(),
        width: format_op_size(node.width.as_ref()),
        height: format_op_size(node.height.as_ref()),
        gap: node.gap,
        child_count: node.children.len(),
        subtree_nodes: node.subtree_count(),
        children,
    }
}

fn count_layouts_recursive(nodes: &[OpNode], counts: &mut BTreeMap<String, usize>) {
    for n in nodes {
        if n.node_type == OpNodeKind::Frame {
            *counts
                .entry(format_op_layout(n.layout).to_string())
                .or_default() += 1;
        }
        count_layouts_recursive(&n.children, counts);
    }
}

fn classify_layout_pattern(module_layout: &str, regions: &[OpDslRegion]) -> String {
    let names: Vec<&str> = regions.iter().map(|r| r.name.as_str()).collect();
    if module_layout == "horizontal" {
        if names.contains(&"Hero") {
            return "左右分栏登录 (Hero 560px + LoginCard)".to_string();
        }
        if names.contains(&"ShareDialog") {
            return "主画布 + 右侧分享抽屉 (420px ShareDialog)".to_string();
        }
        if names.contains(&"Sidebar") {
            let has_three_rows = regions.iter().any(|r| r.name == "Main" && r.child_count >= 3);
            if has_three_rows {
                return "左导航 + 三段式多维表格 (TopBar + Tabs + Grid)".to_string();
            }
            return "左右双栏工作台 (248px Sidebar + 自适应 Main)".to_string();
        }
        return "水平分栏容器 (Flex Row)".to_string();
    }
    if module_layout == "vertical" {
        return "垂直栈式容器 (Flex Column)".to_string();
    }
    "绝对定位画布 (Freeform Canvas)".to_string()
}

fn build_dsl_tree(modules: &[OpDslModule]) -> String {
    let mut picks: Vec<&OpDslModule> = Vec::new();
    for preferred in ["Login", "App · Doc", "Share", "Bitable"] {
        if let Some(m) = modules.iter().find(|m| m.name == preferred) {
            picks.push(m);
        }
    }
    if picks.is_empty() {
        picks.extend(modules.iter().take(3));
    } else if picks.len() < 3 {
        for m in modules {
            if picks.len() >= 3 {
                break;
            }
            if !picks.iter().any(|p| p.id == m.id) {
                picks.push(m);
            }
        }
    }

    let mut out = String::new();
    for m in picks.into_iter().take(3) {
        let _ = writeln!(
            out,
            "Frame[{}] {}({} x {})",
            m.name, m.layout, m.width, m.height
        );
        let r_len = m.regions.len();
        for (ri, r) in m.regions.iter().enumerate() {
            let branch = if ri + 1 == r_len { "`-" } else { "|-" };
            let prefix = if ri + 1 == r_len { "   " } else { "|  " };
            let mut meta = format!("{} x {}", r.width, r.height);
            if let Some(g) = r.gap {
                let _ = write!(meta, ", gap={g:.0}");
            }
            let _ = writeln!(
                out,
                "  {branch} {} {}({meta}, {} kids)",
                r.name, r.layout, r.child_count
            );
            if m.name == "App · Doc" && r.name == "Main" && !r.children.is_empty() {
                let c_len = r.children.len();
                for (ci, c) in r.children.iter().enumerate() {
                    let c_branch = if ci + 1 == c_len { "`-" } else { "|-" };
                    let _ = writeln!(
                        out,
                        "  {prefix}   {c_branch} {} {}({} x {})",
                        c.name, c.layout, c.width, c.height
                    );
                }
            }
        }
    }
    out.trim_end().to_string()
}

/// Decompose an OpenPencil `.op` document into its structural modules, inferred layout regions,
/// and compact `.op` DSL hierarchy tree (100% offline, pure Rust).
pub fn analyze_op_dsl(doc: &OpDocument, source_label: &str) -> OpDslAnalysis {
    let mut modules = Vec::new();
    let mut layout_counts: BTreeMap<String, usize> = BTreeMap::new();
    for page in &doc.pages {
        count_layouts_recursive(&page.children, &mut layout_counts);
        for (idx, node) in page.children.iter().enumerate() {
            let regions: Vec<OpDslRegion> = node
                .children
                .iter()
                .enumerate()
                .map(|(i, c)| build_dsl_region(c, i, 1, false))
                .collect();
            let layout = format_op_layout(node.layout).to_string();
            let layout_pattern = classify_layout_pattern(&layout, &regions);
            let name = clean_op_node_name(node.name.as_deref())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("Module {}", idx + 1));
            modules.push(OpDslModule {
                id: node.id.clone(),
                name,
                page_name: page.name.clone(),
                layout,
                width: format_op_size(node.width.as_ref()),
                height: format_op_size(node.height.as_ref()),
                layout_pattern,
                node_count: node.subtree_count(),
                regions,
            });
        }
    }
    let dsl_tree = build_dsl_tree(&modules);
    let variables: Vec<String> = doc.variables.keys().cloned().collect();
    OpDslAnalysis {
        document_name: doc.name.clone(),
        source_label: if source_label.trim().is_empty() {
            doc.name.clone()
        } else {
            source_label.to_string()
        },
        page_count: doc.pages.len(),
        module_count: modules.len(),
        total_nodes: doc.total_node_count(),
        variable_count: variables.len(),
        variables,
        layout_counts,
        modules,
        dsl_tree,
    }
}

/// Synthesize a concise AI Q&A answer explaining the modules and DSL layout structure
/// of an `.op` design file.
pub fn answer_op_dsl_question(doc: &OpDocument, source_label: &str, _question: &str) -> String {
    let a = analyze_op_dsl(doc, source_label);
    let h_cnt = a.layout_counts.get("horizontal").copied().unwrap_or(0);
    let v_cnt = a.layout_counts.get("vertical").copied().unwrap_or(0);
    let mut out = String::new();
    let _ = writeln!(out, "### OpenPencil .op DSL 模块与布局解析（{}）", a.source_label);
    let _ = writeln!(
        out,
        "解析 **{} 个页面模块** · **{} 个矢量节点** · **{} 个变量**（horizontal {} / vertical {}）：",
        a.module_count, a.total_nodes, a.variable_count, h_cnt, v_cnt
    );
    if a.modules.len() > 4 {
        let mut grouped: BTreeMap<String, Vec<&OpDslModule>> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        for m in &a.modules {
            let sig = format!(
                "{}|{}",
                m.layout_pattern,
                m.regions
                    .iter()
                    .take(2)
                    .map(|r| format!("{}({})", r.name, r.width))
                    .collect::<Vec<_>>()
                    .join(" + ")
            );
            if !grouped.contains_key(&sig) {
                order.push(sig.clone());
            }
            grouped.entry(sig).or_default().push(m);
        }
        for sig in order {
            let group = &grouped[&sig];
            let titles = group
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            let (pattern, regions) = sig.split_once('|').unwrap_or((&sig, ""));
            let _ = writeln!(out, "- **{titles}**：{pattern} → `{regions}`");
        }
    } else {
        for m in &a.modules {
            let region_summary = if m.regions.is_empty() {
                format!("{} nodes", m.node_count)
            } else {
                m.regions
                    .iter()
                    .take(3)
                    .map(|r| format!("{}({})", r.name, r.width))
                    .collect::<Vec<_>>()
                    .join(" + ")
            };
            let _ = writeln!(
                out,
                "- **{}**（{} · {}×{}）：{} → `{}`",
                m.name, m.layout, m.width, m.height, m.layout_pattern, region_summary
            );
        }
    }
    if !a.dsl_tree.is_empty() {
        let _ = writeln!(out, "```dsl\n{}\n```", a.dsl_tree);
    }
    out.trim_end().to_string()
}

/// Formats an `OpDocument` into the canonical fenced Markdown block used inside
/// OpenLark Cloud Docs (` ```openpencil\n<json>\n``` `).
pub fn format_openpencil_markdown_block(doc: &OpDocument) -> Result<String, String> {
    let json_body = doc.to_op_json_pretty()?;
    Ok(format!("```openpencil\n{json_body}\n```"))
}

/// Extracts all valid `OpDocument` payloads from fenced ` ```openpencil ` blocks in Markdown.
pub fn extract_openpencil_blocks_from_markdown(markdown: &str) -> Vec<OpDocument> {
    let mut docs = Vec::new();
    let mut in_block = false;
    let mut buf = String::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        if !in_block {
            if trimmed == "```openpencil" || trimmed.starts_with("```openpencil ") {
                in_block = true;
                buf.clear();
            }
        } else if trimmed == "```" {
            in_block = false;
            if let Ok(doc) = OpDocument::from_op_json(buf.trim()) {
                docs.push(doc);
            }
            buf.clear();
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    docs
}

/// Extracts referenced stored design IDs from Markdown via either:
/// 1. `x-openlark-design-id` in an embedded ```` ```openpencil ```` block's `extra` metadata, or
/// 2. `/designs/<id>` references in the Markdown text.
pub fn extract_design_refs_from_markdown(markdown: &str) -> Vec<u64> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();

    for doc in extract_openpencil_blocks_from_markdown(markdown) {
        if let Some(id) = doc.extra.get("x-openlark-design-id").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        }) {
            if seen.insert(id) {
                ids.push(id);
            }
        }
    }

    let mut rest = markdown;
    while let Some(pos) = rest.find("/designs/") {
        let after = &rest[pos + "/designs/".len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(id) = digits.parse::<u64>() {
            if id > 0 && seen.insert(id) {
                ids.push(id);
            }
        }
        rest = after;
    }

    ids
}

/// Deterministic offline Built-in Harness generator & refiner.
///
/// When `base` is `None` (or `replace` mode is requested), builds a tailored starter `.op`
/// document from prompt intent keywords. When `base` is `Some(doc)`, clones the document and
/// appends a prompt-driven frame/card section on `page_idx` while preserving existing nodes.
pub fn generate_op_design_offline(
    base: Option<&OpDocument>,
    prompt: &str,
    page_idx: usize,
) -> (OpDocument, String) {
    let trimmed = prompt.trim();
    let low = trimmed.to_ascii_lowercase();

    let accent = if low.contains("green") || low.contains("success") || low.contains("绿") {
        "#00B42A"
    } else if low.contains("red") || low.contains("danger") || low.contains("alert") || low.contains("红") {
        "#F54A45"
    } else if low.contains("orange") || low.contains("warm") || low.contains("橙") {
        "#FF8800"
    } else if low.contains("purple") || low.contains("violet") || low.contains("紫") {
        "#7F3BF5"
    } else {
        "$primary"
    };
    let is_dark = low.contains("dark") || low.contains("暗黑") || low.contains("深色");
    let surface_bg = if is_dark { "#161B22" } else { "$canvas" };
    let heading_fg = if is_dark { "#F0F6FC" } else { "$text" };
    let body_fg = if is_dark { "#8B949E" } else { "$text-secondary" };

    let chosen_template = if low.contains("mobile") || low.contains("ios") || low.contains("手机") || low.contains("移动") {
        OpTemplateKind::MobileScreen
    } else if low.contains("landing") || low.contains("hero") || low.contains("官网") || low.contains("首页") {
        OpTemplateKind::LandingHero
    } else if low.contains("arch") || low.contains("diagram") || low.contains("架构") || low.contains("拓扑") {
        OpTemplateKind::ArchitectureDiagram
    } else if low.contains("kit") || low.contains("token") || low.contains("组件") || low.contains("规范") {
        OpTemplateKind::ComponentKit
    } else {
        OpTemplateKind::UiCard
    };

    let Some(existing) = base else {
        let mut doc = create_starter_op_doc(chosen_template);
        if !trimmed.is_empty() {
            let short_title: String = trimmed.chars().take(48).collect();
            doc.name = short_title.clone();
            if is_dark {
                doc.set_variable("canvas", OpVariable::color("#0D1117"));
                doc.set_variable("surface", OpVariable::color("#161B22"));
                doc.set_variable("border", OpVariable::color("#30363D"));
                doc.set_variable("text", OpVariable::color("#F0F6FC"));
                doc.set_variable("text-secondary", OpVariable::color("#8B949E"));
            }
            if accent != "$primary" {
                doc.set_variable("primary", OpVariable::color(accent));
            }
            let _ = append_harness_section(
                &mut doc,
                0,
                &short_title,
                trimmed,
                surface_bg,
                heading_fg,
                body_fg,
                accent,
            );
        }
        let summary = format!(
            "Generated '{}' from built-in template '{}' ({} nodes)",
            doc.name,
            chosen_template.slug(),
            doc.total_node_count()
        );
        return (doc, summary);
    };

    let mut doc = existing.clone();
    if doc.variables.is_empty() {
        add_standard_tokens(&mut doc);
    }
    let target_page = page_idx.min(doc.pages.len().saturating_sub(1));
    let heading = if trimmed.is_empty() {
        "AI Generated Section".to_string()
    } else {
        trimmed.chars().take(44).collect()
    };
    let added_id = append_harness_section(
        &mut doc,
        target_page,
        &heading,
        if trimmed.is_empty() {
            "Structured layout section created by OpenLark Built-in Harness."
        } else {
            trimmed
        },
        surface_bg,
        heading_fg,
        body_fg,
        accent,
    );
    let summary = format!(
        "Added built-in Harness section '{}' ({added_id}) on page {} ({} total nodes)",
        heading,
        target_page,
        doc.total_node_count()
    );
    (doc, summary)
}

#[allow(clippy::too_many_arguments)]
fn append_harness_section(
    doc: &mut OpDocument,
    page_idx: usize,
    heading: &str,
    prompt_body: &str,
    surface_bg: &str,
    heading_fg: &str,
    body_fg: &str,
    accent: &str,
) -> String {
    let rects = compute_scene_rects(doc, page_idx);
    let next_y = rects
        .iter()
        .map(|r| r.y + r.height)
        .fold(24.0_f32, f32::max);
    let base_y = if rects.is_empty() { 24.0 } else { next_y + 28.0 };

    let sec_id = doc.next_unique_id(page_idx, "ai-sec");
    let title_id = format!("{sec_id}-title");
    let desc_id = format!("{sec_id}-desc");
    let cta_id = format!("{sec_id}-cta");
    let cta_lbl_id = format!("{sec_id}-cta-lbl");

    let mut section = OpNode::frame(sec_id.clone(), heading, 420.0, 176.0);
    section.x = Some(24.0);
    section.y = Some(base_y);
    section.layout = Some(OpLayout::Vertical);
    section.gap = Some(12.0);
    section.padding = Some(OpPadding::Uniform(20.0));
    section.corner_radius = Some(OpCornerRadius::Uniform(12.0));
    section.fill = vec![OpFill::solid(surface_bg)];
    section.stroke = Some(OpStroke::solid("$border", 1.0));

    let mut title_node = OpNode::text(title_id, "Section Heading", heading, 18.0, heading_fg);
    title_node.font_weight = Some(700);

    let desc_text: String = prompt_body.chars().take(140).collect();
    let desc_node = OpNode::text(desc_id, "Section Description", desc_text, 13.0, body_fg);

    let mut cta = OpNode::frame(cta_id, "Primary Action", 148.0, 36.0);
    cta.layout = Some(OpLayout::Horizontal);
    cta.justify_content = Some("center".to_string());
    cta.align_items = Some("center".to_string());
    cta.corner_radius = Some(OpCornerRadius::Uniform(8.0));
    cta.fill = vec![OpFill::solid(accent)];
    cta.extra
        .insert("role".to_string(), Value::String("button".to_string()));
    let mut cta_lbl = OpNode::text(cta_lbl_id, "CTA Label", "Continue", 13.0, "#FFFFFF");
    cta_lbl.font_weight = Some(600);
    cta.children.push(cta_lbl);

    section.children = vec![title_node, desc_node, cta];
    let _ = doc.add_node(page_idx, None, section);
    sec_id
}

/// Summary metadata for a stored OpenPencil design returned by `GET /api/designs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignSummary {
    pub id: u64,
    pub workspace_id: u64,
    pub owner_id: u64,
    pub title: String,
    pub version: u64,
    pub page_count: usize,
    pub node_count: usize,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Full stored OpenPencil design record returned by `GET/POST/PUT /api/designs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignRecord {
    pub id: u64,
    pub workspace_id: u64,
    pub owner_id: u64,
    pub title: String,
    pub op_json: String,
    pub version: u64,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Historical version entry for a stored OpenPencil design.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignVersionSummary {
    pub id: u64,
    pub design_id: u64,
    pub version: u64,
    pub title: String,
    pub author_name: String,
    pub summary: String,
    pub created_at: String,
}

/// Metadata describing a built-in OpenPencil starter template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignTemplateInfo {
    pub kind: String,
    pub name: String,
    pub description: String,
    pub page_count: usize,
    pub node_count: usize,
}

/// Response from `POST /api/docs/{doc_id}/embed/openpencil`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignEmbedResponse {
    pub doc_id: u64,
    pub design_id: Option<u64>,
    pub name: String,
    pub page: usize,
    pub page_count: usize,
    pub node_count: usize,
    pub svg: String,
    pub markdown_block: String,
}

/// Response from `GET /api/designs/{id}/code`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignCodeResponse {
    pub design_id: u64,
    pub page: usize,
    pub target: String,
    pub code: String,
}

/// Response from `GET /api/designs/{id}/lint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignLintResponse {
    pub design_id: u64,
    pub page: usize,
    pub issue_count: usize,
    pub issues: Vec<OpLintIssue>,
}

/// Redacted view of the workspace's Built-in AI Harness configuration (`GET/PUT /api/ai/harness/config`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigView {
    pub base_url: String,
    pub model: String,
    pub temperature: f32,
    pub system_prompt: String,
    pub has_api_key: bool,
    pub api_key_masked: Option<String>,
    pub updated_at: Option<String>,
}

/// Request payload for `PUT /api/ai/harness/config`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigUpdate {
    pub base_url: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
}

/// Request payload for `POST /api/designs/{id}/ai-generate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignAiGenerateRequest {
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// Response from `POST /api/designs/{id}/ai-generate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignAiGenerateResponse {
    pub design: DesignRecord,
    pub engine: String,
    pub summary: String,
    pub svg: String,
}

// ---------------------------------------------------------------------------
// Internal Formatting Helpers
// ---------------------------------------------------------------------------

fn fmt_f32(v: f32) -> String {
    if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn sanitize_css_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        "node".to_string()
    } else {
        out
    }
}

fn to_pascal_ident(raw: &str) -> String {
    let mut out = String::new();
    let mut upper_next = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if upper_next {
                out.push(ch.to_ascii_uppercase());
                upper_next = false;
            } else {
                out.push(ch);
            }
        } else {
            upper_next = true;
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("OpenPencilPage{out}")
    } else {
        out
    }
}

#[cfg(test)]
mod render_tests;
