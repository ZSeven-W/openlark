use super::*;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

struct Tree(PathBuf);
impl Tree {
    fn new() -> Self {
        // Parallel tests can observe the same clock tick, especially on macOS.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ol-code-{}-{nonce}-{seq}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, path: &str, text: &str) {
        let dest = self.0.join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, text).unwrap();
    }
    fn query(&self, name: &str, args: Value) -> CliResult<Value> {
        call(&self.0, &format!("knowledge_code_{name}"), args)
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rust_and_typescript_paths_have_evidence_and_qualified_sources() {
    let tree = Tree::new();
    tree.write("src/gate.rs","pub fn check() -> bool { true }\npub fn deploy(){ check(); }\n#[test]\nfn deploy_test() { deploy(); }");
    tree.write(
        "src/web.ts",
        "export function check() { return true; }\nexport function publish() { return check(); }",
    );
    let index = tree.query("index", json!({})).unwrap();
    assert_eq!(index["files"], 2);
    assert_eq!(index["rust"], 1);
    assert_eq!(index["typescript"], 1);
    assert_eq!(
        index,
        run(CodeCommand::Index {
            dir: tree.0.clone()
        })
        .unwrap()
    );
    let symbols = tree.query("symbols", json!({"query":"check"})).unwrap();
    assert_eq!(symbols["total"], 2);
    assert!(tree.query("source", json!({"symbol":"check"})).is_err());
    let src = tree
        .query("source", json!({"symbol":"src/gate.rs:1#check","radius":0}))
        .unwrap();
    assert_eq!(src["lines"].as_array().unwrap().len(), 1);
    assert!(src["lines"][0]["text"].as_str().unwrap().contains("true"));
    let path = tree
        .query(
            "path",
            json!({"from":"src/gate.rs:1","to":"deploy_test","confirmedOnly":true}),
        )
        .unwrap();
    assert_eq!(path["connected"], true);
    assert_eq!(path["edges"][0]["line"], 2);
    assert_eq!(path["edges"][1]["relation"], "Tests");
    let ts = tree
        .query("path", json!({"from":"publish","to":"src/web.ts:1"}))
        .unwrap();
    assert_eq!(ts["edges"][0]["relation"], "Calls");
    let impact = tree
        .query("impact", json!({"symbol":"src/gate.rs:1"}))
        .unwrap();
    assert!(impact["impact"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["symbol"]["name"] == "deploy_test" && n["testReference"] == true));
    let out = tree.query("export", json!({"offset":1,"limit":1})).unwrap();
    assert_eq!(out["nodes"].as_array().unwrap().len(), 1);
    assert!(!out.to_string().contains("return true"));
    assert_eq!(out["revision"], index["revision"]);
}

#[test]
fn no_disclosure_for_denied_files_and_no_arbitrary_paths() {
    let tree = Tree::new();
    tree.write("src/app.rs", "fn hello(){}");
    for path in [
        ".git/v.rs",
        ".hidden/a.rs",
        "credentials/a.ts",
        "config/private.rs",
        "node_modules/p.ts",
        "target/temp.rs",
        "a.pem.ts",
        "secrets.ts",
        "README.md",
        "src/app.js",
    ] {
        tree.write(path, "fn not_public(){}");
    }
    tree.write(
        "src/blocked.rs",
        "fn not_public(){}\nconst API_KEY: &str = \"example value\";",
    );
    tree.write("src/config.ts", "export const password = 'example value';");
    tree.write(
        "src/main.ts",
        "export const helper = '-----BEGIN PRIVATE KEY-----';",
    );
    tree.write("src/binary.rs", "fn not_public(){}\0");
    tree.write("src/big.rs", &"x".repeat(512 * 1024 + 1));
    #[cfg(unix)]
    let other = Tree::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        other.write("outside.rs", "fn leaked(){}");
        symlink(&other.0, tree.0.join("linked")).unwrap();
        symlink(other.0.join("outside.rs"), tree.0.join("link.rs")).unwrap();
        fs::hard_link(other.0.join("outside.rs"), tree.0.join("hard.rs")).unwrap();
        assert!(call(&tree.0.join("linked"), "knowledge_code_index", json!({})).is_err());
        assert_eq!(tree.query("index", json!({})).unwrap()["files"], 1);
    }
    assert_eq!(tree.query("index", json!({})).unwrap()["files"], 1);
    let body = tree.query("export", json!({})).unwrap().to_string();
    assert!(body.contains("hello") && !body.contains("not_public") && !body.contains("blocked"));
    assert!(!body.contains(tree.0.to_str().unwrap()));
    for tool in tools() {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert!(call(&tree.0, name, json!({"root":".."})).is_err());
    }
    for symbol in [
        "../../outside.rs:1",
        "/etc/passwd",
        "src/blocked.rs:1",
        "not_public",
        "leaked",
    ] {
        assert!(tree.query("source", json!({"symbol":symbol})).is_err());
    }
    assert!(tree
        .query("source", json!({"symbol":"hello","radius":9}))
        .is_err());
    assert!(tree.query("symbols", json!({"limit":51})).is_err());
    assert!(tree.query("symbols", json!({"offset":-1})).is_err());
    assert!(tree.query("export", json!({"path":"save.json"})).is_err());
    assert!(bounded(json!({"value":"x".repeat(MAX_OUTPUT)})).is_err());
}

#[test]
fn diff_is_in_memory_and_rejects_unindexed_prefixes() {
    let tree = Tree::new();
    tree.write("before/lib.rs", "pub fn job() {}");
    tree.write("after/lib.rs", "pub fn job() { send(); }");
    tree.write("before/one.ts", "export function plan() {}");
    tree.write("after/two.ts", "export function plan() {}");
    let changes = tree
        .query("diff", json!({"before":"before","after":"after"}))
        .unwrap();
    assert_eq!(changes["total"], 2);
    assert_eq!(changes["changes"][0]["firstLine"], 1);
    assert_eq!(changes["changes"][1]["exact"], true);
    let cli = run(CodeCommand::Diff {
        dir: tree.0.join("after"),
        base_dir: tree.0.join("before"),
        page: Page {
            limit: 20,
            offset: 0,
        },
    })
    .unwrap();
    assert_eq!(cli, changes);
    for prefix in [
        "../before",
        "/before",
        "before/",
        ".git",
        "other",
        "before\\..",
    ] {
        assert!(tree
            .query("diff", json!({"before":prefix,"after":"after"}))
            .is_err());
    }
}

#[test]
fn coverage_is_local_and_requires_explicit_binding_without_versions() {
    let tree = Tree::new();
    tree.write("lib.rs", "fn run(){}\nfn missed(){}\nfn pending(){}");
    tree.write("lcov.info", "SF:lib.rs\nDA:1,2\nDA:2,0\nend_of_record\n");
    assert!(tree.query("coverage", json!({})).is_err());
    assert!(tree
        .query("coverage", json!({"path":"other.info","bindCurrent":true}))
        .is_err());
    let result = tree.query("coverage", json!({"bindCurrent":true})).unwrap();
    assert_eq!(result["versionMatched"], false);
    assert_eq!(result["coverage"][0]["status"], "covered");
    assert_eq!(result["coverage"][1]["status"], "uncovered");
    assert_eq!(result["coverage"][2]["status"], "unknown");
    assert!(result["coverage"][2]["hits"].is_null());
    tree.write(
        "lcov.info",
        "SF:/unrelated/source.rs\nDA:1,2\nend_of_record\n",
    );
    let err = tree
        .query("coverage", json!({"bindCurrent":true}))
        .unwrap_err();
    assert!(!err.to_string().contains("unrelated"));
}
