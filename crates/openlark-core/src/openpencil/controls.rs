//! Form controls drawn from plain shapes.
//!
//! A switch or select is one node in the document. [`control_parts`] turns it
//! into the rectangles, icons, and text both painters already know, in paint
//! order and in page coordinates.

use serde_json::{Map, Value};

use super::style::{number, OpColor, OpNodeStyle, OpPaint, OpStrokeAlign, OpStrokeStyle};
use super::text::{estimate_width, OpTextRun, OpTextStyle};
use super::{OpNodeKind, ResolvedOpNode};

const ACTIVE: OpColor = OpColor::rgb(0x33, 0x70, 0xFF);
const TRACK: OpColor = OpColor::rgb(0xD0, 0xD3, 0xD9);
const INK: OpColor = OpColor::rgb(0x1F, 0x23, 0x29);
const MUTED: OpColor = OpColor::rgb(0x8F, 0x95, 0x9E);
const WHITE: OpColor = OpColor::rgb(0xFF, 0xFF, 0xFF);
const LABEL: f32 = 14.0;

struct Parts<'a> {
    host: &'a ResolvedOpNode,
    props: &'a Map<String, Value>,
    out: Vec<ResolvedOpNode>,
}

pub fn control_parts(node: &ResolvedOpNode) -> Vec<ResolvedOpNode> {
    let Some(props) = &node.style.control else {
        return Vec::new();
    };
    let mut parts = Parts {
        host: node,
        props,
        out: Vec::new(),
    };
    match node.kind.as_str() {
        "switch" => parts.switch(),
        "checkbox" => parts.checkbox(),
        "slider" => parts.slider(),
        "progress" => parts.progress(),
        "radio_group" => parts.radio_group(),
        "tabs" => parts.tabs(),
        kind => parts.field(kind),
    }
    parts.out
}

impl Parts<'_> {
    fn text(&self, key: &str) -> Option<&str> {
        self.props
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    }

    fn flag(&self, key: &str) -> bool {
        self.props
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn label_ink(&self) -> OpColor {
        self.host.style.page_ink.unwrap_or(INK)
    }

    /// The authored fill accents an active control.
    fn active(&self) -> OpColor {
        self.host
            .style
            .ink()
            .filter(|color| color.a > 0.0)
            .unwrap_or(ACTIVE)
    }

    fn push(&mut self, kind: OpNodeKind, [x, y, width, height]: [f32; 4], style: OpNodeStyle) {
        self.out.push(ResolvedOpNode {
            id: format!("{}::{}", self.host.id, self.out.len()),
            name: String::new(),
            kind,
            x,
            y,
            width,
            height,
            corner_radius: style.radii[0],
            fill_hex: None,
            stroke_hex: None,
            stroke_width: 0.0,
            text: None,
            path_d: None,
            style: Box::new(style),
            ..self.host.clone()
        });
    }

    fn shape(
        &mut self,
        bounds: [f32; 4],
        radius: f32,
        fill: Option<OpColor>,
        stroke: Option<(OpColor, f32)>,
    ) {
        self.push(
            OpNodeKind::Rectangle,
            bounds,
            OpNodeStyle {
                fills: fill.map(OpPaint::Solid).into_iter().collect(),
                stroke: stroke.map(|(color, width)| OpStrokeStyle {
                    color,
                    sides: [width; 4],
                    align: OpStrokeAlign::Inside,
                    dash: Vec::new(),
                }),
                radii: [radius; 4],
                ..OpNodeStyle::default()
            },
        );
    }

    fn icon(&mut self, name: &str, x: f32, center_y: f32, size: f32, color: OpColor) {
        self.push(
            OpNodeKind::IconFont,
            [x, center_y - size / 2.0, size, size],
            OpNodeStyle {
                fills: vec![OpPaint::Solid(color)],
                icon: Some(("lucide".to_string(), name.to_string())),
                ..OpNodeStyle::default()
            },
        );
    }

    fn label(&mut self, text: &str, x: f32, top: f32, width: f32, size: f32, color: OpColor) {
        let run = OpTextRun {
            start: 0,
            end: text.len(),
            size,
            weight: 400,
            italic: false,
            underline: false,
            strikethrough: false,
            color: None,
        };
        let mut style = OpTextStyle {
            text: text.to_string(),
            runs: vec![run],
            size,
            line_height: 1.2,
            ..OpTextStyle::default()
        };
        style.layout(width, &mut estimate_width);
        self.push(
            OpNodeKind::Text,
            [x, top, width, size * 1.2],
            OpNodeStyle {
                fills: vec![OpPaint::Solid(color)],
                text: Some(style),
                ..OpNodeStyle::default()
            },
        );
    }

    fn switch(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let on = self.flag("checked");
        let track = if on { self.active() } else { TRACK };
        self.shape([x, y, width, height], height / 2.0, Some(track), None);
        let knob = (height - 4.0).max(2.0);
        let left = if on { x + width - knob - 2.0 } else { x + 2.0 };
        self.shape([left, y + 2.0, knob, knob], knob / 2.0, Some(WHITE), None);
    }

    fn checkbox(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let label = self.text("label").map(str::to_string);
        let side = if label.is_some() {
            height.min(18.0)
        } else {
            width.min(height)
        };
        let top = y + (height - side) / 2.0;
        let on = self.flag("checked");
        let fill = on.then(|| self.active());
        let edge = if on { self.active() } else { TRACK };
        self.shape(
            [x, top, side, side],
            4.0_f32.min(side / 2.0),
            fill,
            Some((edge, 1.5)),
        );
        if on {
            self.icon(
                "check",
                x + side * 0.12,
                top + side / 2.0,
                side * 0.76,
                WHITE,
            );
        }
        if let Some(label) = label {
            let left = x + side + 8.0;
            let room = (x + width - left).max(estimate_width(&label, "", LABEL, 400, false));
            self.label(
                &label,
                left,
                y + (height - LABEL * 1.2) / 2.0,
                room,
                LABEL,
                self.label_ink(),
            );
        }
    }

    /// Share of the range the value covers.
    fn fraction(&self) -> f32 {
        let min = number(self.props, "min").unwrap_or(0.0);
        let max = number(self.props, "max").unwrap_or(100.0);
        let value = number(self.props, "value").unwrap_or(min);
        if max > min {
            ((value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn slider(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let (center, filled) = (y + height / 2.0, width * self.fraction());
        self.shape([x, center - 2.0, width, 4.0], 2.0, Some(TRACK), None);
        let active = self.active();
        if filled > 0.0 {
            self.shape([x, center - 2.0, filled, 4.0], 2.0, Some(active), None);
        }
        let knob = height.clamp(10.0, 16.0);
        let left = (x + filled - knob / 2.0).clamp(x, (x + width - knob).max(x));
        self.shape(
            [left, center - knob / 2.0, knob, knob],
            knob / 2.0,
            Some(WHITE),
            Some((active, 2.0)),
        );
    }

    fn progress(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        self.shape([x, y, width, height], height / 2.0, Some(TRACK), None);
        let (left, filled) = if self.flag("indeterminate") {
            (x + width * 0.325, width * 0.35)
        } else {
            (x, width * self.fraction())
        };
        if filled > 0.0 {
            let active = self.active();
            self.shape(
                [left, y, filled, height],
                height.min(filled) / 2.0,
                Some(active),
                None,
            );
        }
    }

    /// `(label, value)` for each option, which may be a bare string.
    fn options(&self) -> Vec<(String, String)> {
        let list = ["options", "items", "tabs"]
            .iter()
            .find_map(|key| self.props.get(*key).and_then(Value::as_array));
        list.into_iter()
            .flatten()
            .filter_map(|option| {
                if let Some(text) = option.as_str() {
                    return Some((text.to_string(), text.to_string()));
                }
                let value = option.get("value").and_then(Value::as_str);
                let label = option.get("label").and_then(Value::as_str).or(value)?;
                Some((label.to_string(), value.unwrap_or(label).to_string()))
            })
            .collect()
    }

    fn radio_group(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let options = self.options();
        let selected = self.text("value").map(str::to_string);
        let row = (height / options.len().max(1) as f32).min(28.0);
        let active = self.active();
        for (index, (label, value)) in options.iter().enumerate() {
            let center = y + row * (index as f32 + 0.5);
            let on = selected.as_deref() == Some(value);
            let edge = if on { active } else { TRACK };
            self.shape([x, center - 8.0, 16.0, 16.0], 8.0, None, Some((edge, 1.5)));
            if on {
                self.shape([x + 4.0, center - 4.0, 8.0, 8.0], 4.0, Some(active), None);
            }
            self.label(
                label,
                x + 24.0,
                center - LABEL * 0.6,
                (width - 24.0).max(1.0),
                LABEL,
                self.label_ink(),
            );
        }
    }

    fn tabs(&mut self) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let options = self.options();
        let bar = height.min(40.0);
        self.shape([x, y + bar - 1.0, width, 1.0], 0.0, Some(TRACK), None);
        let selected = self.text("value").map(str::to_string);
        let current = options
            .iter()
            .position(|(_, value)| selected.as_deref() == Some(value))
            .unwrap_or(0);
        let cell = width / options.len().max(1) as f32;
        let active = self.active();
        for (index, (label, _)) in options.iter().enumerate() {
            let left = x + cell * index as f32;
            let text_width = estimate_width(label, "", LABEL, 400, false).min(cell);
            let color = if index == current { active } else { MUTED };
            let top = y + (bar - LABEL * 1.2) / 2.0;
            self.label(
                label,
                left + (cell - text_width) / 2.0,
                top,
                text_width + 2.0,
                LABEL,
                color,
            );
            if index == current {
                self.shape([left, y + bar - 2.0, cell, 2.0], 1.0, Some(active), None);
            }
        }
    }

    /// Text inputs and selects: the authored box, then icon, text, and chevron.
    fn field(&mut self, kind: &str) {
        let ResolvedOpNode {
            x,
            y,
            width,
            height,
            ..
        } = *self.host;
        let mut frame = OpNodeStyle {
            control: None,
            ..(*self.host.style).clone()
        };
        frame.radii = if frame.radii == [0.0; 4] {
            [6.0; 4]
        } else {
            frame.radii
        };
        self.push(OpNodeKind::Rectangle, [x, y, width, height], frame);

        let selected = match self.props.get("value") {
            Some(Value::Number(value)) => Some(value.to_string()),
            _ => self.text("value").map(|value| {
                let named = self
                    .options()
                    .into_iter()
                    .find(|(_, option)| option == value);
                named.map_or_else(|| value.to_string(), |(label, _)| label)
            }),
        };
        let ink = match self.host.style.ink().filter(|fill| fill.a >= 0.5) {
            Some(fill) => fill.contrast(),
            None => self.label_ink(),
        };
        let muted = ink.with_alpha(0.65);
        let color = if selected.is_some() { ink } else { muted };
        let center = y + height / 2.0;
        let mut left = x + 12.0;
        if let Some(icon) = self.text("leadingIcon").map(str::to_string) {
            self.icon(&icon, left, center, 16.0, muted);
            left += 24.0;
        }
        let mut right = x + width - 12.0;
        if kind == "select" {
            self.icon("chevron-down", right - 16.0, center, 16.0, muted);
            right -= 20.0;
        }
        let Some(text) = selected.or_else(|| self.text("placeholder").map(str::to_string)) else {
            return;
        };
        let size = self.host.font_size.min(height.max(1.0));
        let top = if kind == "text_area" {
            y + 10.0
        } else {
            center - size * 0.6
        };
        self.label(&text, left, top, (right - left).max(1.0), size, color);
    }
}
