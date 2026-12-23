//! Collects the files `wiki reverse` / `wiki graph` / `wiki lint` look at.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use openlark_core::code_analysis::{is_code_language, is_test_path};
use openlark_core::llm_wiki::{infer_language, CodebaseFileInput};

use crate::error::{CliError, CliResult};

/// High enough that real repositories are read whole; a cap only guards against mistakes such
/// as pointing the command at a home directory.
pub const DEFAULT_MAX_FILES: usize = 6000;

const MAX_CODE_BYTES: u64 = 1536 * 1024;
const MAX_OTHER_BYTES: u64 = 256 * 1024;

#[derive(Debug, Default)]
pub struct CodebaseScan {
    pub files: Vec<CodebaseFileInput>,
    /// Text files left out because of `max_files`.
    pub over_limit: usize,
    /// Files left out because of their size.
    pub too_large: Vec<String>,
}

/// Directories that never hold a project's own source, even when committed.
fn is_third_party_dir(name: &str) -> bool {
    matches!(name, ".git" | "node_modules" | ".openlark-wiki" | "vendor")
}

/// Build output and tool state, recognizable only by name when there is no `.gitignore` to ask.
fn is_generated_dir(name: &str) -> bool {
    matches!(
        name,
        "target"
            | "dist"
            | "build"
            | ".next"
            | ".nuxt"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".idea"
            | ".vscode"
            | ".turbo"
            | "coverage"
    )
}

fn should_skip_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    if matches!(
        name,
        "Cargo.lock"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "go.sum"
            | ".DS_Store"
    ) || name.contains(".min.")
    {
        return true;
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        ext.as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "ico"
                | "icns"
                | "pdf"
                | "wasm"
                | "zip"
                | "tar"
                | "gz"
                | "7z"
                | "o"
                | "a"
                | "so"
                | "dylib"
                | "dll"
                | "exe"
                | "bin"
                | "ttf"
                | "otf"
                | "woff"
                | "woff2"
                | "mp3"
                | "mp4"
                | "mov"
                | "sqlite"
                | "db"
                | "map"
                | "snap"
        )
    )
}

/// Tracked and untracked-but-not-ignored files, or `None` outside a git work tree.
fn git_files(root: &Path) -> Option<Vec<String>> {
    let out = Command::new("git")
        // A repository's own config must not get to run programs during a scan.
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let files: Vec<String> = out
        .stdout
        .split(|b| *b == 0)
        .filter_map(|p| std::str::from_utf8(p).ok())
        .filter(|p| !p.is_empty())
        .filter(|p| !p.split('/').any(is_third_party_dir))
        .map(str::to_string)
        .collect();
    // An ignored directory inside another repository lists nothing: walk it instead.
    (!files.is_empty()).then_some(files)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_third_party_dir(&name) && !is_generated_dir(&name) {
                walk(root, &path, out);
            }
        } else if kind.is_file() {
            let rel: PathBuf = path.strip_prefix(root).unwrap_or(&path).into();
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// What to keep first when a repository exceeds the limit.
fn priority(path: &str) -> u8 {
    let name = path.rsplit('/').next().unwrap_or(path);
    let manifest = matches!(
        name,
        "Cargo.toml" | "package.json" | "pyproject.toml" | "go.mod" | "oh-package.json5"
    );
    if manifest || path.eq_ignore_ascii_case("README.md") {
        0
    } else if !is_code_language(infer_language(path)) {
        2
    } else if is_test_path(path) {
        3
    } else {
        1
    }
}

/// Deterministically collects UTF-8 source/config/doc files in `root`, at most `max_files`.
pub fn scan_local_codebase(root: &Path, max_files: usize) -> CliResult<CodebaseScan> {
    if !root.exists() {
        return Err(CliError::Message(format!(
            "repository path does not exist: {}",
            root.display()
        )));
    }
    if !root.is_dir() {
        return Err(CliError::Message(format!(
            "repository path is not a directory: {}",
            root.display()
        )));
    }
    let mut paths = git_files(root).unwrap_or_else(|| {
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out
    });
    paths.retain(|p| !should_skip_file(p));
    paths.sort_by(|a, b| priority(a).cmp(&priority(b)).then_with(|| a.cmp(b)));
    paths.dedup();

    let mut scan = CodebaseScan::default();
    for rel in paths {
        if scan.files.len() >= max_files.max(1) {
            scan.over_limit += 1;
            continue;
        }
        let path = root.join(&rel);
        // `symlink_metadata`: a link could lead outside the repository.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let limit = if is_code_language(infer_language(&rel)) {
            MAX_CODE_BYTES
        } else {
            MAX_OTHER_BYTES
        };
        if meta.len() > limit {
            scan.too_large.push(rel);
            continue;
        }
        if let Some(content) = fs::read(&path).ok().and_then(|b| String::from_utf8(b).ok()) {
            scan.files.push(CodebaseFileInput {
                rel_path: rel,
                content,
            });
        }
    }
    scan.files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("openlark-scan-{}-{name}", std::process::id()));
        for (path, body) in [
            ("a_notes.md", "notes"),
            ("crates/x/Cargo.toml", "[package]"),
            ("crates/x/src/lib.rs", "pub fn x() {}"),
            ("crates/x/tests/t.rs", "#[test] fn t() {}"),
            ("node_modules/dep/index.js", "module.exports = 1"),
            ("target/debug/out.rs", "fn generated() {}"),
        ] {
            let p = dir.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        TempDir(dir)
    }

    fn paths(scan: &CodebaseScan) -> Vec<&str> {
        scan.files.iter().map(|f| f.rel_path.as_str()).collect()
    }

    #[test]
    fn skips_dependencies_and_build_output() {
        let dir = fixture("skip");
        let scan = scan_local_codebase(&dir.0, 100).unwrap();
        assert_eq!(
            paths(&scan),
            [
                "a_notes.md",
                "crates/x/Cargo.toml",
                "crates/x/src/lib.rs",
                "crates/x/tests/t.rs"
            ]
        );
        assert_eq!(scan.over_limit, 0);
    }

    #[test]
    fn limit_keeps_manifests_and_source_first() {
        let dir = fixture("limit");
        let scan = scan_local_codebase(&dir.0, 2).unwrap();
        assert_eq!(paths(&scan), ["crates/x/Cargo.toml", "crates/x/src/lib.rs"]);
        assert_eq!(scan.over_limit, 2);
    }
}
