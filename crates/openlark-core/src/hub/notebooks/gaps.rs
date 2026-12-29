//! A gap is an assigned project task with a bidirectional checkbox, not an
//! answer. Keep its draft and the dedicated task board out of default recall.
use super::*;
use crate::automation::{self as a, Anchor, Assignment, Location, Scope};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub notebook: String,
    pub doc: u64,
    pub task: String,
    pub question: String,
}

impl Gap {
    pub fn board(&self) -> Option<u64> {
        a::parse_task(&self.task).map(|v| v.0)
    }
    pub fn current(&self, s: &WorkspaceSnapshot, w: u64) -> Option<a::Task> {
        let scope = Scope::root(w);
        if !scope.contains(s, self.doc) {
            return None;
        }
        a::tasks(s, scope, &a::Ledger::read(s).ok()?)
            .into_iter()
            .find(|t| {
                t.key == self.task
                    && t.track
                        .origin
                        .as_ref()
                        .is_some_and(|src| src.doc == self.doc)
            })
    }
}

pub fn assign_gap(s: &mut WorkspaceSnapshot, w: u64, question: &str, owner: &str) -> Outcome<u64> {
    let answer = Answer {
        question: question.into(),
        ..Default::default()
    };
    assign(s, w, "", &answer, owner, "").map(|g| g.doc)
}

/// Create the note, linked task and notebook receipt together. Existing
/// pending assignments for this person and question are not duplicated.
pub fn assign(
    s: &mut WorkspaceSnapshot,
    w: u64,
    notebook: &str,
    answer: &Answer,
    owner: &str,
    due: &str,
) -> Outcome<Gap> {
    let name = owner.trim();
    let scope = Scope::root(w);
    let question = if answer.unknown.is_empty() {
        answer.question.trim().to_owned()
    } else {
        answer.unknown.join(" · ")
    };
    if name.is_empty()
        || name.chars().any(char::is_control)
        || name.chars().count() > 80
        || question.is_empty()
    {
        return Err("Enter a question and assignee".into());
    }
    let mut lib: Library = super::super::try_load(s, w, AREA)?;
    let name_of_book = if notebook.is_empty() {
        scope.label(s)
    } else {
        lib.get(notebook)?.name.clone()
    };
    if answer.hits.iter().any(|e| !verify(s, w, notebook, e)) {
        return Err("Refresh sources before assignment".into());
    }
    for gap in lib
        .gaps
        .iter()
        .filter(|g| g.notebook == notebook && g.question == question)
    {
        if gap
            .current(s, w)
            .is_some_and(|t| !t.row.done && t.row.owner == name)
        {
            return Ok(gap.clone());
        }
    }
    let title = format!(
        "补充依据 · {}",
        question
            .replace(['\r', '\n'], " ")
            .chars()
            .take(140)
            .collect::<String>()
    );
    let task_title = format!("@{name} {title}");
    let mut body = format!(
        "- [ ] {task_title}\n\n来源范围 · {name_of_book}\n\n原问题 · {}\n\n待补充 · {question}\n",
        answer.question
    );
    for h in &answer.hits {
        body.push_str(&format!(
            "\n- {} · {} · {} · {}\n",
            h.title, h.locator, h.revision, h.id
        ));
    }
    let mut trial = s.clone();
    let doc = create_doc(&mut trial, w, &title, &body)?;
    let anchor = Anchor {
        doc,
        location: Location::Line(0),
    };
    let source = a::source_at(&trial, scope, &anchor).ok_or("Cannot link assignment")?;
    let board = lib
        .gaps
        .iter()
        .filter_map(Gap::board)
        .find(|id| scope.contains(&trial, *id) && trial.bases.iter().any(|b| b.doc_id == *id));
    let input = Assignment {
        title: task_title,
        owner: name.into(),
        due: due.trim().to_string(),
        board,
    };
    let task = a::task_from_note(&mut trial, scope, &source, input)?;
    let gap = Gap {
        doc,
        task,
        notebook: notebook.into(),
        question,
    };
    lib.gaps.push(gap.clone());
    lib.write(&mut trial, w)?;
    *s = trial;
    Ok(gap)
}
