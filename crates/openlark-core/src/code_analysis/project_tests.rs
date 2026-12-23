use super::*;

fn analyze(files: &[(&str, &str)]) -> ProjectFacts {
    let inputs: Vec<SourceFile> = files
        .iter()
        .map(|(path, content)| SourceFile {
            path: path.to_string(),
            lang: crate::llm_wiki::infer_language(path),
            content,
        })
        .collect();
    analyze_project(&inputs)
}

const CORE: (&str, &str) = (
    "crates/core/Cargo.toml",
    "[package]\nname = \"acme-core\"\n",
);
const APP: (&str, &str) = (
    "crates/app/Cargo.toml",
    "[package]\nname = \"acme-app\"\n[dependencies]\nacme-core = { path = \"../core\" }\nserde = \"1\"\n",
);

fn symbol<'a>(facts: &'a ProjectFacts, module: &str, name: &str) -> &'a SymbolRef {
    facts.modules[module]
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{module}::{name}"))
}

#[test]
fn packages_become_modules_and_manifests_resolve_dependencies() {
    let facts = analyze(&[
        CORE,
        ("crates/core/src/deep/nested/a.rs", "pub fn run() {}"),
        APP,
        (
            "crates/app/src/main.rs",
            "fn main() { acme_core::deep::nested::a::run(); }",
        ),
    ]);
    assert_eq!(facts.modules.keys().collect::<Vec<_>>(), ["app", "core"]);
    let app = &facts.modules["app"];
    assert_eq!(app.deps, BTreeMap::from([("core".to_string(), 1)]));
    assert!(app.external_deps.contains("serde"));
    assert_eq!(symbol(&facts, "core", "run").used_by["app"], 1);
}

#[test]
fn a_same_named_identifier_is_not_a_reference() {
    let facts = analyze(&[
        CORE,
        ("crates/core/src/lib.rs", "pub struct Config;\npub struct Shared;"),
        APP,
        (
            "crates/app/src/lib.rs",
            "use acme_core::Shared;\n// Config is documented elsewhere\npub struct Config;\npub fn f(c: Config, s: Shared) {}",
        ),
    ]);
    assert!(symbol(&facts, "core", "Config").used_by.is_empty());
    assert_eq!(symbol(&facts, "core", "Shared").used_by["app"], 1);
    assert_eq!(
        facts.modules["core"].symbols[0].name, "Shared",
        "used symbols rank first"
    );
}

#[test]
fn declared_but_unused_dependency_has_zero_weight() {
    let facts = analyze(&[
        CORE,
        ("crates/core/src/lib.rs", "pub fn x() {}"),
        APP,
        (
            "crates/app/src/lib.rs",
            "// acme_core::x() is only mentioned\npub fn y() {}",
        ),
    ]);
    assert_eq!(facts.modules["app"].deps["core"], 0);
}

#[test]
fn typescript_packages_and_relative_imports_resolve() {
    let facts = analyze(&[
        ("packages/ui/package.json", r#"{"name":"@acme/ui"}"#),
        ("packages/ui/src/index.ts", "export function Button() {}\nexport const theme = 1;"),
        ("packages/web/package.json", r#"{"name":"web","dependencies":{"@acme/ui":"*","react":"19"}}"#),
        ("packages/web/src/app.tsx", "import { Button } from '@acme/ui';\nimport { go } from './nav';\nexport const App = () => Button();"),
        ("packages/web/src/ns.ts", "import * as ui from '@acme/ui';\nexport const t = ui.theme;"),
        ("packages/web/src/nav.ts", "export function go() {}"),
    ]);
    assert_eq!(
        facts.modules["web"].deps,
        BTreeMap::from([("ui".to_string(), 2)])
    );
    assert_eq!(symbol(&facts, "ui", "Button").used_by["web"], 1);
    assert_eq!(symbol(&facts, "ui", "theme").used_by["web"], 1);
    assert!(symbol(&facts, "web", "go").used_by.is_empty());
}

#[test]
fn colliding_directory_names_get_distinct_slugs() {
    let facts = analyze(&[
        ("crates/auth/Cargo.toml", "[package]\nname = \"auth\"\n"),
        ("crates/auth/src/lib.rs", "pub fn a() {}"),
        ("packages/auth/package.json", r#"{"name":"@acme/auth"}"#),
        ("packages/auth/src/index.ts", "export const b = 1;"),
    ]);
    assert_eq!(facts.modules.len(), 2);
    let prefixes: BTreeSet<&str> = facts.modules.values().map(|m| m.prefix.as_str()).collect();
    assert_eq!(prefixes, BTreeSet::from(["crates/auth/", "packages/auth/"]));
}

#[test]
fn test_files_do_not_contribute_surfaces() {
    let facts = analyze(&[
        CORE,
        (
            "crates/core/src/lib.rs",
            "pub fn r() { Router::new().route(\"/real\", get(h)); }",
        ),
        (
            "crates/core/tests/e2e.rs",
            "fn t() { Router::new().route(\"/fake\", get(h)); }",
        ),
    ]);
    let routes: Vec<&str> = facts.modules["core"]
        .routes
        .iter()
        .map(|r| r.item.path.as_str())
        .collect();
    assert_eq!(routes, ["/real"]);
}
