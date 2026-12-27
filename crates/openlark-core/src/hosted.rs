//! A new hosted account starts without demo documents or collaborators.
use crate::model::{User, Workspace, WorkspaceSnapshot};

pub fn workspace(
    saved: Option<WorkspaceSnapshot>,
    account_name: String,
    created_at: String,
) -> WorkspaceSnapshot {
    let mut snapshot = saved.unwrap_or_else(|| WorkspaceSnapshot {
        projects: Default::default(),
        visits: Default::default(),
        user: User {
            id: 1,
            name: String::new(),
            initials: String::new(),
            email: String::new(),
            title: String::new(),
            department: String::new(),
            created_at,
        },
        workspaces: vec![Workspace {
            id: 1,
            name: format!("{account_name} 的空间"),
            owner_id: 1,
        }],
        collaborators: vec![],
        wiki_spaces: vec![],
        org_members: vec![],
        channels: vec![],
        messages: vec![],
        notifications: vec![],
        docs: vec![],
        doc_contents: vec![],
        sheets: vec![],
        bases: vec![],
        slides: vec![],
        boards: vec![],
        ai_turns: vec![],
        attachments: vec![],
        noema: Default::default(),
    });
    snapshot.user.initials = account_name.chars().take(1).collect();
    snapshot.user.name = account_name;
    snapshot
}
