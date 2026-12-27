//! A previously authorized, encrypted selection is available only after
//! transport failure. A revoked login must not silently enter this flow.
use super::*;
use crate::project_continuity as backup;
use sha2::{Digest, Sha256};

pub(super) fn can_offer(
    interactive: bool,
    failure: Option<&Error>,
    authorized: impl FnOnce() -> bool,
) -> bool {
    !interactive && failure == Some(&Error::Network) && authorized()
}

pub(super) struct Active {
    account: String,
    original: Arc<WorkspaceSnapshot>,
    files: Vec<File>,
    next_retry: Instant,
}
pub(super) enum Step {
    Offer,
    Open(String, Box<WorkspaceSnapshot>, serde_json::Value),
    Checkpoint(Option<Box<WorkspaceSnapshot>>),
    Retry(Option<Rejoin>),
    Lost,
    Unavailable,
}

pub(super) struct Rejoin {
    session: Arc<Session>,
    loaded: Box<Loaded>,
    files: Vec<File>,
}

fn file_changes(
    doc_id: u64,
    pinned: &[File],
    remote: &[File],
) -> Vec<openlark_core::continuity::Conflict> {
    // Cloud objects are immutable. A replacement always gets a fresh ID,
    // even if the name and byte count happen to stay the same.
    let ids = remote
        .iter()
        .map(|f| f.id)
        .collect::<std::collections::HashSet<_>>();
    let names = remote
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect::<std::collections::HashMap<_, _>>();
    pinned
        .iter()
        .filter(|f| !ids.contains(&f.id))
        .take(128)
        .map(|f| {
            let old = format!("{} · {} B", f.name, f.size);
            let new = names
                .get(f.name.as_str())
                .map(|n| format!("{} · {} B · 已替换", n.name, n.size))
                .unwrap_or_else(|| "已移除 · Removed".into());
            openlark_core::continuity::Conflict {
                doc_id,
                field: format!("📎 {}", f.name),
                before: old.clone(),
                local: old,
                remote: new,
            }
        })
        .collect()
}

fn draft_key(account: &str) -> String {
    hex::encode(Sha256::digest(format!(
        "openlark-offline-selection/v1/{account}"
    )))
}

impl Cloud {
    pub(crate) fn backup_scope(&self) -> backup::Scope {
        if self.sign_out || self.locked.is_some() {
            return backup::Scope::Denied;
        }
        match (&self.session, &self.pinned) {
            (Some(_), None) => backup::Scope::Hosted,
            (None, Some(pin)) => backup::Scope::Pinned(self.region, pin.account.clone()),
            _ => backup::Scope::Denied,
        }
    }

    pub(super) fn open_pin(&mut self, host: &mut WgpuWindowHost) {
        if self.locked.is_some()
            || self.session.is_some()
            || !host.read_entity(&self.login, |v| v.pin_allowed)
        {
            return;
        }
        let region = self.region;
        host.update_entity(&self.login, |v, c| {
            v.busy = true;
            v.message = "正在核对离线项目…";
            c.notify()
        });
        self.run(move || {
            let account = region.pinned_account()?;
            let (snapshot, inspection) = backup::choose_pin(&account).map_err(|_| Error::File)?;
            if region.pinned_account()? != account {
                return Err(Error::Auth);
            }
            Ok(Outcome::Pin(Step::Open(
                account,
                Box::new(snapshot),
                inspection,
            )))
        })
    }
    pub(super) fn pin_step(
        &mut self,
        host: &mut WgpuWindowHost,
        view: &mut Option<View>,
        step: Step,
    ) {
        match step {
            Step::Offer => {
                self.gate(host, view, "暂时无法联网，可选择已固定的加密项目", true);
                if self.locked.is_none() {
                    host.update_entity(&self.login, |v, c| {
                        v.pin_allowed = true;
                        c.notify()
                    })
                }
            }
            Step::Open(account, mut base, inspection) => {
                let mut local = base.as_ref().clone();
                let key = draft_key(&account);
                let cached = crate::draft::load(&key);
                if cached.is_none() && crate::draft::exists(&key) {
                    self.gate(
                        host,
                        view,
                        "离线草稿无法解密，已保留原件，请检查钥匙串",
                        true,
                    );
                    return;
                }
                if let Some((saved, edited)) = cached {
                    if saved != *base {
                        self.gate(host, view, "请先联网同步另一份离线草稿，再切换项目", true);
                        return;
                    }
                    *base = saved;
                    local = edited;
                }
                let files = openlark_core::continuity::sources(&base)
                    .iter()
                    .zip(inspection["files"].as_array().into_iter().flatten())
                    .filter_map(|(url, item)| {
                        Some(File {
                            id: url.strip_prefix("/api/cloud/files/")?.parse().ok()?,
                            name: item["name"].as_str()?.to_owned(),
                            size: item["size"].as_u64()?,
                        })
                    })
                    .collect();
                let editor = OpenLarkAppView::spawn_initial(
                    host.app_mut(),
                    Some(self.region.origin().into()),
                    Some(local.clone()),
                );
                host.update_entity(&editor, |v, c| {
                    if let Some(space) = v.snapshot.workspaces.first() {
                        v.active_workspace_id = space.id;
                    }
                    v.live_sync_status = "离线项目 · 等待重连".into();
                    openlark_ui::workbench::continuity::finish(v, "load", Ok(inspection), c);
                    v.workbench.status.clear();
                    v.push_toast(
                        "离线编辑已启用。附件可在「离线与备份」的恢复预览中查看。",
                        ToastKind::Info,
                        c,
                    );
                });
                self.pinned = Some(Active {
                    account,
                    original: Arc::from(base),
                    files,
                    next_retry: Instant::now() + Duration::from_secs(20),
                });
                self.session = None;
                self.revision = 0;
                self.base = Some(Arc::new(local));
                self.next_check = Instant::now();
                host.mount_root_view(&editor);
                *view = Some(editor);
            }
            Step::Checkpoint(snapshot) => {
                let Some(editor) = view else { return };
                if let Some(snapshot) = snapshot {
                    self.base = Some(Arc::from(snapshot));
                    status(host, editor, "离线 · 已加密保存在本机")
                } else {
                    self.closing = false;
                    error(host, editor, Error::File)
                }
            }
            Step::Retry(Some(Rejoin {
                session,
                loaded,
                files,
            })) => {
                let Some(editor) = view.as_ref() else { return };
                let Some(pin) = self.pinned.take() else {
                    return;
                };
                if session.account != pin.account {
                    self.locked = Some((pin.account, editor.clone()));
                    self.base = Some(pin.original);
                    self.revision = u64::MAX;
                    self.gate(host, view, "请使用原账号同步离线项目", false);
                    return;
                }
                let key = draft_key(&session.account);
                let file_diffs = file_changes(
                    pin.original.docs.first().map_or(0, |d| d.id),
                    &pin.files,
                    &files,
                );
                self.session = Some(session);
                self.base = Some(pin.original);
                self.revision = u64::MAX;
                let merged = self.merge(host, editor, *loaded);
                if !file_diffs.is_empty() {
                    host.update_entity(editor, |v, cx| {
                        v.workbench.continuity.conflicts.extend(file_diffs);
                        v.push_toast(
                            "部分云附件已变化，原件保留在加密离线副本中",
                            ToastKind::Warning,
                            cx,
                        );
                    });
                }
                if merged {
                    if self.dirty(host, editor) {
                        self.pin_to_clear = Some(key)
                    } else {
                        crate::draft::clear(&key)
                    }
                } else {
                    // Never save a partial offline selection over a full workspace.
                    self.conflict = true;
                    error(host, editor, Error::Conflict)
                }
            }
            Step::Retry(None) => {}
            Step::Lost => {
                let _ = self.region.forget();
                if let (Some(pin), Some(editor)) = (self.pinned.take(), view.as_ref()) {
                    self.base = Some(pin.original);
                    self.locked = Some((pin.account, editor.clone()));
                    self.revision = u64::MAX;
                }
                self.gate(host, view, "请用原账号重新登录以恢复离线项目", false)
            }
            Step::Unavailable => {
                if let Some(editor) = view.as_ref() {
                    status(host, editor, "离线项目 · 暂时无法连接")
                }
            }
        }
    }
    pub(super) fn poll_pin(&mut self, host: &mut WgpuWindowHost, view: &View) -> (bool, bool) {
        let now = Instant::now();
        if now < self.next_check && !self.closing {
            return (false, false);
        }
        self.next_check = now + Duration::from_millis(650);
        let dirty = self.dirty(host, view);
        let Some(pin) = &mut self.pinned else {
            return (false, false);
        };
        if dirty {
            let key = draft_key(&pin.account);
            let original = pin.original.clone();
            let local = host.read_entity(view, |v| Box::new(v.snapshot.clone()));
            self.run(move || {
                let saved = crate::draft::save(&key, &original, &local).map(|()| local);
                Ok(Outcome::Pin(Step::Checkpoint(saved)))
            });
            return (true, false);
        }
        if self.closing {
            return (false, true);
        }
        if pin.next_retry <= now {
            pin.next_retry = now + Duration::from_secs(45);
            let region = self.region;
            let check_files = !pin.files.is_empty();
            let owner = pin.account.clone();
            let cancel = self.cancel.clone();
            self.run(move || {
                Ok(Outcome::Pin(
                    match Session::connect(region, false, &cancel) {
                        Ok(Some((s, l))) => {
                            let files = if check_files && owner == s.account {
                                match s.files() {
                                    Ok(files) => files,
                                    Err(Error::Auth | Error::Denied) => {
                                        return Ok(Outcome::Pin(Step::Lost))
                                    }
                                    Err(_) => return Ok(Outcome::Pin(Step::Unavailable)),
                                }
                            } else {
                                Vec::new()
                            };
                            Step::Retry(Some(Rejoin {
                                session: Arc::new(s),
                                loaded: Box::new(l),
                                files,
                            }))
                        }
                        Ok(None) | Err(Error::Auth | Error::Denied) => Step::Lost,
                        Err(Error::Network) => Step::Retry(None),
                        Err(_) => Step::Unavailable,
                    },
                ))
            });
            return (true, false);
        }
        (false, false)
    }
    pub(super) fn recover_pin(&mut self, host: &mut WgpuWindowHost, editor: &View) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let key = draft_key(&session.account);
        let Some((original, edited)) = crate::draft::load(&key) else {
            return;
        };
        if !confirm("发现这个账号下的离线项目修改。核对并合并到当前工作区？")
        {
            return;
        }
        let ok = host.update_entity(editor, |v, c| {
            let current = std::mem::replace(&mut v.snapshot, edited);
            if v.integrate_cloud(&original, &current, c).is_some() {
                true
            } else {
                v.snapshot = current;
                v.push_toast("无法自动合并，离线草稿仍保留在本机", ToastKind::Warning, c);
                false
            }
        });
        if ok {
            if self.dirty(host, editor) {
                self.pin_to_clear = Some(key)
            } else {
                crate::draft::clear(&key)
            }
        }
    }
    pub(super) fn backup_status(
        &mut self,
        host: &mut WgpuWindowHost,
        v: &View,
        session: &Arc<Session>,
    ) {
        if self.closing || self.sign_out || self.conflict {
            return;
        }
        if let Some(outcome) = self
            .backups
            .poll(session, self.base.as_ref(), self.revision)
        {
            host.update_entity(v, |v, cx| {
                let locale = v.admin_extras.locale;
                match outcome {
                    Ok(_) => v.push_toast(
                        locale.text("自动备份已校验", "Auto backup verified"),
                        ToastKind::Success,
                        cx,
                    ),
                    Err(e) => {
                        v.workbench.status = e;
                        v.push_toast(
                            locale.text(
                                "自动备份失败，请查看备份计划",
                                "Backup failed. Check backup settings.",
                            ),
                            ToastKind::Warning,
                            cx,
                        )
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlark_core::{cloud_changes::reconcile, continuity::project, project::add_note};
    #[test]
    fn changed_and_removed_files_are_reported_without_overwriting_local_data() {
        let file = |id, name: &str| File {
            id: uuid::Uuid::from_u128(id),
            name: name.into(),
            size: 3,
        };
        let local = vec![
            file(1, "same.txt"),
            file(2, "removed"),
            file(3, "unchanged"),
        ];
        let remote = vec![file(4, "same.txt"), file(3, "unchanged")];
        let changes = file_changes(88, &local, &remote);
        assert_eq!(changes.len(), 2);
        assert!(changes[0].remote.contains("已替换"));
        assert!(changes[1].remote.contains("Removed"));
        assert_eq!(local.len(), 3);
    }
    #[test]
    fn only_transport_failure_with_a_verified_binding_can_offer_a_pin() {
        let unexpected = || panic!("should not read keychain here");
        for failure in [
            None,
            Some(&Error::Auth),
            Some(&Error::Denied),
            Some(&Error::Invalid),
            Some(&Error::Unavailable),
            Some(&Error::Canceled),
            Some(&Error::Timeout),
            Some(&Error::Keychain),
        ] {
            assert!(!can_offer(false, failure, unexpected));
        }
        assert!(!can_offer(true, Some(&Error::Network), unexpected));
        assert!(!can_offer(false, Some(&Error::Network), || false));
        assert!(can_offer(false, Some(&Error::Network), || true));
    }
    #[test]
    fn reconnecting_one_project_preserves_other_documents_and_colliding_edits() {
        let mut server = workspace(None, "a".into(), "today".into());
        let id = add_note(&mut server, None, "review", "original");
        add_note(&mut server, None, "other", "private");
        let pinned = project(&server, id).unwrap();
        let mut local = pinned.clone();
        local.doc_contents[0].markdown = "from device".into();
        server.doc_contents[0].markdown = "from cloud".into();
        let out = reconcile(&pinned, &local, &server).unwrap();
        assert_eq!(out.copies.len(), 1);
        for s in ["from device", "private", "from cloud"] {
            assert!(out.snapshot.doc_contents.iter().any(|d| d.markdown == s))
        }
        assert_ne!(draft_key("a"), draft_key("b"));
    }
}
