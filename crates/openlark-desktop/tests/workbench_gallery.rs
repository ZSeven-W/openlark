//! Opt-in capture of the native Jian workbench, with no cloud or file-picker IO.
//! Set OPENLARK_GALLERY to a disposable output directory and run this test with
//! --ignored --nocapture. Set OPENLARK_GALLERY_DARK=0 to omit the dark pass.
use jian_kit::ThemeMode;
use jian_ui::{Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::{hosted, hub::notebooks, project, WorkspaceSnapshot};
use openlark_ui::OpenLarkAppView;
use serde_json::{json, Value};
use std::{collections::BTreeMap, env, fmt::Write as _, fs, path::PathBuf};

const SECTIONS: [&str; 16] = [
    "palette",
    "vault",
    "knowledge",
    "references",
    "automation",
    "delivery",
    "formats",
    "continuity",
    "notebooks",
    "studio",
    "codegraph",
    "media",
    "agents",
    "teams",
    "quality",
    "evolution",
];
const QUESTION: &str = "验收门槛";

fn fixture() -> (WorkspaceSnapshot, String) {
    let mut s = hosted::workspace(None, "林澈".into(), "2026-12-01".into());
    s.workspaces[0].name = "星河项目".into();
    let mut books = notebooks::Library::default();
    let book = books.create("星河项目 · 发布评审", "team").unwrap();
    for (i, (name, author, body)) in [
        (
            "发布验收规范",
            "林澈",
            "验收门槛为 3 项测试全部通过。详见 [[权限撤销记录]]。",
        ),
        (
            "权限撤销记录",
            "陈可",
            "验收门槛要求撤销后旧会话不能读取资料。",
        ),
        ("交付计划", "周宁", "先向研发组开放，审批后再逐步扩大范围。"),
        (
            "发布评审纪要",
            "林澈",
            "通过验收门槛后，复核 [[交付计划]] 与数据同步状态。",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = project::add_note(&mut s, None, name, body);
        let doc = s.docs.last_mut().unwrap();
        doc.creator_name = author.into();
        doc.updated_at = format!("2026-12-{}", 28 - i);
        doc.pinned = i < 2;
        doc.starred = i == 0;
        s.visits
            .insert(id, 1_798_527_600_000 - i as u64 * 3_600_000);
        books.get_mut(&book).unwrap().attach(&s, 1, id).unwrap();
    }
    books.write(&mut s, 1).unwrap();
    (s, book)
}

struct Gallery {
    host: WgpuWindowHost,
    view: Entity<OpenLarkAppView>,
    width: u32,
    height: u32,
    theme: &'static str,
}

impl Gallery {
    fn new(width: u32, height: u32, dark: bool) -> Self {
        let (snapshot, book) = fixture();
        let mut host = WgpuWindowHost::new_offscreen(width, height, 1.).unwrap();
        let view = OpenLarkAppView::spawn_initial(host.app_mut(), None, Some(snapshot));
        host.mount_root_view(&view);
        host.update_entity(&view, |v, cx| {
            v.theme_mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            v.workbench.set("hub-query", QUESTION);
            v.workbench.evidence = notebooks::recall(&v.snapshot, 1, &book, QUESTION, 5);
            v.workbench.notebook = book;
            // Start from the same page even on compact hosts without a Home rail.
            v.go_project("palette", cx);
        });
        host.render_offscreen_rgba8().unwrap();
        Self {
            host,
            view,
            width,
            height,
            theme: if dark { "dark" } else { "light" },
        }
    }

    fn click(&mut self, id: &str, want: &str) -> Result<(), String> {
        let rect = self
            .host
            .window()
            .element_bounds(&id.to_owned().into())
            .ok_or_else(|| format!("{id} is missing"))?;
        let pt = rect.origin + rect.size * 0.5;
        if !(0.0..self.width as f32).contains(&pt.x) || !(0.0..self.height as f32).contains(&pt.y) {
            return Err(format!("{id} outside viewport at {pt:?}"));
        }
        self.host.mouse_move(pt, Modifiers::empty());
        self.host
            .mouse_down(pt, MouseButton::Left, Modifiers::empty(), 1);
        self.host
            .mouse_up(pt, MouseButton::Left, Modifiers::empty());
        self.host.render_offscreen_rgba8().unwrap();
        let actual = self.host.read_entity(&self.view, |v| v.workbench.section);
        if actual != want {
            return Err(format!("{id} selected {actual}, expected {want}"));
        }
        Ok(())
    }

    fn capture(&mut self, name: &str, tsv: &mut String) -> (Vec<u8>, Value) {
        self.host
            .mouse_move(Point2D::new(self.width as f32 - 2., 2.), Modifiers::empty());
        self.host.render_offscreen_rgba8().unwrap();
        let (_, pixels) = self.host.render_offscreen_rgba8().unwrap();
        let window = self.host.window();
        let accessibility = window.build_a11y_tree_update();
        let mut elements = BTreeMap::new();
        let mut keyed: Vec<_> = window.all_element_bounds().iter().collect();
        keyed.sort_by_cached_key(|(key, _)| key.stable_key());
        for (key, rect) in keyed {
            let id = key.stable_key();
            let (x, y) = (rect.origin.x, rect.origin.y);
            let (w, h) = (rect.size.x, rect.size.y);
            let (cx, cy) = (x + w * 0.5, y + h * 0.5);
            let hit = window
                .hitboxes()
                .iter()
                .find(|hb| hb.element_id.as_ref() == Some(key));
            let visible = w > 0.
                && h > 0.
                && x + w > 0.
                && y + h > 0.
                && x < self.width as f32
                && y < self.height as f32;
            let overflow = x < -0.5 || x + w > self.width as f32 + 0.5;
            let cursor = hit
                .and_then(|hb| hb.cursor.as_ref())
                .map(|c| format!("{c:?}"))
                .unwrap_or_default();
            // AccessKit doesn't retain the Jian key. Join labeled nodes with
            // their exact layout rectangle, never with nearby text or values.
            let node = accessibility.nodes.iter().find_map(|(_, node)| {
                let r = node.bounds()?;
                (node.label().is_some()
                    && (r.x0 as f32 - x).abs() < 0.01
                    && (r.y0 as f32 - y).abs() < 0.01
                    && (r.x1 as f32 - (x + w)).abs() < 0.01
                    && (r.y1 as f32 - (y + h)).abs() < 0.01)
                    .then_some(node)
            });
            let role = node.map(|n| format!("{:?}", n.role())).unwrap_or_default();
            let label = node
                .and_then(|n| n.label())
                .unwrap_or_default()
                .replace(['\t', '\n', '\r'], " ");
            writeln!(tsv,"{name}\t{id}\t{x:.2}\t{y:.2}\t{w:.2}\t{h:.2}\t{cx:.2}\t{cy:.2}\t{}\t{cursor}\t{visible}\t{overflow}\t{role}\t{label}",hit.is_some()).unwrap();
            // Text layout boxes alone cannot catch a shifted CJK baseline. On
            // flat buttons compare painted ink to the interior background.
            let ink = if matches!(
                id.as_str(),
                "nb-ask"
                    | "nb-new"
                    | "daily-today"
                    | "shortcut-import"
                    | "layout-0-0"
                    | "nb-workspace"
            ) && visible
                && !overflow
                && y >= 58.
                && y + h <= self.height as f32
            {
                let delta = ink_offset(&pixels, self.width, [x, y, w, h])
                    .unwrap_or_else(|| panic!("missing ink: {name} {id}"));
                assert!(
                    delta[1].abs() <= 1.5,
                    "vertical misalignment: {name} {id} {delta:?}"
                );
                Some(delta)
            } else {
                None
            };
            elements.insert(
                id,
                json!({"x":x,"y":y,"width":w,"height":h,"center":[cx,cy],
                "interactive":hit.is_some(),"cursor":cursor,"intersectsViewport":visible,
                "label":label,"role":role,
                "inkOffset":ink,"horizontalOverflow":overflow}),
            );
        }
        let hitboxes: Vec<_> = window
            .hitboxes()
            .iter()
            .map(|hb| {
                let r = hb.bounds;
                json!({"id":hb.element_id.as_ref().map(|id|id.stable_key()),"x":r.origin.x,
                "y":r.origin.y,"width":r.size.x,"height":r.size.y,"order":hb.paint_order})
            })
            .collect();
        (pixels, json!({"elements":elements,"hitboxes":hitboxes}))
    }
}

#[test]
#[ignore = "requires an offscreen GPU and OPENLARK_GALLERY output directory"]
fn workbench_gallery() {
    let output = PathBuf::from(env::var_os("OPENLARK_GALLERY").expect("set OPENLARK_GALLERY"));
    assert!(!output.as_os_str().is_empty());
    let mut pages = Vec::new();
    let mut failures = Vec::new();
    let mut tsv = String::from("image\tid\tx\ty\twidth\theight\tcenter_x\tcenter_y\thitbox\tcursor\tintersects_viewport\thorizontal_overflow\trole\tlabel\n");
    let skip_dark = env::var("OPENLARK_GALLERY_DARK").as_deref() == Ok("0");
    for dark in [false, true] {
        if dark && skip_dark {
            break;
        }
        for (width, height) in [(1440, 900), (700, 900)] {
            let mut g = Gallery::new(width, height, dark);
            let folder = format!("{}-{width}x{height}", g.theme);
            fs::create_dir_all(output.join(&folder)).unwrap();
            for (index, section) in SECTIONS.into_iter().enumerate() {
                let nav = format!("project-section-{section}");
                let name = format!("{folder}/{:02}-{section}", index + 1);
                let mut fallback = false;
                let mut targets = vec![];
                if index == 8 {
                    targets.push("project-switch-group");
                }
                targets.push(nav.as_str());
                let mut controls = vec![];
                for id in targets {
                    // Compact navigation closes after each click, including
                    // the group switch. Open it afresh before the next target.
                    let opened = if width < 760 {
                        controls.push("project-menu");
                        let current = g.host.read_entity(&g.view, |v| v.workbench.section);
                        g.click("project-menu", current)
                    } else {
                        Ok(())
                    };
                    controls.push(id);
                    if let Err(problem) = opened.and_then(|()| g.click(id, section)) {
                        // Retain a real render for diagnosis even if navigation is broken.
                        // The manifest identifies these frames and the test still fails.
                        failures.push(format!("{name}: {problem}"));
                        fallback = true;
                        g.host
                            .update_entity(&g.view, |v, cx| v.go_project(section, cx));
                        g.host.render_offscreen_rgba8().unwrap();
                    }
                }
                let image = format!("{name}.png");
                let (pixels, bounds) = g.capture(&image, &mut tsv);
                assert_eq!(
                    g.host.read_entity(&g.view, |v| v.workbench.section),
                    section
                );
                image::save_buffer(
                    output.join(&image),
                    &pixels,
                    width,
                    height,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                fs::write(
                    output.join(format!("{name}.json")),
                    serde_json::to_vec_pretty(&bounds).unwrap(),
                )
                .unwrap();
                pages.push(json!({"image":image,"section":section,"theme":g.theme,"width":width,
                    "height":height,"navigation":controls,"fallback":fallback,"bounds":format!("{name}.json")}));
                println!("{image}");
            }
            fs::write(output.join("bounds.tsv"), &tsv).unwrap();
            let report = json!({"pages":pages, "navigationFailures":failures,
                "coordinates":"1x, top left, logical pixels. Centers are layout centers, not glyph baselines."});
            fs::write(
                output.join("manifest.json"),
                serde_json::to_vec_pretty(&report).unwrap(),
            )
            .unwrap();
        }
    }
    assert!(
        failures.is_empty(),
        "Navigation failures:\n{}",
        failures.join("\n")
    );
}

fn ink_offset(pixels: &[u8], width: u32, rect: [f32; 4]) -> Option<[f32; 2]> {
    let [x, y, w, h] = rect.map(|n| n.round() as usize);
    if w < 16 || h < 16 {
        return None;
    }
    let level = |a: usize, b: usize| {
        let i = 4 * ((b + y) * width as usize + a + x);
        pixels[i..i + 3].iter().copied().map(i32::from).sum::<i32>()
    };
    let bg = level(3, h / 2);
    let (mut l, mut r, mut t, mut b) = (w, 0, h, 0);
    for iy in 4..h - 4 {
        for ix in 3..w - 3 {
            if (level(ix, iy) - bg).abs() > 225 {
                l = l.min(ix);
                r = r.max(ix);
                t = t.min(iy);
                b = b.max(iy);
            }
        }
    }
    (l <= r).then_some([
        ((l + r + 1) as f32 - w as f32) * 0.5,
        ((t + b + 1) as f32 - h as f32) * 0.5,
    ])
}
