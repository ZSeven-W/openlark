use super::*;
use crate::formats::SourceFile;
use base64::{engine::general_purpose::STANDARD, Engine};
use openlark_ooxml::extract::extract_text_for_index;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const MAX_IMPORT: usize = 20 * 1024 * 1024;
const TOTAL_BOUND: usize = 60 * 1024 * 1024;

#[derive(Default, Debug)]
pub struct Batch {
    pub added: usize,
    pub duplicates: usize,
    pub warnings: Vec<String>,
}

fn blob_key(workspace: u64) -> String {
    format!("hub:{workspace}:notebookfiles")
}

pub fn source_data(s: &WorkspaceSnapshot, w: u64, edition: &Edition) -> Option<String> {
    if !work(s, w) || edition.file.is_empty() {
        return None;
    }
    let data = s.projects.get(&blob_key(w))?.get(&edition.file)?.as_str()?;
    if data.len() > MAX_IMPORT.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    (format!("{:x}", Sha256::digest(&bytes)) == edition.file).then(|| data.to_owned())
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map_or(String::new(), |p| p.1.to_ascii_lowercase())
}

fn name(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |p| p.0)
}

fn supported(path: &str) -> bool {
    !path.is_empty()
        && path.len() < 1024
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.') && p != "__MACOSX")
}

fn parse_time(value: &str) -> Option<u64> {
    let mut it = value.split_whitespace().next()?.rsplit(':');
    let (s, ms) = it.next()?.split_once(['.', ','])?;
    if ms.len() != 3 {
        return None;
    }
    let secs = s.parse::<u64>().ok()?;
    let minutes = it.next()?.parse::<u64>().ok()?;
    let h = it.next().unwrap_or("0").parse::<u64>().ok()?;
    if it.next().is_some() || h > 999 || minutes > 59 || secs > 59 {
        return None;
    }
    Some((h * 3600 + minutes * 60 + secs) * 1000 + ms.parse::<u64>().ok()?)
}
fn captions(src: &str, v: &mut Edition) {
    let mut lines = src.lines().peekable();
    let mut idx = 0;
    while let Some(line) = lines.next() {
        let Some((start, end)) = line.split_once("-->") else {
            continue;
        };
        let (Some(a), Some(b)) = (parse_time(start), parse_time(end)) else {
            continue;
        };
        if a >= b {
            continue;
        }
        let mut body = String::new();
        while let Some(next) = lines.peek() {
            if next.trim().is_empty() || next.contains("-->") {
                break;
            }
            body.push_str(lines.next().unwrap().trim());
            body.push(' ');
        }
        v.push(format!("time:{a}:{b}:{idx}"), &body);
        idx += 1;
    }
}

/// Preserve the physical order of a conventional PDF page tree, not the order
/// of arbitrary resource streams in the file. Never invent a page for an
/// unsupported object stream: unpaged extracts receive a text locator instead.
fn pdf(data: &[u8], v: &mut Edition) {
    use regex::bytes::Regex;
    if !data.starts_with(b"%PDF-") {
        v.error = "Invalid PDF".into();
        return;
    }
    let header = Regex::new(r"(?-u)(?s)(\d+)\s+\d+\s+obj\b(.*?)endobj").unwrap();
    let reference = Regex::new(r"(?-u)(\d+)\s+\d+\s+R").unwrap();
    let root = Regex::new(r"(?-u)/Pages\s+(\d+)\s+\d+\s+R").unwrap();
    let children = Regex::new(r"(?-u)(?s)/Kids\s*\[([^\]]*)\]").unwrap();
    let page = Regex::new(r"(?-u)/Type\s*/Page\b").unwrap();
    let contents = Regex::new(r"(?-u)(?s)/Contents\s*(\[[^\]]*\]|\d+\s+\d+\s+R)").unwrap();
    let mut objects = HashMap::new();
    let mut stack = vec![];
    for cap in header.captures_iter(data).take(12_000) {
        let value = cap.get(2).unwrap().as_bytes();
        if let Some(top) = root.captures(value) {
            stack = vec![top[1].to_vec()]
        }
        objects.insert(cap[1].to_vec(), value);
    }
    let mut scanned = BTreeSet::new();
    let mut n = 0;
    let mut bytes = 0;
    while let Some(id) = stack.pop() {
        if !scanned.insert(id.clone()) {
            continue;
        }
        let Some(object) = objects.get(&id) else {
            continue;
        };
        if let Some(k) = children.captures(object) {
            let ids = reference
                .captures_iter(&k[1])
                .take(12000)
                .map(|c| c[1].to_vec())
                .collect::<Vec<_>>();
            stack.extend(ids.into_iter().rev());
            continue;
        }
        if !page.is_match(object) {
            continue;
        }
        n += 1;
        let Some(parts) = contents.captures(object) else {
            continue;
        };
        let mut index = 0;
        for r in reference.captures_iter(&parts[1]) {
            let Some(stream) = objects.get(&r[1]) else {
                continue;
            };
            bytes += stream.len();
            if bytes > MAX_IMPORT || n > 2000 || v.rows.len() >= MAX_ROWS {
                v.error = "PDF limit exceeded".into();
                return;
            }
            if let Some(text) = extract_text_for_index("p.pdf", "application/pdf", stream) {
                for line in text.lines() {
                    v.push(format!("page:{n}:{index}"), line);
                    index += 1;
                }
            }
        }
    }
    if v.rows.is_empty() {
        if let Some(text) = extract_text_for_index("p.pdf", "application/pdf", data) {
            for (i, line) in text.lines().enumerate() {
                v.push(format!("text:{i}"), line)
            }
        }
    }
}

fn extract(f: &SourceFile, sidecar: Option<&SourceFile>, owner: &str) -> Outcome<Edition> {
    let mut v = Edition {
        path: f.path.clone(),
        file: format!("{:x}", Sha256::digest(&f.data)),
        date: chrono::Utc::now().to_rfc3339(),
        owner: owner.into(),
        ..Default::default()
    };
    let ext = extension(&f.path);
    let kind = match ext.as_str() {
        "pdf" => "pdf",
        "html" | "htm" => "web",
        "srt" | "vtt" => "captions",
        "mp3" | "wav" | "opus" | "ogg" | "m4a" | "mp4" | "mov" | "webm" => "transcript",
        "png" | "webp" | "jpg" | "jpeg" => "image",
        "md" | "markdown" | "txt" => "markdown",
        "rs" | "jsx" | "tsx" | "ts" | "js" | "go" | "py" | "kt" | "java" | "swift" | "cpp"
        | "sql" | "toml" | "cs" | "css" => "code",
        "docx" | "xlsx" | "pptx" | "csv" | "tsv" => "attachment",
        _ => return Err("Unsupported file type".into()),
    };
    v.kind = kind.into();
    match kind {
        "pdf" => pdf(&f.data, &mut v),
        "image" => v.error = "OCR required".into(),
        "transcript" | "captions" => {
            if let Some(caption) = sidecar.or_else(|| (kind == "captions").then_some(f)) {
                captions(
                    std::str::from_utf8(&caption.data).map_err(|_| "Captions must be UTF-8")?,
                    &mut v,
                );
                if v.rows.is_empty() {
                    v.error = "No valid caption cues".into()
                }
            } else {
                v.error = "Add a matching SRT or VTT, or authorize transcription".into()
            }
        }
        "markdown" | "code" => {
            let body = std::str::from_utf8(&f.data).map_err(|_| "Expected UTF-8 text")?;
            for (i, line) in body.lines().enumerate() {
                v.push(format!("line:{i}"), line)
            }
        }
        _ => {
            if let Some(body) = extract_text_for_index(&f.path, "", &f.data) {
                for (i, line) in body.lines().enumerate() {
                    v.push(format!("text:{i}"), line)
                }
            }
        }
    }
    v.finalize(1);
    Ok(v)
}

fn record(book: &mut Book, v: Edition, report: &mut Batch) -> Outcome<()> {
    if book.sources.iter().any(|s| {
        s.revisions
            .last()
            .is_some_and(|old| old.revision == v.revision)
    }) {
        report.duplicates += 1;
        return Ok(());
    }
    if !v.error.is_empty() {
        report.warnings.push(format!("{} · {}", v.path, v.error))
    }
    if let Some(source) = book
        .sources
        .iter_mut()
        .find(|s| s.doc_id == 0 && s.title == v.path)
    {
        if source.revisions.len() >= 20 {
            return Err("Version history full".into());
        }
        source.revisions.push(v);
        source.synced = now();
    } else {
        if book.sources.len() >= MAX_SOURCES {
            return Err("Notebook full".into());
        }
        book.sources.push(Source {
            id: format!("file-{}", digest(&v.path)),
            title: v.path.clone(),
            included: true,
            revisions: vec![v],
            synced: now(),
            ..Default::default()
        })
    }
    report.added += 1;
    Ok(())
}

/// Staged parsing allows cancellation without partially changing a workspace.
pub struct ImportTask {
    pub workspace: u64,
    pub notebook: String,
    owner: String,
    sources: Vec<SourceFile>,
    index: usize,
    sidecars: HashMap<String, usize>,
    prepared: Vec<(usize, Edition)>,
    report: Batch,
}
impl ImportTask {
    pub fn begin(
        s: &WorkspaceSnapshot,
        w: u64,
        notebook: &str,
        files: Vec<SourceFile>,
    ) -> Outcome<Self> {
        if files.is_empty()
            || files.len() > MAX_SOURCES
            || files.iter().map(|f| f.data.len()).sum::<usize>() > MAX_IMPORT
        {
            return Err("Select up to 512 files and 20 MiB per batch".into());
        }
        if files.iter().any(|f| !supported(&f.path)) {
            return Err("Invalid source path".into());
        }
        Library::read(s, w).get(notebook)?;
        let sidecars = files
            .iter()
            .enumerate()
            .filter(|(_, f)| matches!(extension(&f.path).as_str(), "vtt" | "srt"))
            .map(|(idx, f)| (name(&f.path).to_owned(), idx))
            .collect();
        Ok(Self {
            workspace: w,
            notebook: notebook.into(),
            owner: s.user.name.clone(),
            sources: files,
            index: 0,
            sidecars,
            prepared: vec![],
            report: Batch::default(),
        })
    }
    pub fn progress(&self) -> (usize, usize) {
        (self.index, self.sources.len())
    }
    pub fn advance(&mut self) -> bool {
        for _ in 0..4 {
            let Some(f) = self.sources.get(self.index) else {
                break;
            };
            let side = self
                .sidecars
                .get(name(&f.path))
                .and_then(|idx| self.sources.get(*idx));
            match extract(f, side, &self.owner) {
                Ok(v) => self.prepared.push((self.index, v)),
                Err(err) => self.report.warnings.push(format!("{} · {err}", f.path)),
            }
            self.index += 1;
            if f.data.len() > 256 * 1024 {
                break;
            }
        }
        self.index == self.sources.len()
    }
    pub fn commit(self, s: &mut WorkspaceSnapshot, remaining: Option<u64>) -> Outcome<Batch> {
        if self.index != self.sources.len() {
            return Err("Import is still parsing".into());
        }
        let w = self.workspace;
        let mut lib: Library = super::super::try_load(s, w, AREA)?;
        let book = lib.get_mut(&self.notebook)?;
        let mut report = self.report;
        let mut incoming = std::collections::BTreeMap::new();
        for (idx, v) in self.prepared {
            let key = v.file.clone();
            let n = report.added;
            record(book, v, &mut report)?;
            if n != report.added {
                incoming.insert(key, STANDARD.encode(&self.sources[idx].data));
            }
        }
        if report.added == 0 {
            return Ok(report);
        }
        let mut trial = s.clone();
        lib.write(&mut trial, w)?;
        let blobs = trial
            .projects
            .entry(blob_key(w))
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Invalid file store")?;
        for (key, data) in incoming {
            blobs.insert(key, Value::String(data));
        }
        let bytes = serde_json::to_vec(&trial)
            .map_err(|_| "Invalid workspace")?
            .len();
        if bytes > TOTAL_BOUND {
            return Err("Workspace too large after import".into());
        }
        if let Some(remaining) = remaining {
            let old = serde_json::to_vec(s)
                .map_err(|_| "Invalid workspace")?
                .len();
            if bytes.saturating_sub(old) as u64 > remaining {
                return Err("Not enough storage".into());
            }
        }
        *s = trial;
        Ok(report)
    }
}

pub fn add_files(
    s: &mut WorkspaceSnapshot,
    w: u64,
    notebook: &str,
    files: &[SourceFile],
) -> Outcome<Batch> {
    let mut task = ImportTask::begin(s, w, notebook, files.to_vec())?;
    while !task.advance() {}
    task.commit(s, None)
}

pub fn recognize(
    s: &mut WorkspaceSnapshot,
    w: u64,
    notebook: &str,
    source: &str,
    revision: &str,
    parsed: &Value,
) -> Outcome<()> {
    let mut lib: Library = super::super::try_load(s, w, AREA)?;
    // A host request can finish after the user has excluded a folder or
    // unchecked its source. Recheck the selection before accepting the result.
    let book = lib.get(notebook)?;
    let src = book
        .sources
        .iter()
        .find(|src| src.id == source && src.doc_id == 0 && src.included)
        .ok_or("Source unavailable")?;
    let current = src
        .revisions
        .last()
        .filter(|e| e.revision == revision && !book.excludes(&e.path))
        .ok_or("Source changed; review again")?;
    if !matches!(current.kind.as_str(), "transcript" | "image" | "pdf")
        || src.pinned.is_some()
        || src.revisions.len() >= 20
    {
        return Err("Source is pinned or unsupported".into());
    }
    let mut v = current.clone();
    v.error.clear();
    v.rows.clear();
    if let Some(segments) = parsed["segments"].as_array() {
        for (i, item) in segments.iter().take(MAX_ROWS).enumerate() {
            if let (Some(start), Some(end), Some(text)) = (
                item["start"].as_f64(),
                item["end"].as_f64(),
                item["text"].as_str(),
            ) {
                if start >= 0. && end > start {
                    v.push(
                        format!(
                            "time:{}:{}:{i}",
                            (start * 1000.) as u64,
                            (end * 1000.) as u64
                        ),
                        text,
                    )
                }
            }
        }
    } else if let Some(pages) = parsed["pages"].as_array() {
        for (i, p) in pages.iter().take(2000).enumerate() {
            if let Some(body) = p.as_str().or_else(|| p["text"].as_str()) {
                for (j, line) in body.lines().enumerate() {
                    v.push(format!("page:{}:{j}", i + 1), line)
                }
            }
        }
    } else if let Some(text) = parsed["text"].as_str() {
        if text.starts_with("[OCR fallback:") {
            return Err("No recognized text".into());
        }
        for (i, line) in text.lines().enumerate() {
            v.push(format!("text:{i}"), line)
        }
    }
    v.finalize(1);
    if !v.error.is_empty() {
        return Err(v.error);
    }
    if v.revision != revision {
        v.date = chrono::Utc::now().to_rfc3339();
        let src = lib.get_mut(notebook)?.source(source)?;
        src.revisions.push(v);
        src.synced = now();
    }
    lib.write(s, w)
}
