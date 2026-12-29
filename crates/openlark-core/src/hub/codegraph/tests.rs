use super::*;
fn batch(revision: &str, files: &[(&str, &str)]) -> Batch {
    Batch {
        repo: "fixture".into(),
        branch: "main".into(),
        commit: revision.to_owned(),
        working: false,
        skipped: 0,
        files: files
            .iter()
            .map(|(p, b)| Source {
                path: (*p).into(),
                body: (*b).into(),
            })
            .collect(),
    }
}
fn graph(items: &[(&str, &str)]) -> Graph {
    let mut h = History::default();
    h.index(batch("abc1234", items)).unwrap();
    h.get(0).unwrap().graph(|_| true)
}
fn find(g: &Graph, label: &str) -> usize {
    g.nodes
        .iter()
        .find(|n| n.label == label)
        .unwrap_or_else(|| panic!("{label} not in {:?}", g.nodes))
        .id
}
fn relation(g: &Graph, from: &str, to: &str, rel: Relation) -> bool {
    g.edges
        .iter()
        .any(|e| g.nodes[e.from].label == from && g.nodes[e.to].label == to && e.relation == rel)
}
#[test]
fn rust_dispatch_call_trait_and_test_evidence() {
    let g = graph(&[(
        "src/lib.rs",
        r#"
pub trait Lookup { fn lookup(&self); }
pub struct Index;
impl Lookup for Index { fn lookup(&self){token()} }
fn token() {}
fn parse() { token(); /* lie() */ let _ = "lie()"; }
fn lie() {}
fn send() { parse(); }
fn router(){Router::new().route("/send", post(send));}
#[test]
fn check(){ send(); }
"#,
    )]);
    assert!(relation(&g, "Index", "Lookup", Relation::Implements));
    assert!(relation(&g, "Index::lookup", "token", Relation::Calls));
    assert!(relation(&g, "/send", "send", Relation::Dispatches));
    assert!(relation(&g, "check", "send", Relation::Tests));
    assert!(!relation(&g, "parse", "lie", Relation::Calls));
    let impact = g.impact(find(&g, "token"));
    assert!(impact
        .iter()
        .any(|i| i.id == find(&g, "parse") && i.distance == 1 && !i.test_link));
    assert!(impact
        .iter()
        .any(|i| i.id == find(&g, "send") && i.distance == 2 && i.test_link));
    let path = g
        .shortest_path(find(&g, "token"), find(&g, "send"), true)
        .unwrap();
    assert_eq!(path.len(), 2);
    let cited = g.evidence(path[0]).unwrap();
    assert!(
        cited.locator.ends_with(":6") || cited.locator.ends_with(":5"),
        "{}",
        cited.locator
    );
    assert_eq!(cited.audience, "private");
}
#[test]
fn alias_resolution_and_scope_first_filtering() {
    let mut h = History::default();
    h.index(batch("abc1234",&[
        ("apps/web/main.ts","import {pay as charge} from '../../packages/pay/wallet';\nexport const save=()=>charge();"),
        ("packages/pay/wallet.ts","export function pay() { return 3; }"),
        ("packages/private/other.ts","export function pay() { return 9; }"),
        ("apps/web/main.test.ts","import {save} from './main';\ntest('saves',()=>{ save() });")
    ])).unwrap();
    let s = h.get(0).unwrap();
    let g = s.graph(|_| true);
    let id = find(&g, "save");
    let e = g
        .adjacent(id)
        .map(|i| &g.edges[i])
        .find(|e| e.relation == Relation::Calls)
        .expect("resolved alias");
    assert_eq!(g.nodes[e.to].path, "packages/pay/wallet.ts");
    assert!(!e.inferred);
    assert!(g.crosses_boundary(e));
    assert!(relation(&g, "saves", "save", Relation::Tests));
    let restricted = s.graph(|p| !p.contains("/pay/"));
    assert!(!restricted
        .nodes
        .iter()
        .any(|n| n.path == "packages/pay/wallet.ts"));
    assert!(!relation(&restricted, "save", "pay", Relation::Calls));
    assert!(s.graph(|_| false).nodes.is_empty());
}
#[test]
fn sql_evidence_and_markdown_history() {
    let mut g=graph(&[
        ("schema.sql","CREATE TABLE invoices (\n id INTEGER PRIMARY KEY,\n total DECIMAL(12, 3),\n FOREIGN KEY (id) REFERENCES users(id)\n);"),
        ("lib.rs",r#"fn store(){ let _sql="INSERT INTO invoices VALUES (?)"; }"#),
        ("ADR.md","# 需求 Billing\n`store`\n# 决策 Bills\n[[需求 Billing]]\n# PR 44\n[[决策 Bills]]\n# 发布 3\n[[PR 44]]")
    ]);
    assert!(relation(
        &g,
        "invoices",
        "invoices.total",
        Relation::Defines
    ));
    assert_eq!(g.nodes[find(&g, "invoices.total")].line, 3);
    assert!(!g.nodes.iter().any(|n| n.label == "invoices.FOREIGN"));
    assert!(relation(&g, "store", "invoices", Relation::UsesTable));
    assert!(relation(&g, "需求 Billing", "store", Relation::Mentions));
    let path = g
        .shortest_path(find(&g, "发布 3"), find(&g, "store"), true)
        .unwrap();
    assert!(path.iter().all(|&eid| g.evidence(eid).is_some()));
    let fb = g
        .annotate(find(&g, "store"), Kind::Feedback, "Recheck totals")
        .unwrap();
    assert!(g.shortest_path(fb, find(&g, "store"), true).is_none());
    assert_eq!(
        g.shortest_path(fb, find(&g, "store"), false).unwrap().len(),
        1
    );
    let old = g.as_knowledge_graph();
    assert_eq!(old.nodes.len(), g.nodes.len());
    assert_eq!(old.edges.len(), g.edges.len());
}
#[test]
fn incremental_updates_are_isolated_by_repo_branch_and_worktree() {
    let mut h = History::default();
    let saved = [
        ("src/wallet.rs", "pub fn pay(){}"),
        ("src/lib.rs", "pub fn send(){pay()}"),
    ];
    h.index(batch("a", &saved)).unwrap();
    let mut dirty = batch(
        "a",
        &[
            ("src/cash.rs", "pub fn pay(){}"),
            ("src/lib.rs", "pub fn send(){pay();pay()}"),
        ],
    );
    dirty.working = true;
    h.index(dirty).unwrap();
    assert_eq!(h.previous(0), Some(1));
    let latest = h.get(0).unwrap();
    assert_eq!(latest.parsed, 1);
    let delta = latest.diff(h.get(1).unwrap(), |_| true);
    assert!(delta.contains(&Change::Renamed {
        from: "src/wallet.rs".into(),
        to: "src/cash.rs".into(),
        exact: true
    }));
    assert_eq!(
        latest.diff(h.get(1).unwrap(), |path| path == "src/lib.rs"),
        vec![Change::Modified("src/lib.rs".into())]
    );
    h.index(batch("b", &saved)).unwrap();
    assert_eq!(h.previous(0), Some(2));
    assert_eq!(h.get(0).unwrap().parsed, 0);
    let mut fork = batch("b", &saved);
    fork.branch = "side".into();
    h.index(fork).unwrap();
    assert_eq!(h.previous(0), None);
    assert_eq!(h.get(0).unwrap().parsed, 2);
    assert!(h
        .get(0)
        .unwrap()
        .diff(h.get(1).unwrap(), |_| true)
        .is_empty());
}
#[test]
fn invalid_imports_do_not_mutate_history() {
    let mut h = History::default();
    for file in [
        "../escaping.rs",
        "../.config/secrets.js",
        ".git/test.rs",
        "node_modules/n.ts",
        "a/x.min.js",
        "f\\\\fake.rs",
        "key.pem",
        "a/../b.rs",
    ] {
        assert!(
            h.index(batch("one", &[(file, "fn x(){}")])).is_err(),
            "{file}"
        );
    }
    assert!(h
        .index(batch("one", &[("a.rs", "x"), ("a.rs", "x")]))
        .is_err());
    assert!(h.get(0).is_none());
}

#[test]
fn semantic_paths_beat_coincidental_file_membership_and_revision_witnesses_are_visible() {
    let mut h = History::default();
    h.index(batch(
        "one",
        &[
            ("functions.ts", "export function run(){}\nfunction a() {}"),
            ("private.ts", "export function hidden(){}"),
        ],
    ))
    .unwrap();
    h.index(batch("two",&[("functions.ts","export function run(){}\nfunction a() { b(); }\nfunction b() { c() }\nfunction c() { run() }"),("private.ts","export function hiddenNew(){}")])).unwrap();
    let g = h
        .get(0)
        .unwrap()
        .compared_graph(h.get(1), |p| p != "private.ts");
    let path = g
        .shortest_path(find(&g, "a"), find(&g, "run"), true)
        .unwrap();
    assert_eq!(path.len(), 3);
    assert!(path.iter().all(|&i| g.edges[i].relation == Relation::Calls));
    let changed = g
        .edges
        .iter()
        .filter(|e| e.relation == Relation::Changed)
        .collect::<Vec<_>>();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].path, "functions.ts");
    assert_eq!(changed[0].line, 2);
    assert!(!g.nodes.iter().any(|n| n.label.contains("hidden")));
}

#[test]
fn typescript_implements_and_ambiguous_dynamic_calls_are_not_forged() {
    let g = graph(&[(
        "src/component.ts",
        r#"
export interface Store { run(): number }
function validate() { return 100 }
export class Ledger implements Store {
    run(): number { return validate() }
}
export class Archive {
    run(): number { return 0; }
}
export function consume(input:Store) { return input.run(); }
"#,
    )]);
    assert!(relation(&g, "Ledger", "Store", Relation::Implements));
    assert!(relation(&g, "Ledger::run", "validate", Relation::Calls));
    assert!(!relation(&g, "consume", "Ledger::run", Relation::Calls));
    assert!(!relation(&g, "consume", "Archive::run", Relation::Calls));
}

#[test]
fn annotations_roundtrip_is_atomic_and_bound_to_visible_revision() {
    let source = [
        ("src/hidden.rs", "fn hidden() {}"),
        ("src/core.rs", "fn pay(){ /* never export */ }"),
    ];
    let mut g = graph(&source);
    let first = g.annotate(find(&g, "pay"), Kind::Decision, "gate").unwrap();
    g.annotate(first, Kind::Release, "v2").unwrap();
    let file = g.export_events().unwrap();
    assert!(!file.contains("src/") && !file.contains("pay") && !file.contains("never export"));
    let mut dst = graph(&source);
    assert_eq!(dst.import_events(&file), Some(2));
    assert_eq!(dst.import_events(&file), Some(0));
    assert!(dst
        .shortest_path(find(&dst, "pay"), find(&dst, "v2"), true)
        .is_none());
    assert!(relation(&dst, "v2", "gate", Relation::Mentions));
    let mut bad: serde_json::Value = serde_json::from_str(&file).unwrap();
    bad["events"][1]["target"] = serde_json::json!(9999);
    let mut clean = graph(&source);
    assert!(clean.import_events(&bad.to_string()).is_none());
    assert!(clean.export_events().is_none());
    for i in 0..6 {
        let mut b = batch("abc1234", &source);
        match i {
            0 => b.repo.push('x'),
            1 => b.branch.push('x'),
            2 => b.commit.push('x'),
            3 => b.working = true,
            4 => b.files[0].body.push(' '),
            _ => {}
        }
        let mut h = History::default();
        h.index(b).unwrap();
        let mut other = h.get(0).unwrap().graph(|p| i != 5 || p != "src/hidden.rs");
        assert!(other.import_events(&file).is_none());
    }
}

#[test]
fn runtime_coverage_is_separate_scoped_and_atomic() {
    let body = "fn gate() {}\nfn publish() {}\nfn pending() {}\n#[test]\nfn test_gate(){gate();}";
    let mut g = graph(&[("src/mod.rs", body)]);
    let (gate, publish, pending) = (find(&g, "gate"), find(&g, "publish"), find(&g, "pending"));
    let report = "SF:src/mod.rs\nFN:1,gate\nFNDA:0,gate\nDA:1,4\nDA:2,1\nend_of_record\n";
    assert!(g.impact(gate)[0].test_link);
    assert_eq!(g.coverage_hits(gate), None);
    assert!(g.import_lcov(report, false).is_err());
    assert_eq!(g.import_lcov(report, true), Ok(2));
    assert_eq!(g.coverage_verified(), Some(false));
    assert_eq!(g.coverage_hits(gate), Some(0));
    assert_eq!(g.coverage_hits(publish), Some(1));
    assert_eq!(g.coverage_hits(pending), None);
    let bound = report.replace("FN:1", &format!("VER:sha256:{}\nFN:1", digest(body)));
    assert_eq!(g.import_lcov(&bound, false), Ok(2));
    for bad in [
        report.replace("src/", "../"),
        report.replace("src/", "/home/user/"),
        report.replace("DA:2", "DA:99"),
        report.replace("gate", "other"),
        bound.replace("sha256:", "bad"),
        format!("{report}SF:src/mod.rs\n"),
    ] {
        assert!(g.import_lcov(&bad, true).is_err());
        assert_eq!(g.coverage_verified(), Some(true));
        assert_eq!(g.coverage_hits(gate), Some(0));
    }
    g.clear_coverage();
    assert_eq!(g.coverage_hits(gate), None);
}
