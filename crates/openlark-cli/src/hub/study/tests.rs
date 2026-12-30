use super::*;
use clap::Parser;
use openlark_core::{hosted, project};
use std::collections::BTreeSet;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

const QUESTION: &str = "Budget Owner Decision Risk";
const FIRST: &str = "Budget: 700\nOwner: Lin\nDecision: 2026-02-02";
const SECOND: &str = "Budget: 800\nOwner: Lin\nRisk: pending renewal";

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
            "book-test-study-{}-{nonce}-{seq}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let folder = Self(dir.canonicalize().unwrap());
        fs::write(folder.0.join("charter.md"), FIRST).unwrap();
        fs::write(folder.0.join("minutes.md"), SECOND).unwrap();
        folder
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        for name in ["charter.md", "minutes.md"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[derive(Parser)]
struct StudyCli {
    #[command(subcommand)]
    command: StudyCommand,
}

#[test]
fn cli_and_stdio_produce_identical_results_for_each_local_tool() {
    let folder = Folder::new();
    let dir = folder.0.to_str().unwrap();
    let catalog = tools();
    assert_eq!(catalog.len(), 9);
    let mut names = BTreeSet::new();
    for item in catalog {
        let tool = item["name"].as_str().unwrap();
        assert!(names.insert(tool.to_owned()));
        let name = tool.strip_prefix(PREFIX).unwrap();
        assert_eq!(item["inputSchema"]["additionalProperties"], false);
        assert_eq!(item["annotations"]["readOnlyHint"], true);
        assert!(item["inputSchema"]["properties"].get("root").is_none());
        let mut args = vec![
            "study", name, "--root", dir, "--query", QUESTION, "--lang", "en", "--limit", "4",
        ];
        let mut fields = json!({"query":QUESTION,"lang":"en","limit":4});
        if name == "lesson" {
            args.extend(["--format", "dialogue"]);
            fields["format"] = json!("dialogue");
        }
        let cli = run(StudyCli::try_parse_from(args).unwrap().command).unwrap();
        let rpc = call(&folder.0, tool, fields).unwrap();
        assert_eq!(cli, rpc, "{name}");
        assert_eq!(rpc["status"], "ready");
        assert_eq!(rpc["action"], name);
        assert!(!rpc.to_string().contains(dir));
        let evidence = rpc["evidence"].as_array().unwrap();
        assert!((1..=4).contains(&evidence.len()));
        for e in evidence {
            for field in ["id", "locator", "revision", "snippet"] {
                assert!(!e[field].as_str().unwrap().is_empty());
            }
            assert_eq!(e["audience"], "private");
        }
    }
    assert_eq!(
        fs::read_to_string(folder.0.join("charter.md")).unwrap(),
        FIRST
    );
    assert_eq!(
        fs::read_to_string(folder.0.join("minutes.md")).unwrap(),
        SECOND
    );
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 2);
}

fn study(name: &str, input: Value) -> Value {
    let mut snapshot = hosted::workspace(None, "Researcher".into(), "2026-01-01".into());
    let first = project::add_note(&mut snapshot, None, "Charter", FIRST);
    let second = project::add_note(&mut snapshot, None, "Minutes", SECOND);
    project::add_note(&mut snapshot, None, "Other", "Budget: do-not-return");
    let mut library = notebooks::Library::default();
    let book = library.create("Research", "private").unwrap();
    for id in [first, second] {
        library
            .get_mut(&book)
            .unwrap()
            .attach(&snapshot, 1, id)
            .unwrap();
    }
    library.write(&mut snapshot, 1).unwrap();
    let req = serde_json::from_value(input).unwrap();
    let response = research(&snapshot, &book, lookup(name).unwrap(), &req).unwrap();
    assert!(!response.to_string().contains("do-not-return"));
    response
}

fn evidence<'a>(result: &'a Value, id: &Value) -> &'a Value {
    result["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == *id)
        .unwrap()
}

#[test]
fn conflicting_values_keep_distinct_references_after_chronological_sorting() {
    let input = json!({"query":QUESTION,"lang":"en"});
    let comparison = study("compare", input.clone());
    let fields = comparison["result"]["findings"].as_array().unwrap();
    for (key, status) in [
        ("budget", "conflict"),
        ("owner", "agreement"),
        ("decision", "missing"),
        ("risk", "hypothesis"),
    ] {
        let field = fields.iter().find(|f| f["field"] == key).unwrap();
        assert_eq!(field["status"], status);
        for row in field["values"].as_array().unwrap() {
            let source = evidence(&comparison, &row["sourceId"]);
            assert!(source["snippet"]
                .as_str()
                .unwrap()
                .contains(row["value"].as_str().unwrap()));
        }
    }
    let timeline = study("timeline", input);
    let first = &timeline["result"]["sections"][0];
    assert_eq!(first["date"], "2026-02-02");
    assert_eq!(first["sourceId"], timeline["evidence"][0]["id"]);
    for id in timeline["conflicts"][0]["sourceIds"].as_array().unwrap() {
        assert!(evidence(&timeline, id)["snippet"]
            .as_str()
            .unwrap()
            .starts_with("Budget"));
    }
}

#[test]
fn narration_quiz_and_map_use_only_bound_passages() {
    let lesson = study(
        "lesson",
        json!({"query":"Budget","format":"dialogue","lang":"en"}),
    );
    assert_eq!(lesson["result"]["timing"], "estimated");
    let mut end = 0;
    for chapter in lesson["result"]["chapters"].as_array().unwrap() {
        let e = evidence(&lesson, &chapter["sourceId"]);
        let lines = chapter["lines"].as_array().unwrap();
        assert_eq!(lines[0]["speaker"], 0);
        assert_eq!(lines[1]["text"], e["snippet"]);
        for line in lines {
            assert_eq!(line["startMs"], end);
            end = line["endMs"].as_u64().unwrap();
        }
    }
    assert!(end > 0);
    let quiz = study("quiz", json!({"query":"Budget"}));
    let questions = quiz["result"]["questions"].as_array().unwrap();
    assert_eq!(questions.len(), 2);
    for q in questions {
        let e = evidence(&quiz, &q["sourceId"]);
        let index = q["correctIndex"].as_u64().unwrap() as usize;
        let word = q["answers"][index].as_str().unwrap();
        assert_eq!(
            q["prompt"].as_str().unwrap().replacen("＿＿＿", word, 1),
            e["snippet"].as_str().unwrap()
        );
    }
    let graph = study("map", json!({"query":"Budget"}));
    assert_eq!(graph["result"]["inferred"], true);
    for node in graph["result"]["nodes"].as_array().unwrap() {
        let peer = &node["links"][0]["targetId"];
        assert_ne!(peer, &node["sourceId"]);
        evidence(&graph, peer);
    }
}

#[test]
fn study_citations_can_be_checked_by_book_after_a_file_changes() {
    let folder = Folder::new();
    let result = call(
        &folder.0,
        "knowledge_study_brief",
        json!({"query":"Budget"}),
    )
    .unwrap();
    let sources = result["evidence"].as_array().unwrap();
    let original = sources
        .iter()
        .find(|e| e["snippet"].as_str().unwrap().contains("700"))
        .unwrap();
    let check =
        || {
            book::call(&folder.0, "knowledge_book_verify", json!({
        "id":original["id"],"revision":original["revision"],"snippet":original["snippet"]
    })).unwrap()
        };
    assert_eq!(check()["valid"], true);
    fs::write(folder.0.join("charter.md"), FIRST.replace("700", "750")).unwrap();
    assert_eq!(check()["valid"], false);
    let revised = call(
        &folder.0,
        "knowledge_study_brief",
        json!({"query":"Budget"}),
    )
    .unwrap();
    assert!(revised.to_string().contains("Budget: 750"));
    assert!(!revised.to_string().contains("Budget: 700"));
}

#[test]
fn no_source_never_produces_a_report_or_quiz() {
    for mode in ["brief", "quiz", "lesson"] {
        let response = study(mode, json!({"query":"nonexistentquasar"}));
        assert_eq!(response["status"], "empty");
        assert_eq!(response["evidence"], json!([]));
        assert!(response["result"].is_null());
    }
}

#[test]
fn rejects_extra_capabilities_unknown_modes_and_oversize_data() {
    let folder = Folder::new();
    let name = "knowledge_study_brief";
    for args in [
        json!(null),
        json!([]),
        json!({}),
        json!({"query":0}),
        json!({"query":"    "}),
        json!({"query":"two\nlines"}),
        json!({"query":"项".repeat(MAX_QUERY+1)}),
        json!({"query":"Budget","root":"another"}),
        json!({"query":"Budget","out":"brief.pdf"}),
        json!({"query":"Budget","model":"somewhere"}),
        json!({"query":"Budget","format":"dialogue"}),
        json!({"query":"Budget","limit":0}),
        json!({"query":"Budget","limit":13}),
        json!({"query":"Budget","lang":"unknown"}),
    ] {
        assert!(call(&folder.0, name, args).is_err());
    }
    assert!(call(
        &folder.0,
        "knowledge_study_lesson",
        json!({"query":"Budget","format":"audio"})
    )
    .is_err());
    assert!(call(&folder.0, "other_tool", json!({"query":"Budget"})).is_err());
    assert!(bounded(json!({"body":"汉".repeat(MAX_OUTPUT/2)})).is_err());
}
