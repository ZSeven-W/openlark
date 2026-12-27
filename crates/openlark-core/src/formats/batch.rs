use super::convert::{convert, Content, Converted};
use super::*;
use crate::project;

/// Preview is local UI state. No file is saved until explicitly selected and applied.
#[derive(Debug, Clone)]
pub struct ImportRow {
    pub path: String,
    pub bytes: usize,
    pub digest: String,
    pub kind: &'static str,
    pub selected: bool,
    pub match_id: Option<u64>,
    pub conflict: Option<String>,
    pub duplicate: Option<String>,
    pub error: Option<String>,
    pub comparison: Option<(String, String)>,
    family: String,
    converted: Option<Converted>,
    content_size: usize,
    payloads: Vec<(String, usize)>,
}

impl ImportRow {
    pub fn available(&self) -> bool {
        self.error.is_none() && self.converted.is_some()
    }
    pub fn sample(&self) -> &str {
        self.converted
            .as_ref()
            .map(|x| x.sample.as_str())
            .unwrap_or_default()
    }
    pub fn columns(&self) -> &[ColumnPreview] {
        self.converted
            .as_ref()
            .map(|x| x.columns.as_slice())
            .unwrap_or_default()
    }
    pub fn warnings(&self) -> &[String] {
        self.converted
            .as_ref()
            .map(|x| x.warnings.as_slice())
            .unwrap_or_default()
    }
    pub fn incoming_text(&self) -> Option<&str> {
        if let Content::Note(note) = &self.converted.as_ref()?.content {
            Some(note)
        } else {
            None
        }
    }
    fn failed(path: String, error: String) -> Self {
        Self {
            path,
            error: Some(error),
            kind: "error",
            bytes: 0,
            digest: String::new(),
            selected: false,
            match_id: None,
            conflict: None,
            duplicate: None,
            comparison: None,
            family: String::new(),
            converted: None,
            content_size: 0,
            payloads: vec![],
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImportPlan {
    pub rows: Vec<ImportRow>,
    pub remaining_bytes: Option<u64>,
}

/// One-step undo across sessions; a changed record must never be erased.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Receipt {
    pub id: String,
    pub batch: String,
    pub created: BTreeMap<u64, String>,
    pub assets: BTreeMap<String, String>,
    pub count: usize,
}

fn fingerprint(s: &WorkspaceSnapshot, id: u64) -> Result<String, String> {
    let value = (
        s.docs.iter().find(|v| v.id == id),
        s.doc_contents.iter().find(|v| v.doc_id == id),
        s.sheets.iter().find(|v| v.doc_id == id),
        s.slides.iter().find(|v| v.doc_id == id),
        s.boards.iter().find(|v| v.doc_id == id),
    );
    serde_json::to_vec(&value)
        .map(|bytes| hash(&bytes))
        .map_err(|e| e.to_string())
}

fn item_title(file: &str) -> &str {
    let name = split(file).1;
    if ext(name) == "base" {
        return name;
    }
    name.rsplit_once('.')
        .map(|(title, _)| title)
        .unwrap_or(name)
}

fn item_path(path: &str) -> String {
    let (dir, _) = split(path);
    if dir.is_empty() {
        item_title(path).into()
    } else {
        format!("{dir}/{}", item_title(path))
    }
}

pub fn preview(
    s: &WorkspaceSnapshot,
    files: Vec<SourceFile>,
    opts: &ImportOptions,
) -> Result<ImportPlan, String> {
    PreviewTask::new(files, opts)?.finish(s)
}

/// Convert a bounded number of files per UI tick. The catalog and name
/// conflicts are evaluated against the *current* snapshot at completion.
pub struct PreviewTask {
    raw: std::vec::IntoIter<SourceFile>,
    done: Vec<(String, usize, Result<Converted, String>)>,
    opts: ImportOptions,
    plan: ImportPlan,
}
impl PreviewTask {
    pub fn new(files: Vec<SourceFile>, opts: &ImportOptions) -> Result<Self, String> {
        if files.len() > MAX_FILES {
            return Err("Select at most 4096 files at once".into());
        }
        let mut plan = ImportPlan {
            remaining_bytes: opts.remaining_bytes,
            ..Default::default()
        };
        let mut total = 0usize;
        let mut inputs = Vec::new();
        for f in files {
            if !files::safe(&f.path) {
                if !files::hidden(&f.path) {
                    plan.rows
                        .push(ImportRow::failed("—".into(), "Unsafe relative path".into()));
                }
                continue;
            }
            let items = if ext(&f.path) == "zip" {
                let mut issues = Vec::new();
                match files::unpack_review(&f.data, &mut issues) {
                    Ok(entries) => {
                        if entries.len() + issues.len() + inputs.len() + plan.rows.len() > MAX_FILES
                        {
                            return Err("Too many files across archives".into());
                        }
                        plan.rows.extend(
                            issues
                                .into_iter()
                                .map(|(path, reason)| ImportRow::failed(path, reason)),
                        );
                        entries
                    }
                    Err(error) => {
                        plan.rows.push(ImportRow::failed(f.path, error));
                        continue;
                    }
                }
            } else {
                vec![f]
            };
            for item in items {
                total = total
                    .checked_add(item.data.len())
                    .ok_or("Files too large")?;
                if total > MAX_ARCHIVE || inputs.len() >= MAX_FILES {
                    return Err("Batch exceeds 4096 files or 64 MiB".into());
                }
                inputs.push(item);
            }
        }
        inputs.sort_by(|a, b| a.path.cmp(&b.path));

        Ok(Self {
            raw: inputs.into_iter(),
            done: Vec::new(),
            opts: opts.clone(),
            plan,
        })
    }
    /// Returns (converted, total, next path) without exposing source bytes.
    pub fn progress(&self) -> (usize, usize, &str) {
        (
            self.done.len(),
            self.done.len() + self.raw.len(),
            self.raw
                .as_slice()
                .first()
                .map(|f| f.path.as_str())
                .unwrap_or_default(),
        )
    }
    pub fn advance(&mut self) -> bool {
        let mut size = 0;
        for file in self.raw.by_ref().take(24) {
            let result = convert(&file, &self.opts);
            size += file.data.len();
            self.done.push((file.path, file.data.len(), result));
            if size >= 512 * 1024 {
                break;
            }
        }
        self.raw.len() == 0
    }
    pub fn finish(mut self, s: &WorkspaceSnapshot) -> Result<ImportPlan, String> {
        while !self.advance() {}
        let catalog = Catalog::read(s)?;
        let mut plan = self.plan;
        let docs: BTreeMap<_, _> = s
            .docs
            .iter()
            .filter(|d| !d.trashed)
            .map(|d| (project::path(s, d.id).to_lowercase(), d.id))
            .collect();
        let families: BTreeMap<_, _> = docs
            .iter()
            .map(|(p, id)| (versions::family(p), *id))
            .collect();
        let mut groups = BTreeMap::<String, usize>::new();
        let mut digests: BTreeMap<_, _> = catalog
            .assets
            .iter()
            .map(|(path, digest)| (digest.clone(), path.clone()))
            .collect();
        let mut claimed = BTreeSet::new();

        for (path, bytes, result) in self.done {
            let converted = match result {
                Ok(converted) => converted,
                Err(err) => {
                    plan.rows.push(ImportRow::failed(path, err));
                    continue;
                }
            };
            let kind = converted.content.kind();
            let digest = converted.origin.digest.clone();
            let family = if kind == "attachment" {
                format!("asset:{}", path.to_lowercase())
            } else {
                versions::family(&item_path(&path))
            };
            let match_id = docs
                .get(&item_path(&path).to_lowercase())
                .or_else(|| families.get(&family))
                .copied();
            // Preview estimates are reused across redraws. Avoid serializing a large
            // workbook and hashing each picture on every pointer event.
            let content_size = match &converted.content {
                Content::Note(s) => s.len(),
                Content::Sheet(w) => serde_json::to_vec(w).map(|a| a.len()).unwrap_or_default(),
                Content::Board(b) => serde_json::to_vec(b).map(|a| a.len()).unwrap_or_default(),
                Content::Slides(p) => serde_json::to_vec(p).map(|a| a.len()).unwrap_or_default(),
                Content::Asset => 0,
            };
            let payloads = converted
                .assets
                .iter()
                .map(|a| (hash(&a.data), a.data.len().div_ceil(3) * 4))
                .filter(|(digest, _)| !catalog.blobs.contains_key(digest))
                .collect();
            let mut row = ImportRow {
                comparison: match_id
                    .map(|id| versions::compare(s, None, Some(id), &converted.content)),
                family: family.clone(),
                content_size,
                payloads,
                path: path.clone(),
                bytes,
                digest: digest.clone(),
                kind,
                match_id,
                selected: true,
                conflict: None,
                duplicate: None,
                error: None,
                converted: Some(converted),
            };
            let existing = catalog.items.iter().any(|(id, item)| {
                item.path == path
                    && item.digest == digest
                    && s.docs.iter().any(|d| d.id == *id && !d.trashed)
            });
            if existing || catalog.assets.get(&path) == Some(&digest) {
                row.error = Some("Already imported".into());
                row.selected = false;
            } else if kind == "attachment" {
                let collision = catalog.assets.keys().any(|p| p.eq_ignore_ascii_case(&path));
                if collision {
                    row.error = Some("Attachment path in use — rename the incoming file".into());
                    row.selected = false;
                }
                if let Some(other) = digests.get(&digest) {
                    row.duplicate = Some(other.clone());
                }
                digests.insert(digest, path.clone());
            } else if let Some(id) = match_id {
                row.selected = false;
                row.conflict = Some(project::path(s, id));
            }
            let claim = if kind == "attachment" {
                path.clone()
            } else {
                item_path(&path)
            };
            if !claimed.insert(claim.to_lowercase()) {
                row.conflict = Some(claim);
                row.selected = false;
            }
            if row.available() {
                if let Some(&i) = groups.get(&family) {
                    let other = &mut plan.rows[i];
                    let (a, b) = versions::compare(
                        s,
                        other.converted.as_ref().map(|c| &c.content),
                        None,
                        &row.converted.as_ref().unwrap().content,
                    );
                    other.selected = false;
                    other.conflict = Some(row.path.clone());
                    other.comparison = Some((b.clone(), a.clone()));
                    row.selected = false;
                    row.conflict = Some(other.path.clone());
                    row.comparison = Some((a, b));
                } else {
                    groups.insert(family, plan.rows.len());
                }
            }
            plan.rows.push(row);
        }
        Ok(plan)
    }
}

impl ImportPlan {
    pub fn toggle(&mut self, index: usize) {
        if let Some(row) = self.rows.get(index) {
            if !row.available() {
                return;
            }
            let on = !row.selected;
            let target = row.family.clone();
            if on {
                for (i, r) in self.rows.iter_mut().enumerate() {
                    if i != index && r.family == target {
                        r.selected = false;
                    }
                }
            }
            self.rows[index].selected = on;
        }
    }
    pub fn selected(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.selected && r.available())
            .count()
    }
    pub fn estimate(&self) -> usize {
        let mut unique = BTreeSet::new();
        let mut sum = 0usize;
        for row in self.rows.iter().filter(|r| r.selected && r.available()) {
            sum = sum.saturating_add(row.content_size);
            for (digest, size) in &row.payloads {
                if unique.insert(digest) {
                    sum = sum.saturating_add(*size);
                }
            }
        }
        sum
    }
    pub fn apply(
        &self,
        s: &mut WorkspaceSnapshot,
        workspace_id: u64,
        now: &str,
    ) -> Result<Receipt, String> {
        if !s.workspaces.iter().any(|w| w.id == workspace_id) {
            return Err("Workspace no longer exists".into());
        }
        if self.estimate() > SNAPSHOT_LIMIT {
            return Err("Selection exceeds 64 MiB. Select fewer files.".into());
        }
        let mut catalog = Catalog::read(s)?;
        let mut next = s.clone();
        let bytes_before = serde_json::to_vec(&next).map_err(|e| e.to_string())?.len();
        let mut receipt = Receipt::default();
        let mut matched = BTreeSet::new();
        for row in self.rows.iter().filter(|r| r.selected && r.available()) {
            let item = row.converted.as_ref().ok_or("Invalid selection")?;
            let path = &item.origin.path;
            if !matched.insert(path.to_lowercase()) {
                return Err(format!("Choose only one version of {path}"));
            }
            if catalog.items.iter().any(|(id, existing)| {
                existing.digest == item.origin.digest
                    && existing.path == *path
                    && next.docs.iter().any(|d| d.id == *id && !d.trashed)
            }) {
                continue;
            }
            for asset in &item.assets {
                let digest = hash(&asset.data);
                if let Some(current) = catalog.assets.get(&asset.path) {
                    if *current != digest {
                        return Err(format!("Attachment changed: {}", asset.path));
                    }
                    continue;
                }
                if !files::safe(&asset.path) {
                    return Err("Unsafe embedded image path".into());
                }
                catalog.assets.insert(asset.path.clone(), digest.clone());
                receipt.assets.insert(asset.path.clone(), digest.clone());
                catalog
                    .blobs
                    .entry(digest)
                    .or_insert_with(|| STANDARD.encode(&asset.data));
            }
            if matches!(item.content, Content::Asset) {
                if receipt.assets.contains_key(path) {
                    receipt.count += 1;
                }
                continue;
            }
            let mut parent = None;
            for folder in split(path).0.split('/').filter(|x| !x.is_empty()) {
                parent = Some(match find(&next, workspace_id, parent, folder) {
                    Some(d) if d.kind == "folder" && d.title == folder => d.id,
                    Some(_) => return Err(format!("Folder name conflict: {folder}")),
                    None => {
                        let id = project::add_item(&mut next, parent, folder, "folder");
                        stamp(&mut next, id, workspace_id, now);
                        receipt.created.insert(id, fingerprint(&next, id)?);
                        id
                    }
                });
            }
            let title = item_title(path);
            let mut new_title = title.to_owned();
            if let Some(current) = find(&next, workspace_id, parent, title) {
                if row.match_id != Some(current.id) {
                    return Err(format!("Changed since preview: {path}"));
                }
                for n in 2..=MAX_FILES + 2 {
                    new_title = format!("{title} ({n})");
                    if find(&next, workspace_id, parent, &new_title).is_none() {
                        break;
                    }
                }
                if find(&next, workspace_id, parent, &new_title).is_some() {
                    return Err("Too many copies".into());
                }
            }
            let id = match &item.content {
                Content::Note(markdown) => {
                    project::add_note(&mut next, parent, &new_title, markdown)
                }
                Content::Sheet(book) => {
                    let id = project::add_item(&mut next, parent, &new_title, "sheet");
                    let mut book = book.clone();
                    book.doc_id = id;
                    book.title = new_title.clone();
                    next.sheets.push(book);
                    id
                }
                Content::Slides(deck) => {
                    let id = project::add_item(&mut next, parent, &new_title, "slides");
                    let mut deck = deck.clone();
                    deck.doc_id = id;
                    deck.title = new_title.clone();
                    next.slides.push(deck);
                    id
                }
                Content::Board(board) => {
                    let id = project::add_item(&mut next, parent, &new_title, "board");
                    let mut board = board.clone();
                    board.doc_id = id;
                    board.title = new_title.clone();
                    next.boards.push(board);
                    id
                }
                Content::Asset => continue,
            };
            stamp(&mut next, id, workspace_id, now);
            catalog.items.insert(id, item.origin.clone());
            receipt.created.insert(id, fingerprint(&next, id)?);
            receipt.count += 1;
        }
        if receipt.count == 0 {
            return Ok(receipt);
        }
        // A corrected archive may fill only the missing rows of the last batch.
        // Preserve the original undo boundary when the path set is identical
        // and some actual objects are known to be from that transaction.
        let mut paths: Vec<_> = self.rows.iter().map(|r| r.path.as_str()).collect();
        paths.sort_unstable();
        receipt.batch =
            hash(&serde_json::to_vec(&(workspace_id, paths)).map_err(|e| e.to_string())?);
        if let Some(previous) = &catalog.latest {
            let retry = previous.batch == receipt.batch
                && self.rows.iter().any(|r| {
                    r.error.as_deref() == Some("Already imported")
                        && (previous.assets.get(&r.path) == Some(&r.digest)
                            || previous.created.keys().any(|id| {
                                catalog
                                    .items
                                    .get(id)
                                    .is_some_and(|old| old.path == r.path && old.digest == r.digest)
                            }))
                });
            if retry {
                receipt.created.extend(previous.created.clone());
                receipt.assets.extend(previous.assets.clone());
                receipt.count += previous.count;
            }
        }
        receipt.id = hash(&serde_json::to_vec(&receipt).map_err(|e| e.to_string())?);
        catalog.latest = Some(receipt.clone());
        catalog.write(&mut next)?;
        let bytes = serde_json::to_vec(&next).map_err(|e| e.to_string())?.len();
        if bytes > SNAPSHOT_LIMIT {
            return Err("Workspace would exceed 64 MiB. Select fewer files.".into());
        }
        if self
            .remaining_bytes
            .is_some_and(|left| bytes.saturating_sub(bytes_before) as u64 > left)
        {
            return Err("Not enough remaining storage".into());
        }
        *s = next;
        Ok(receipt)
    }
}

fn find<'a>(
    s: &'a WorkspaceSnapshot,
    ws: u64,
    parent: Option<u64>,
    title: &str,
) -> Option<&'a DocMeta> {
    s.docs.iter().find(|d| {
        d.workspace_id == ws
            && !d.trashed
            && d.parent_id == parent
            && d.title.to_lowercase() == title.to_lowercase()
    })
}
fn stamp(s: &mut WorkspaceSnapshot, id: u64, ws: u64, now: &str) {
    if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
        d.workspace_id = ws;
        if !now.is_empty() {
            d.created_at = now.into();
            d.updated_at = now.into();
        }
    }
}

impl Receipt {
    /// Roll back only untouched objects. Keep ancestor folders and attached files
    /// of user-edited documents and objects referenced by other project records.
    pub fn undo(&self, s: &mut WorkspaceSnapshot) -> Result<usize, String> {
        let mut catalog = Catalog::read(s)?;
        if catalog.latest.as_ref() != Some(self) {
            return Err("Import history has changed".into());
        }
        let mut remove = BTreeSet::new();
        for (&id, expected) in &self.created {
            if fingerprint(s, id)? == *expected && !crate::references::has_dependents(s, id) {
                remove.insert(id);
            }
        }
        loop {
            let before = remove.len();
            for d in &s.docs {
                if !remove.contains(&d.id) {
                    if let Some(id) = d.parent_id {
                        remove.remove(&id);
                    }
                }
            }
            if before == remove.len() {
                break;
            }
        }
        let mut next = s.clone();
        next.docs.retain(|d| !remove.contains(&d.id));
        next.doc_contents.retain(|d| !remove.contains(&d.doc_id));
        next.sheets.retain(|d| !remove.contains(&d.doc_id));
        next.boards.retain(|d| !remove.contains(&d.doc_id));
        next.slides.retain(|d| !remove.contains(&d.doc_id));
        next.visits.retain(|id, _| !remove.contains(id));
        catalog.items.retain(|id, _| !remove.contains(id));
        let live = export::referenced(
            &next,
            &catalog,
            &next
                .docs
                .iter()
                .filter(|d| !d.trashed)
                .map(|d| d.id)
                .collect(),
        );
        for (path, digest) in &self.assets {
            if !live.contains(path) && catalog.assets.get(path) == Some(digest) {
                catalog.assets.remove(path);
            }
        }
        catalog
            .blobs
            .retain(|digest, _| catalog.assets.values().any(|v| v == digest));
        catalog.latest = None;
        catalog.write(&mut next)?;
        *s = next;
        Ok(self.created.len() - remove.len())
    }
}
