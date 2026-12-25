//! Profile photos belong to the active SSO session, never to the saved document.
use jian_ui::{prelude::*, LayoutId, Length, Painter, Style};
use jian_widgets::ImageDrawMode;
use std::sync::Arc;

pub struct Photo {
    pub bytes: Arc<[u8]>,
    pub id: u64,
    pub size: f32,
}
impl Element for Photo {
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
            width: Length::Px(self.size),
            height: Length::Px(self.size),
            flex_shrink: 0.,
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
            self.id,
            &self.bytes,
            ImageDrawMode::Fill,
            Default::default(),
            1.,
            self.size / 2.,
        );
    }
}
impl IntoElement for Photo {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
