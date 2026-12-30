use super::*;
use clap::Parser;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        // Parallel tests can observe the same clock tick, especially on macOS.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "openlark-book-{}-{nonce}-{seq}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }
    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Parser)]
struct Local {
    #[command(subcommand)]
    command: BookCommand,
}

#[test]
fn cli_mcp_agree_on_citations_conflicts_and_scoped_refresh() {
    let dir = Folder::new();
    dir.put("active/plan.md", "Launch\nBudget: 500\nReview");
    dir.put("archive/draft.md", "Budget: 400");
    let query = "Budget? Telescope?";
    let cli = Local::try_parse_from([
        "book",
        "ask",
        "--root",
        dir.0.to_str().unwrap(),
        "--query",
        query,
    ])
    .unwrap();
    let ask = call(&dir.0, ASK, json!({"query":query})).unwrap();
    assert_eq!(run(cli.command).unwrap(), ask);
    assert_eq!(ask["conflicts"][0]["key"], "budget");
    assert_eq!(ask["unknown"], json!(["Telescope"]));
    let active = call(
        &dir.0,
        ASK,
        json!({"query":"Budget","sources":["active","archive"],"exclude":["archive"]}),
    )
    .unwrap();
    assert_eq!(active["searched"], json!(["active/plan.md"]));
    assert_eq!(active["conflicts"], json!([]));
    let e = &active["evidence"][0];
    let locate = json!({"id":e["id"]});
    let mut check = json!({"id":e["id"],"revision":e["revision"],"snippet":"Budget: 500"});
    let context = call(&dir.0, LOCATE, locate.clone()).unwrap();
    assert_eq!(context["before"][0]["text"], "Launch");
    assert_eq!(context["after"][0]["text"], "Review");
    assert_eq!(call(&dir.0, VERIFY, check.clone()).unwrap()["valid"], true);
    check["snippet"] = json!("Budget: 420");
    assert_eq!(
        call(&dir.0, VERIFY, check.clone()).unwrap()["status"],
        "quote_mismatch"
    );
    check["snippet"] = e["snippet"].clone();
    dir.put("active/plan.md", "Launch\nBudget: 480\nReview");
    assert_eq!(
        call(&dir.0, VERIFY, check.clone()).unwrap()["status"],
        "changed"
    );
    assert_eq!(
        call(&dir.0, LOCATE, locate).unwrap()["evidence"]["snippet"],
        "Budget: 480"
    );
    check["exclude"] = json!(["active"]);
    assert_eq!(
        call(&dir.0, VERIFY, check).unwrap()["status"],
        "unavailable"
    );
    assert!(!ask.to_string().contains(dir.0.to_str().unwrap()));
}

#[test]
fn local_pages_cues_and_failures_have_locators_or_explicit_status() {
    let dir = Folder::new();
    dir.put("manual.pdf","%PDF-1.7\n1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj\n2 0 obj <</Type/Pages/Kids [3 0 R]/Count 1>> endobj\n3 0 obj <</Type/Page/Contents 4 0 R>> endobj\n4 0 obj <<>>stream\nBT (satellite) Tj ET\nendstream\nendobj\n%%EOF");
    dir.put(
        "session.srt",
        "1\n00:00:01,200 --> 00:00:02,999\nplanetary\n",
    );
    dir.put("empty.vtt", "WEBVTT\n");
    let list = call(&dir.0, SOURCES, json!({})).unwrap();
    assert_eq!(list["count"], 3);
    assert_eq!(list["sources"][0]["error"], "No valid caption cues");
    for (query, loc) in [("satellite", "page:1:0"), ("planetary", "time:1200:2999:0")] {
        let result = call(&dir.0, ASK, json!({"query":query})).unwrap();
        assert_eq!(result["evidence"][0]["locator"], loc);
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 3);
}

#[test]
fn only_approved_files_are_exposed_and_requests_cannot_expand_scope() {
    let dir = Folder::new();
    dir.put("regular.md", "visible document");
    dir.put("credentials.md", "forbidden");
    dir.put("misc.md", "client_secret = forbidden");
    dir.put("summary.md", "Bearer forbidden");
    dir.put(".git/ref.md", "forbidden");
    dir.put("auth/private_key.txt", "forbidden");
    dir.put("private/.test.md", "forbidden");
    dir.put("local.md", "https://user:forbidden@example.org");
    let (snapshot, _) = load(&dir.0).unwrap();
    assert!(!snapshot.projects.contains_key("hub:1:notebookfiles"));
    assert!(!serde_json::to_string(&snapshot)
        .unwrap()
        .contains("forbidden"));
    let list = call(&dir.0, SOURCES, json!({})).unwrap();
    assert_eq!(list["count"], 1);
    assert_eq!(list["sources"][0]["path"], "regular.md");
    assert!(checked_root(&dir.0.join(".git")).is_err());
    for obj in [
        json!({"root":"/"}),
        json!({"sources":["../file.md"]}),
        json!({"exclude":["a//b"]}),
        json!({"sources":[".git"]}),
        json!({"sources":["C:\\data"]}),
        json!({"sources":["/file"]}),
        json!({"query":"test"}),
    ] {
        assert!(call(&dir.0, SOURCES, obj).is_err());
    }
    for obj in [
        json!({"limit":0,"query":"test"}),
        json!({"limit":17,"query":"a"}),
        json!({"query":""}),
        json!({"query":"x","limit":null}),
        json!({}),
    ] {
        assert!(call(&dir.0, ASK, obj).is_err());
    }
    let big = fs::File::create(dir.0.join("large.pdf")).unwrap();
    big.set_len(7 * 1024 * 1024).unwrap();
    assert!(load(&dir.0).is_err());
    assert_eq!(
        call(&dir.0, SOURCES, json!({"sources":["regular.md"]})).unwrap(),
        list
    );
}

#[cfg(unix)]
#[test]
fn never_follow_symlinks_and_skip_hardlinks() {
    use std::os::unix::fs::symlink;
    let dir = Folder::new();
    let other = Folder::new();
    other.put("hello/plan.md", "forbidden");
    symlink(&other.0, dir.0.join("outside")).unwrap();
    symlink(other.0.join("hello/plan.md"), dir.0.join("file.md")).unwrap();
    fs::hard_link(other.0.join("hello/plan.md"), dir.0.join("mirror.md")).unwrap();
    assert_eq!(call(&dir.0, SOURCES, json!({})).unwrap()["count"], 0);
    assert!(load(&dir.0.join("outside")).is_err());
    assert!(load(&dir.0.join("outside/hello")).is_err());
}
