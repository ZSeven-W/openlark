//! Page geometry from jian's flex layout and font shaping.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use jian_core::document::NodeTree;
use jian_core::layout::measure::{MeasureBackend, MeasureRequest, StyledRun};
use jian_core::layout::LayoutEngine;
use jian_ops_schema::node::PenNode;
use openlark_core::openpencil::{
    render_scene_to_svg, resolve_scene, OpDocument, OpNode, OpPage, OpRects, OpSize, OpVariable,
    ResolvedOpNode,
};

use serde_json::Value;

use super::family::{available_family, forget_families};

/// Room given to an artboard that does not say how large it is.
const FALLBACK_ROOT: (f32, f32) = (1200.0, 800.0);
/// Scenes kept between frames: the studio page and the embeds on screen.
const CACHED_SCENES: usize = 12;

/// Artboards whose layout is kept, so a drag only lays out what it changes.
const CACHED_ROOTS: usize = 64;
/// Text widths kept before starting over.
const CACHED_WIDTHS: usize = 20_000;

/// Node ids with boxes relative to their artboard.
type Boxes = Vec<(String, [f32; 4])>;

struct CachedScene {
    page: OpPage,
    variables: BTreeMap<String, OpVariable>,
    fonts: u64,
    nodes: Rc<Vec<ResolvedOpNode>>,
}

thread_local! {
    static MEASURE: Rc<jian_text::JianMeasure> = Rc::new(jian_text::JianMeasure::new());
    static FONTS: Cell<u64> = const { Cell::new(0) };
    static ROOTS: RefCell<Vec<(OpNode, Rc<Boxes>)>> = const { RefCell::new(Vec::new()) };
    static WIDTHS: RefCell<HashMap<u64, f32>> = RefCell::new(HashMap::new());
    static SCENES: RefCell<Vec<CachedScene>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn with_fonts<T>(read: impl FnOnce(&mut jian_text::FontSystem) -> T) -> T {
    MEASURE.with(|measure| measure.with_font_system_mut(read))
}

/// Resolves one page, reusing the previous result while nothing changed.
pub fn resolved_scene(doc: &OpDocument, page_idx: usize) -> Rc<Vec<ResolvedOpNode>> {
    let Some(page) = doc.pages.get(page_idx) else {
        return Rc::new(Vec::new());
    };
    let measure: Rc<dyn MeasureBackend> = MEASURE.with(|measure| Rc::clone(measure) as _);
    let fonts = measure.font_generation();
    if FONTS.replace(fonts) != fonts {
        forget_families();
        ROOTS.with(|roots| roots.borrow_mut().clear());
        WIDTHS.with(|widths| widths.borrow_mut().clear());
    }
    SCENES.with(|scenes| {
        let mut scenes = scenes.borrow_mut();
        let hit = scenes.iter().position(|scene| {
            scene.fonts == fonts && scene.page == *page && scene.variables == doc.variables
        });
        if let Some(at) = hit {
            let scene = scenes.remove(at);
            let nodes = Rc::clone(&scene.nodes);
            scenes.push(scene);
            return nodes;
        }
        let nodes = Rc::new(resolve(doc, page, page_idx, &measure));
        if scenes.len() >= CACHED_SCENES {
            scenes.remove(0);
        }
        scenes.push(CachedScene {
            page: page.clone(),
            variables: doc.variables.clone(),
            fonts,
            nodes: Rc::clone(&nodes),
        });
        nodes
    })
}

/// Exports one page with the layout shown on the canvas.
pub fn scene_svg(doc: &OpDocument, page_idx: usize) -> String {
    render_scene_to_svg(&resolved_scene(doc, page_idx))
}

fn resolve(
    doc: &OpDocument,
    page: &OpPage,
    page_idx: usize,
    measure: &Rc<dyn MeasureBackend>,
) -> Vec<ResolvedOpNode> {
    let mut rects = OpRects::new();
    let mut seen = HashSet::new();
    for root in &page.children {
        // A root jian cannot read keeps the built-in layout.
        layout_root(root, measure, &mut seen, &mut rects);
    }
    resolve_scene(
        doc,
        page_idx,
        &rects,
        &mut |text, family, size, weight, italic| {
            text_width(
                measure.as_ref(),
                text,
                &available_family(family),
                size,
                weight,
                italic,
            )
        },
    )
}

/// Adds the boxes of one artboard, reusing its layout wherever it moves.
fn layout_root(
    root: &OpNode,
    measure: &Rc<dyn MeasureBackend>,
    seen: &mut HashSet<String>,
    out: &mut OpRects,
) {
    let origin = (root.x.unwrap_or(0.0), root.y.unwrap_or(0.0));
    let mut key = root.clone();
    (key.x, key.y) = (None, None);
    let boxes = ROOTS.with(|roots| {
        let mut roots = roots.borrow_mut();
        let entry = match roots.iter().position(|(root, _)| *root == key) {
            Some(at) => roots.remove(at),
            None => {
                if roots.len() >= CACHED_ROOTS {
                    roots.remove(0);
                }
                let boxes = Rc::new(root_boxes(&key, measure).unwrap_or_default());
                (key, boxes)
            }
        };
        let boxes = Rc::clone(&entry.1);
        roots.push(entry);
        boxes
    });
    // An id used by two artboards cannot name both boxes: neither gets one.
    let mut repeated = false;
    for (id, _) in boxes.iter() {
        if !seen.insert(id.clone()) {
            out.remove(id);
            repeated = true;
        }
    }
    if repeated {
        return;
    }
    out.extend(boxes.iter().map(|(id, [x, y, width, height])| {
        (id.clone(), [x + origin.0, y + origin.1, *width, *height])
    }));
}

/// Boxes relative to the artboard, or `None` when jian cannot lay it out.
fn root_boxes(root: &OpNode, measure: &Rc<dyn MeasureBackend>) -> Option<Boxes> {
    let mut value = serde_json::to_value(root).ok()?;
    substitute_families(&mut value);
    let node: PenNode = serde_json::from_value(value).ok()?;
    let mut tree = NodeTree::new();
    tree.insert_subtree(node, None);
    if tree.by_id.len() != count_nodes(root) {
        return None;
    }
    let mut engine = LayoutEngine::with_backend(Rc::clone(measure));
    let top = *engine.build(&tree).ok()?.first()?;
    let fixed = |size: Option<OpSize>, fallback: f32| match size {
        Some(OpSize::Fixed(value)) => value,
        _ => fallback,
    };
    let room = (
        fixed(root.width, FALLBACK_ROOT.0),
        fixed(root.height, FALLBACK_ROOT.1),
    );
    engine.compute(top, room).ok()?;
    tree.by_id
        .iter()
        .map(|(id, key)| {
            let rect = engine.node_rect(*key)?;
            let bounds = [
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ];
            let finite = bounds.iter().all(|value| value.is_finite());
            finite.then(|| (id.clone(), bounds))
        })
        .collect()
}

fn count_nodes(node: &OpNode) -> usize {
    1 + node.children.iter().map(count_nodes).sum::<usize>()
}

/// Measures with the fonts the painter will use.
fn substitute_families(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let is_text = map.get("type").and_then(Value::as_str) == Some("text");
            if is_text || map.contains_key("fontFamily") {
                let family = map
                    .get("fontFamily")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let available = available_family(family).to_string();
                map.insert("fontFamily".to_string(), Value::String(available));
            }
            map.values_mut().for_each(substitute_families);
        }
        Value::Array(items) => items.iter_mut().for_each(substitute_families),
        _ => {}
    }
}

/// Width of one line of interface text in the font the painter will use.
pub(crate) fn line_width(text: &str, family: &str, size: f32, weight: u16) -> f32 {
    let measure = MEASURE.with(Rc::clone);
    text_width(&*measure, text, family, size, weight, false)
}

fn text_width(
    measure: &dyn MeasureBackend,
    text: &str,
    family: &str,
    size: f32,
    weight: u16,
    italic: bool,
) -> f32 {
    use jian_core::layout::measure::FontStyleKind;
    if text.is_empty() {
        return 0.0;
    }
    let mut hasher = DefaultHasher::new();
    (text, family, size.to_bits(), weight, italic).hash(&mut hasher);
    let key = hasher.finish();
    if let Some(width) = WIDTHS.with(|widths| widths.borrow().get(&key).copied()) {
        return width;
    }
    let run = StyledRun {
        text,
        font_family: (!family.is_empty()).then_some(family),
        font_size: size,
        font_weight: weight,
        font_style: if italic {
            FontStyleKind::Italic
        } else {
            FontStyleKind::Normal
        },
        letter_spacing: 0.0,
    };
    let request = MeasureRequest {
        runs: &[run],
        line_height: 0.0,
        max_width: None,
    };
    let width = measure.measure(&request).width;
    WIDTHS.with(|widths| {
        let mut widths = widths.borrow_mut();
        if widths.len() >= CACHED_WIDTHS {
            widths.clear();
        }
        widths.insert(key, width);
    });
    width
}
