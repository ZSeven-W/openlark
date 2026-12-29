//! Local LCOV projection. Never open an SF path. Match exact visible relative
//! names and declaration lines. A replacement is applied only after validation.
use super::{Graph, Kind, Snapshot};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Coverage {
    sources: BTreeMap<String, (String, usize)>,
    commit: Option<String>,
    hits: BTreeMap<usize, u64>,
    verified: Option<bool>,
}
impl Coverage {
    pub(super) fn bind<'a>(&mut self, s: &Snapshot, paths: impl Iterator<Item = &'a str>) {
        self.commit = (!s.revision.working).then(|| s.revision.commit.clone());
        for p in paths {
            let unit = &s.files[p];
            self.sources
                .insert(p.into(), (unit.hash.clone(), unit.lines.len()));
        }
    }
}

const BAD: &str = "LCOV does not match the current source scope or revision";
type Result<T> = std::result::Result<T, &'static str>;
fn number(s: &str) -> Result<u64> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    s.parse().map_err(|_| BAD)
}
fn line(s: &str, max: usize) -> Result<usize> {
    let n = usize::try_from(number(s)?).map_err(|_| BAD)?;
    if n == 0 || n > max {
        return Err(BAD);
    }
    Ok(n)
}
#[derive(Default)]
struct Record<'a> {
    path: &'a str,
    max: usize,
    version: bool,
    names: BTreeMap<&'a str, usize>,
    functions: BTreeMap<&'a str, u64>,
    lines: BTreeMap<usize, u64>,
}
impl Graph {
    /// Some(0) means an explicit zero. None means the report supplied no
    /// usable count for this declaration, regardless of static test links.
    pub fn coverage_hits(&self, id: usize) -> Option<u64> {
        self.coverage.hits.get(&id).copied()
    }
    pub fn coverage_verified(&self) -> Option<bool> {
        self.coverage.verified
    }
    pub fn clear_coverage(&mut self) {
        self.coverage.hits.clear();
        self.coverage.verified = None
    }
    pub fn import_lcov(&mut self, input: &str, bind_current: bool) -> Result<usize> {
        if input.len() > 512 * 1024 || input.contains('\0') {
            return Err(BAD);
        }
        let mut declarations = BTreeMap::<(&str, usize), Vec<usize>>::new();
        for n in self.nodes.iter().filter(|n| n.kind == Kind::Function) {
            declarations
                .entry((&n.path, n.line))
                .or_default()
                .push(n.id);
        }
        let mut report = BTreeMap::<usize, u64>::new();
        let mut verified = true;
        let mut r = Record::default();
        for raw in input.trim_start_matches('\u{feff}').lines() {
            if raw.is_empty() || raw.starts_with("TN:") {
                continue;
            }
            if let Some(path) = raw.strip_prefix("SF:") {
                if !r.path.is_empty() {
                    return Err(BAD);
                }
                r.path = path.strip_prefix("./").unwrap_or(path);
                r.max = self.coverage.sources.get(r.path).ok_or(BAD)?.1;
                continue;
            }
            if r.path.is_empty() {
                return Err(BAD);
            }
            if raw == "end_of_record" {
                if !r.version && !bind_current {
                    return Err(BAD);
                }
                verified &= r.version;
                let mut selected = BTreeMap::new();
                for (at, hits) in r.lines {
                    if let Some([id]) = declarations.get(&(r.path, at)).map(Vec::as_slice) {
                        selected.insert(*id, hits);
                    }
                }
                for (name, hits) in r.functions {
                    let Some(at) = r.names.get(name) else {
                        return Err(BAD);
                    };
                    if let Some(ids) = declarations.get(&(r.path, *at)) {
                        let mut exact = ids.iter().filter(|&&i| {
                            let label = self.nodes[i].label.as_str();
                            label == name
                                || name.strip_suffix(label).is_some_and(|s| s.ends_with("::"))
                        });
                        let id = exact.next().ok_or(BAD)?;
                        if exact.next().is_some() {
                            return Err(BAD);
                        }
                        selected.insert(*id, hits);
                    }
                }
                for (id, hits) in selected {
                    let value = report.entry(id).or_default();
                    *value = value.checked_add(hits).ok_or(BAD)?;
                }
                r = Record::default();
                continue;
            }
            let (kind, value) = raw.split_once(':').ok_or(BAD)?;
            match kind {
                "VER" => {
                    let hash = &self.coverage.sources[r.path].0;
                    if r.version
                        || (value.strip_prefix("sha256:").unwrap_or(value) != hash
                            && self.coverage.commit.as_deref() != Some(value))
                    {
                        return Err(BAD);
                    }
                    r.version = true;
                }
                "DA" => {
                    let mut args = value.split(',');
                    let at = line(args.next().ok_or(BAD)?, r.max)?;
                    let hits = number(args.next().ok_or(BAD)?)?;
                    if r.lines.insert(at, hits).is_some() {
                        return Err(BAD);
                    }
                }
                "FN" => {
                    let (n, name) = value.split_once(',').ok_or(BAD)?;
                    let at = line(n, r.max)?;
                    let name = if let Some((end, tail)) = name
                        .split_once(',')
                        .filter(|(end, _)| end.bytes().all(|b| b.is_ascii_digit()))
                    {
                        if line(end, r.max)? < at {
                            return Err(BAD);
                        }
                        tail
                    } else {
                        name
                    };
                    if name.is_empty() || r.names.insert(name, at).is_some() {
                        return Err(BAD);
                    }
                }
                "FNDA" => {
                    let (count, name) = value.split_once(',').ok_or(BAD)?;
                    if r.functions.insert(name, number(count)?).is_some() {
                        return Err(BAD);
                    }
                }
                "FNF" | "FNH" | "LF" | "LH" | "BRDA" | "BRF" | "BRH" => {}
                _ => return Err(BAD),
            }
        }
        if !r.path.is_empty() || report.is_empty() {
            return Err(BAD);
        }
        self.coverage.hits = report;
        self.coverage.verified = Some(verified);
        Ok(self.coverage.hits.len())
    }
}
