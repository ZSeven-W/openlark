//! Optional offscreen capture of the real shared workbench. This never invokes
//! a cloud client, a model, a system voice or an actual repository picker.
//! OPENLARK_DEMO_SHOTS must point to a disposable demo output folder.
use jian_ui::{Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::{
    hosted,
    hub::{media, notebooks::Library},
    project, WorkspaceSnapshot,
};
use openlark_ui::OpenLarkAppView;
use serde_json::{json, Value};
use std::{fmt::Write as _, fs, path::PathBuf};

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;
const QUESTION: &str = "验收门槛";

fn fixture() -> (WorkspaceSnapshot, String) {
    let mut s = hosted::workspace(None, "林澈".into(), "2026-12-01".into());
    s.workspaces[0].name = "星河项目".into();
    let mut library = Library::default();
    let book = library.create("星河项目 · 发布评审", "team").unwrap();
    for (index, (title, author, date, body)) in [
        (
            "发布验收规范 · 12 月修订",
            "林澈",
            "2026-12-28",
            "验收门槛：3 项测试全部通过，覆盖登录、数据同步和权限撤销。",
        ),
        (
            "发布评审纪要 · 11 月旧版",
            "周宁",
            "2026-11-19",
            "验收门槛：2 项测试全部通过，仅检查登录和数据同步。",
        ),
        (
            "权限撤销 · 回归记录",
            "陈可",
            "2026-12-28",
            "撤销项目访问后，旧会话不得再次读取资料。回归验证由陈可负责。",
        ),
        (
            "灰度发布计划",
            "周宁",
            "2026-12-27",
            "首轮开放给研发组，观察错误率与请求耗时，异常则暂停扩容。",
        ),
        (
            "交付清单与责任人",
            "林澈",
            "2026-12-26",
            "发布前由林澈核对验证报告，周宁确认灰度范围，陈可复查权限。",
        ),
        (
            "星河项目 · 里程碑",
            "林澈",
            "2026-12-24",
            "完成资料整理与引用核对，准备上线演练。",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = project::add_note(&mut s, None, title, body);
        let meta = s.docs.last_mut().unwrap();
        meta.creator_name = author.into();
        meta.created_at = date.into();
        meta.updated_at = date.into();
        meta.starred = index == 0;
        meta.pinned = index < 2;
        s.visits
            .insert(id, 1798527600000u64 - index as u64 * 3600000);
        library.get_mut(&book).unwrap().attach(&s, 1, id).unwrap();
    }
    library.write(&mut s, 1).unwrap();
    (s, book)
}

// A synthetic folder picker result. Parsing, graph building, navigation,
// disclosure and follow-up all use the production event and handler paths.
fn repo() -> Value {
    json!({
        "repo":"xinghe","branch":"release","commit":"local","working":true,
        "files":[
            {"path":"src/release.rs","body":concat!(
                "pub fn login() -> bool { true }\n",
                "pub fn sync() -> bool { true }\n",
                "pub fn revoked() -> bool { true }\n",
                "pub fn can_release() -> bool {\n",
                "    login() && sync() && revoked()\n",
                "}\n",
                "pub fn rollout() -> bool { can_release() }\n",
                "#[test]\nfn gate_test(){ assert!(can_release()); }\n",
                "#[test]\nfn rollout_test(){ assert!(rollout()); }\n",
            )},
            {"path":"docs/review.md","body":concat!(
                "# 决策 发布验收\n`can_release`\n",
                "# PR 42 · 补齐撤权测试\n[[决策 发布验收]]\n`gate_test`\n",
                "# 发布 星河\n[[PR 42 · 补齐撤权测试]]\n",
                "# 反馈 权限撤销\n[[发布 星河]]\n",
            )},
        ]
    })
}

struct Demo {
    host: WgpuWindowHost,
    view: Entity<OpenLarkAppView>,
    dir: PathBuf,
    last: Option<(String, Point2D)>,
    number: usize,
    frames: Vec<Value>,
    tsv: String,
}
impl Demo {
    fn new(dir: PathBuf, snapshot: WorkspaceSnapshot) -> Self {
        fs::create_dir_all(&dir).unwrap();
        let mut host = WgpuWindowHost::new_offscreen(WIDTH, HEIGHT, 1.).unwrap();
        let view = OpenLarkAppView::spawn_initial(host.app_mut(), None, Some(snapshot));
        host.mount_root_view(&view);
        Self {
            host,
            view,
            dir,
            last: None,
            number: 0,
            frames: vec![],
            tsv: "image\tx\ty\tcontrol\tcaption\n".into(),
        }
    }

    fn render(&mut self) {
        self.host.render_offscreen_rgba8().unwrap();
    }
    fn position(&self, id: &str) -> Option<Point2D> {
        self.host
            .window()
            .element_bounds(&id.to_owned().into())
            .map(|b| b.origin + b.size * 0.5)
    }
    fn click(&mut self, id: &str) {
        self.render();
        let mut point = self
            .position(id)
            .unwrap_or_else(|| panic!("missing control {id}"));
        for _ in 0..6 {
            if (72.0..(HEIGHT as f32 - 12.)).contains(&point.y) || point.x < 191. {
                break;
            }
            self.host.scroll_wheel(
                Point2D::new(1124., 448.),
                0.,
                (540. - point.y).clamp(-500., 500.),
                Modifiers::empty(),
            );
            self.render();
            point = self.position(id).expect("control after scrolling");
        }
        assert!(
            point.x > 0. && point.x < WIDTH as f32 && point.y > 0. && point.y < HEIGHT as f32,
            "{id} outside viewport at {point:?}"
        );
        self.host.mouse_move(point, Modifiers::empty());
        self.host
            .mouse_down(point, MouseButton::Left, Modifiers::empty(), 1);
        self.host
            .mouse_up(point, MouseButton::Left, Modifiers::empty());
        self.last = Some((id.into(), point));
        self.render();
    }
    fn enter(&mut self, id: &str, value: &str) {
        self.click(id);
        self.host.text_input(value);
        self.render();
        assert_eq!(
            self.host
                .read_entity(&self.view, |v| v.workbench.value(id).to_owned()),
            value
        );
    }
    fn shot(&mut self, slug: &str, caption: &str) {
        self.number += 1;
        self.capture(format!("{:02}-{slug}.png", self.number), caption);
    }
    fn transition(&mut self, id: &str, slug: &str, caption: &str) {
        self.click(id);
        self.capture(format!("{:02}b-{slug}.png", self.number), caption);
    }
    fn capture(&mut self, name: String, caption: &str) {
        // Clear incidental hover after navigation, just like leaving the button.
        self.host
            .mouse_move(Point2D::new(1430., 42.), Modifiers::empty());
        self.render();
        let (_, rgba) = self.host.render_offscreen_rgba8().unwrap();
        image::save_buffer(
            self.dir.join(&name),
            &rgba,
            WIDTH,
            HEIGHT,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let (id, point) = self
            .last
            .take()
            .unwrap_or_else(|| ("start".into(), Point2D::new(-1., -1.)));
        let (x, y) = (point.x.round() as i32, point.y.round() as i32);
        let section = self.host.read_entity(&self.view, |v| {
            if v.workbench.open {
                v.workbench.section
            } else if v.active_module == openlark_core::NavModule::Doc {
                "document"
            } else {
                "home"
            }
        });
        self.frames.push(
            json!({"image":name,"x":x,"y":y,"control":id,"caption":caption,"section":section}),
        );
        writeln!(self.tsv, "{name}\t{x}\t{y}\t{id}\t{caption}").unwrap();
        let manifest = json!({
            "width":WIDTH,"height":HEIGHT,"frames":self.frames,
            "coordinates":"point on previous frame that led to this one, -1 when none",
            "source":"Jian WgpuWindowHost offscreen, isolated synthetic workspace and source folder"
        });
        fs::write(
            self.dir.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(self.dir.join("shots.tsv"), &self.tsv).unwrap();
        println!("{name}   {id}   {x} {y}   {caption}");
    }
    fn step(&mut self, id: &str, slug: &str, caption: &str) {
        self.click(id);
        self.shot(slug, caption);
    }
}

#[test]
#[ignore = "requires a local GPU and OPENLARK_DEMO_SHOTS for review frames"]
fn knowledge_hub_demo() {
    let dir = std::env::var_os("OPENLARK_DEMO_SHOTS").expect("set OPENLARK_DEMO_SHOTS");
    let (s, book) = fixture();
    let mut d = Demo::new(dir.into(), s);
    d.shot("home", "打开星河项目，团队的发布资料都在这里");
    d.step("home-knowledge-hub", "notebooks", "进入知识中枢");
    d.step(
        &format!("nb-select-{book}"),
        "notebook",
        "选择星河项目的发布评审笔记本",
    );
    d.step(
        "nb-sources-tab",
        "sources",
        "核对本次检索使用的六份项目资料",
    );
    d.transition("nb-ask-tab", "ask", "回到提问页，限定笔记本范围");
    d.enter("hub-query", QUESTION);
    d.shot("question", "输入验收门槛，查找原文依据");
    d.step("nb-ask", "evidence", "新规范要求三项测试，旧纪要只要求两项");
    assert!(d
        .host
        .read_entity(&d.view, |v| v.workbench.evidence.len() >= 2));

    d.step(
        "project-section-studio",
        "studio",
        "在研究工作室并排查看原文、问题和成果",
    );
    d.step("studio-kind-1", "compare", "创建一份对比报告");
    d.step(
        "studio-make",
        "comparison",
        "对照新旧口径，找出新增的权限撤销测试",
    );
    d.step("studio-kind-0", "brief", "切换到简报，保留来源信息");
    d.step("studio-make", "draft", "整理成可编辑的发布评审简报");
    d.step("studio-review", "review", "导出前检查资料范围和引用");
    d.transition("studio-back", "back", "核对完成，返回工作室");
    d.step(
        "project-section-media",
        "lessons",
        "把项目资料转为团队学习材料",
    );
    d.step("lesson-search", "script", "生成可核对的双人对谈讲稿");
    d.step(
        "lesson-critical",
        "debate",
        "切换到批判性讨论，再次审视结论",
    );
    d.step("lesson-story", "storyboard", "按章节查看分镜和原文出处");
    d.step("lesson-map", "map", "从脑图展开来源");
    d.step("lesson-study-0", "exercise", "围绕引用内容生成练习");
    let choice = d.host.read_entity(&d.view, |v| {
        let lesson = media::Lesson::build(
            1,
            &book,
            &v.workbench.evidence,
            media::Format::Critical,
            true,
        )
        .unwrap();
        let q = media::question(&lesson.chapters, 0, true).unwrap();
        assert_eq!(q.answers[q.correct], "3");
        format!("lesson-option-{}", q.correct)
    });
    d.transition(&choice, "answer", "选三项，回看新规范中的原文");

    d.step(
        "project-section-quality",
        "quality",
        "核对每一条引用和采纳反馈",
    );
    d.step("quality-tab-2", "benchmark", "使用合成问题对比三种检索方式");
    d.step(
        "quality-run",
        "results",
        "查看命中、拒答、引用定位和隔离结果",
    );
    d.step(
        "project-section-codegraph",
        "codegraph",
        "切换到本机代码图谱",
    );
    d.click("cg-folder");
    d.host.update_entity(&d.view, |v, c| {
        let job = v.workbench.take().expect("folder picker request");
        assert_eq!(job.area, "codegraph");
        assert_eq!(job.op, "folder");
        v.finish_project(job.id, Ok(repo()), c);
    });
    d.shot("graph", "围绕发布函数查看调用关系、测试和决策");
    d.step(
        "cg-view",
        "source",
        "回到 can_release 的代码行，确认三项校验",
    );
    d.step("cg-mode-2", "impact", "反查直接依赖、间接依赖和测试引用");
    d.step("cg-start", "anchor", "把发布函数设为路径起点");
    d.enter("cg-search", "rollout_test");
    d.shot("search", "选择发布流程的回归测试作为终点");
    let target = (0..64)
        .map(|i| format!("cg-find-{i}"))
        .find(|id| d.position(id).is_some())
        .expect("matching code symbol");
    d.step(&target, "path", "定位从发布函数到回归测试的最短关联路径");
    d.step(
        "cg-study",
        "path-studio",
        "确认引用后，带着这条路径回到研究工作室",
    );
    assert!(d.position("studio-sources").is_some());
    d.step(
        "studio-make",
        "path-brief",
        "将本次路径上的引用整理为研发简报",
    );
    d.step(
        "studio-review",
        "path-review",
        "逐条复核简报中的代码行号与出处",
    );
    assert!(d.position("studio-review-panel").is_some());
    d.step(
        "studio-save-doc",
        "path-document",
        "在演示工作区另存为可编辑文档",
    );
    d.host.read_entity(&d.view, |v| {
        assert!(!v.workbench.open);
        assert!(v.active_module == openlark_core::NavModule::Doc);
        let doc = &v.snapshot.doc_contents.last().unwrap().markdown;
        assert!(doc.contains("rollout_test"));
        assert!(doc.contains("src/release.rs:7"));
    });
}
