use super::*;
use crate::{hosted, project};
use properties::{FieldType as T, PropertyError as E};
use query::Query;
use repair::{rename, Rename};

fn workspace() -> WorkspaceSnapshot {
    hosted::workspace(None, "Alex".into(), "2026-01-01".into())
}
fn add(s: &mut WorkspaceSnapshot, title: &str, body: &str) -> u64 {
    project::add_note(s, None, title, body)
}
fn body(s: &WorkspaceSnapshot, id: u64) -> &str {
    &s.doc_contents
        .iter()
        .find(|c| c.doc_id == id)
        .unwrap()
        .markdown
}

#[test]
fn aliases_duplicate_paths_and_anchors() {
    let mut s = workspace();
    let a = project::add_item(&mut s, None, "甲", "folder");
    let b = project::add_item(&mut s, None, "乙", "folder");
    let source = add(
        &mut s,
        "首页",
        "[[报告]] [[甲/报告#一]] ![[乙/报告.md#^条目|详情]]",
    );
    let first = project::add_note(
        &mut s,
        Some(a),
        "报告",
        "---\naliases: [文档, '其他,名称']\n---\n# 一\n正文\n## 二\n第二行\n# 三\n不显示",
    );
    let second = project::add_note(&mut s, Some(b), "报告", "标记 ^条目");
    let index = Index::new(&s, 1);
    let links = &index.pages[&source].doc.links;
    assert_eq!(index.resolve(source, &links[0]), Err(Issue::Ambiguous));
    let heading = index.resolve(source, &links[1]).unwrap();
    assert_eq!(heading.id, first);
    assert!(index.preview(&heading).contains("第二行"));
    assert!(!index.preview(&heading).contains("不显示"));
    assert_eq!(index.resolve(source, &links[2]).unwrap().id, second);
    assert_eq!(index.suggest(source, "报告", 7).len(), 2);
    assert_eq!(index.suggest(source, "其他", 2)[0].id, first);
    assert_eq!(index.suggest(source, "乙/报告#^", 5)[0].anchor, "^条目");
    assert_eq!(index.lookup(second, "../甲/报告.md"), Ok(first));
    assert_eq!(
        index.lookup(second, "../../乙/报告"),
        Err(Issue::Unavailable)
    );
    let text = "问 [[乙/报]] 好";
    let (r, q) = links::completion(text, "问 [[乙/报".len()).unwrap();
    assert_eq!((&text[r], q), ("[[乙/报]]", "乙/报"));
}

#[test]
fn scoped_anchor_preview_handles_revocation_and_cycles() {
    let mut s = workspace();
    let a = add(&mut s, "A", "![[B]]");
    let b = add(&mut s, "B", "![[A]] ![[C]]");
    let c = add(&mut s, "C", "---\naliases: [Secret]\n---\nprivate");
    let index = Index::scoped(&s, 1, |v| v != c);
    let preview = index.preview(&index.hit(a, "").unwrap());
    assert!(preview.contains("⟲"));
    assert!(!preview.contains("private"));
    assert!(index.suggest(a, "Secret", 9).is_empty());
    assert_eq!(index.lookup(b, "C"), Err(Issue::Unavailable));
    assert_eq!(index.graph().broken.len(), 1);
    assert_eq!(index.graph().local(a, None, 2).len(), 2);
    s.docs[1].trashed = true;
    assert!(Index::new(&s, 1).lookup(a, "B").is_err());
}

#[test]
fn inline_code_and_existing_links_are_not_mentions() {
    let mut s = workspace();
    let a = add(&mut s, "客户", "---\naliases:\n  - 青岚团队\n---\n");
    let md = "青岚团队 反馈了。[[客户]] `客户` [客户](https://example.com)\n```md\n[[客户]]\n```\n";
    let b = add(&mut s, "反馈", md);
    let index = Index::new(&s, 1);
    assert_eq!(index.pages[&b].doc.links.len(), 1);
    let hits = index.mentions(a, &BTreeSet::new(), 12);
    assert_eq!(hits.len(), 1);
    assert!(index
        .mentions(a, &BTreeSet::from([hits[0].key.clone()]), 12)
        .is_empty());
    let undo = repair::link_mention(&s, 1, &hits[0])
        .unwrap()
        .apply(&mut s)
        .unwrap();
    assert!(body(&s, b).contains("[[客户|青岚团队]]"));
    undo.apply(&mut s).unwrap();
    assert_eq!(body(&s, b), md);
}

#[test]
fn scoped_rename_preview_rolls_back_without_overwriting_later_changes() {
    let mut s = workspace();
    let a = add(&mut s, "A", "# 背景\n内容 ^note");
    let b = add(&mut s, "B", "![[A#^note|参考]]\n[[A#背景]]");
    let folder = project::add_item(&mut s, None, "目录", "folder");
    let plan = rename(
        &s,
        1,
        a,
        Rename::File {
            title: "新名字",
            parent: Some(folder),
        },
    )
    .unwrap();
    assert_eq!(plan.affected[&b], 2);
    assert_eq!(s.docs[0].title, "A");
    let undo = plan.apply(&mut s).unwrap();
    assert_eq!(
        body(&s, b),
        "![[目录/新名字#^note|参考]]\n[[目录/新名字#背景]]"
    );
    undo.apply(&mut s).unwrap();
    rename(
        &s,
        1,
        a,
        Rename::Anchor {
            old: "背景",
            new: "起因",
        },
    )
    .unwrap()
    .apply(&mut s)
    .unwrap();
    assert!(body(&s, b).contains("[[A#起因]]"));
    let rollback = rename(
        &s,
        1,
        a,
        Rename::Anchor {
            old: "^note",
            new: "^revised",
        },
    )
    .unwrap()
    .apply(&mut s)
    .unwrap();
    assert!(body(&s, b).contains("![[A#^revised|参考]]"));
    s.doc_contents[1].markdown.push_str(" remote");
    let before = s.clone();
    assert!(matches!(rollback.apply(&mut s), Err(repair::Error::Stale)));
    assert_eq!(s, before);
}

#[test]
fn graph_respects_neighborhood_and_role() {
    let mut s = workspace();
    let a = add(&mut s, "A", "[[B]]\n[[D]]");
    add(&mut s, "B", "- [x] [[C]]");
    add(&mut s, "C", "[[失效]]");
    add(&mut s, "D", "![[C]]");
    let lonely = add(&mut s, "E", "none");
    let graph = Index::new(&s, 1).graph();
    assert_eq!(graph.local(a, Some(0), 1).len(), 1);
    assert!(graph
        .local(a, Some(0), 2)
        .iter()
        .any(|e| e.kind == graph::Relation::Task));
    assert!(graph
        .local(a, None, 2)
        .iter()
        .any(|e| e.kind == graph::Relation::Dependency));
    assert_eq!(graph.isolated, BTreeSet::from([lonely]));
    assert_eq!(inbox(&s).len(), 1);
}

#[test]
fn frontmatter_changes_preserve_original_bytes() {
    let original="\u{feff}---\r\nid: 00123\r\ndue: 2028-02-29\r\nstatus: 待办 # keep\r\ncustom:\r\n  child: true\r\n---\r\nBody\n";
    let parsed = properties::Properties::parse(original);
    assert_eq!(parsed.fields["id"].kind, T::Text);
    assert_eq!(parsed.fields["due"].kind, T::Date);
    assert_eq!(
        properties::set_property(original, "id", "123", T::Number, false),
        Err(E::Ambiguous)
    );
    assert_eq!(
        properties::set_property(original, "due", "2027-02-29", T::Date, false),
        Err(E::Invalid)
    );
    assert_eq!(
        properties::set_property(original, "custom", "erase", T::Text, true),
        Err(E::Ambiguous)
    );
    let output = properties::set_property(original, "status", "已完成", T::Status, false).unwrap();
    assert_eq!(output, original.replace("待办", "\"已完成\""));
    assert_eq!(
        properties::set_property("---\nid: 1\nid: 2\n---\n", "id", "3", T::Number, true),
        Err(E::Ambiguous)
    );
    assert_eq!(
        properties::set_property("---\nabc", "tags", "abc", T::Tags, true),
        Err(E::Malformed)
    );
}

#[test]
fn base_filter_and_saved_query_follow_markdown() {
    let mut s = workspace();
    let folder = project::add_item(&mut s, None, "任务", "folder");
    add(&mut s, "计划", "");
    let n = project::add_note(
        &mut s,
        Some(folder),
        "测试",
        "---\ntags: [选中]\nowner: 李明\nstatus: 待办\n---\n[[计划]]",
    );
    let raw="filters:\n  and:\n    - 'file.inFolder(\"任务\")'\n    - 'file.hasTag(\"选中\")'\n    - 'status != \"已完成\"'\nviews:\n  - type: table\n    name: 进度\n    order:\n      - file.name\n      - note.status\n";
    let view = bases::parse_base(raw).unwrap();
    assert_eq!(view.columns, vec!["file.name", "status"]);
    assert!(view.warnings.is_empty());
    let mut saved = query::Saved::default();
    saved.queries.insert(
        "本期".into(),
        "tag:选中 path:任务 task:open backlink:计划 owner:李明".into(),
    );
    assert!(saved.save(&mut s, 1));
    let index = Index::new(&s, 1);
    assert_eq!(
        query::preview(&s, 1, "本期", &index, &index.graph()),
        Some(vec![n])
    );
    assert!(view.matches(&index.pages[&n]));
    let md = properties::set_property(body(&s, n), "status", "已完成", T::Status, false).unwrap();
    repair::replace_note(&s, 1, n, md)
        .unwrap()
        .apply(&mut s)
        .unwrap();
    let index = Index::new(&s, 1);
    assert!(!view.matches(&index.pages[&n]));
    assert!(!Query::parse("task:open")
        .unwrap()
        .matches(&index.pages[&n], &index, &index.graph()));
    let unsupported =
        bases::parse_base("filters:\n  - run('code')\nviews:\n  - type: table").unwrap();
    assert!(!unsupported.warnings.is_empty());
    assert!(!unsupported.matches(&index.pages[&n]));
}

#[test]
fn canvas_shapes_links_and_no_deleted_text() {
    let source = r##"{"nodes":[{"id":"a","x":-4,"y":5,"width":40,"height":50,"type":"group","label":"Area"},{"id":"b","type":"file","x":1,"y":2,"width":9,"height":8,"file":"项目/A.md","subpath":"#^x"},{"id":"c","x":12,"y":6,"width":2,"height":3,"type":"text","text":"DELETE-ME"}],"edges":[{"id":"ab","fromNode":"a","toNode":"b","fromSide":"left","label":"旧内容"}]}"##;
    let (mut doc, _) = canvas::import_canvas(source, 7, "T").unwrap();
    let meta = canvas::metadata(source).unwrap();
    assert!(!meta.contains("DELETE-ME") && !meta.contains("旧内容"));
    doc.nodes.pop();
    doc.edges[0].label = "新内容".into();
    let (exported, warnings) = canvas::export_canvas(&doc, Some(&meta)).unwrap();
    assert!(warnings.is_empty());
    assert!(!exported.contains("DELETE-ME") && !exported.contains("旧内容"));
    let json: serde_json::Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(json["edges"][0]["fromSide"], "left");
    assert_eq!(json["nodes"][1]["subpath"], "#^x");
    assert_eq!(canvas::import_canvas(&exported, 7, "T").unwrap().0, doc);
    assert!(canvas::import_canvas(&source.replace("项目/A.md", "../private.md"), 7, "T").is_err());
}

#[test]
fn imported_canvas_filename_and_kanban_status_resolve_after_edit() {
    let mut s = workspace();
    let project = project::add_item(&mut s, None, "项目", "folder");
    let board = project::add_item(&mut s, Some(project), "画布", "board");
    let note = add(
        &mut s,
        "工作日志",
        "---\nstatus: 已完成\n---\n- [ ] [[项目/画布.canvas]]",
    );
    let index = Index::new(&s, 1);
    assert_eq!(index.lookup(note, "项目/画布.canvas"), Ok(board));
    assert!(index.graph().broken.is_empty());
    assert!(!Query::parse("task:open").unwrap().matches(
        &index.pages[&note],
        &index,
        &index.graph()
    ));
}

#[test]
fn renaming_repairs_project_frontmatter_and_keeps_canvas_file_semantics() {
    let mut s = workspace();
    let first = add(&mut s, "Topic", "Section ^id");
    let record = add(
        &mut s,
        "Memo",
        "---\nproject: \"[[Topic]]\" # [[Topic]]\ncustom: \"[[Topic]]\"\n---\n![[Topic#^id]]",
    );
    let dest = project::add_item(&mut s, None, "Board", "board");
    let data = r#"{"nodes":[{"type":"file","id":"n1","file":"Topic.md","x":2,"y":2,"width":8,"height":10}]}"#;
    s.boards
        .push(canvas::import_canvas(data, dest, "Board").unwrap().0);
    let plan = rename(
        &s,
        1,
        first,
        Rename::File {
            title: "Revised",
            parent: None,
        },
    )
    .unwrap();
    assert_eq!(plan.affected[&record], 2);
    plan.apply(&mut s).unwrap();
    let result = body(&s, record);
    assert!(
        result.contains("project: \"[[/Revised]]\" # [[Topic]]"),
        "{result}"
    );
    assert!(result.contains("custom: \"[[Topic]]\""));
    let (json, warnings) = canvas::export_canvas(&s.boards[0], None).unwrap();
    assert!(warnings.is_empty());
    assert!(json.contains("\"file\":\"Revised.md\""), "{json}");
    assert!(Index::new(&s, 1).graph().broken.is_empty());
}
