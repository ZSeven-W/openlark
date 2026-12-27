//! Embedded pixels only. Never resolve file://, remote image URLs or arbitrary host paths.
use super::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::{ImageAdjustments, ImageDrawMode};
use openlark_core::WorkspaceSnapshot;
use std::{cell::RefCell, rc::Rc};

struct Image {
    texture: u64,
    bytes: Vec<u8>,
}
struct Picture(Rc<Image>);

thread_local! {
    static CACHE: RefCell<Vec<(String,Rc<Image>)>>= const {RefCell::new(Vec::new())};
}

pub(crate) fn picture(s: &WorkspaceSnapshot, doc: u64, path: &str) -> Option<Div> {
    let (digest, _) = formats::resource_uri(s, doc, path)?;
    let image = CACHE.with(|key| {
        let mut cache = key.borrow_mut();
        if let Some(i) = cache.iter().position(|(name, _)| name == digest) {
            let entry = cache.remove(i);
            let image = entry.1.clone();
            cache.push(entry);
            return Some(image);
        }
        let bytes = formats::resource(s, doc, path)?;
        let (_, w, h) = openlark_ooxml::docx::inspect_image_info(&bytes)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
            return None;
        }
        let image = Rc::new(Image {
            texture: u64::from_str_radix(digest.get(..16)?, 16).ok()?,
            bytes,
        });
        cache.push((digest.into(), image.clone()));
        while cache.len() > 1
            && cache.iter().map(|(_, i)| i.bytes.len()).sum::<usize>() > 24 * 1024 * 1024
        {
            cache.remove(0);
        }
        Some(image)
    })?;
    Some(div().size_full().child(Picture(image)))
}

impl Element for Picture {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&ElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Percent(1.0),
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&ElementId>,
        _: Rect,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&ElementId>,
        bounds: Rect,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
        painter: &mut dyn Painter,
    ) {
        painter.draw_image_with_options(
            bounds,
            self.0.texture,
            &self.0.bytes,
            ImageDrawMode::Fit,
            ImageAdjustments::default(),
            1.,
            0.,
        );
    }
}
impl IntoElement for Picture {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
