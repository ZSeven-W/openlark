//! A single in-flight operation keeps revisions ordered. Neither login nor cloud
//! I/O runs on the UI thread. No session ever falls back to the sample workspace.
mod pinned;
use crate::{
    cloud_api::{browser, Error, File, Loaded, Region, Result, Saved, Session, Usage},
    login::{Action, Login},
};
use jian_kit::prelude::ToastKind;
use jian_ui::{Entity, WgpuWindowHost};
use openlark_core::{hosted::workspace, model::WorkspaceSnapshot};
use openlark_ui::{views::settings::SettingsPage, OpenLarkAppView};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

type Photo = (u64, Arc<[u8]>);
type View = Entity<OpenLarkAppView>;
pub fn paste_field(host: &mut WgpuWindowHost, view: Option<&View>) -> bool {
    let Some(view) = view else { return false };
    let (model, feedback) = host.read_entity(view, |editor| {
        (
            editor.model_field_focused(host.window(), host.app()),
            editor.feedback_focused(host.window(), host.app()),
        )
    });
    if !model && !feedback {
        return false;
    }
    if let Ok(value) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
        let value = value.trim();
        if value.len() <= 8192 && (feedback || !value.chars().any(char::is_control)) {
            host.text_input(value);
        }
    }
    true
}

enum Outcome {
    Login(Option<(Arc<Session>, Box<Loaded>)>),
    Saved(Saved, Box<WorkspaceSnapshot>),
    Quota(Usage),
    Files(Vec<File>, Usage),
    Reload(Box<Loaded>),
    Rebase(Box<Loaded>),
    Link(u64, String),
    Offline(bool),
    Pin(pinned::Step),
    Discard(Box<Loaded>, Box<WorkspaceSnapshot>),
    Logout,
    Feedback(u16),
    Transfer(String),
    Reviewed(
        std::path::PathBuf,
        openlark_server::migration::Summary,
        String,
        String,
    ),
    Done,
}
type Task = Result<Outcome>;

pub struct Cloud {
    region: Region,
    login: Entity<Login>,
    session: Option<Arc<Session>>,
    work: Option<mpsc::Receiver<Task>>,
    cancel: Arc<AtomicBool>,
    base: Option<Arc<WorkspaceSnapshot>>,
    revision: u64,
    pending_since: Option<Instant>,
    next_check: Instant,
    next_quota: Instant,
    backups: crate::project_continuity::Scheduler,
    pinned:Option<pinned::Active>,
    pin_to_clear:Option<String>,
    files: Vec<File>,
    conflict: bool,
    sign_out: bool,
    closing: bool,
    locked: Option<(String, View)>,
    photo: Option<mpsc::Receiver<Option<Photo>>>,
}
impl Drop for Cloud {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
fn confirm(message: &str) -> bool {
    MessageDialog::new()
        .set_title("OpenLark")
        .set_description(message)
        .set_buttons(MessageButtons::OkCancel)
        .show()
        == MessageDialogResult::Ok
}
fn status(host: &mut WgpuWindowHost, view: &View, text: &str) {
    host.update_entity(view, |v, cx| {
        v.live_sync_status = text.to_string();
        cx.notify()
    });
}
fn error(host: &mut WgpuWindowHost, view: &View, err: Error) {
    host.update_entity(view, |v, cx| {
        v.live_sync_status = match err {
            Error::Conflict => "版本冲突",
            Error::Full => "空间已满",
            _ => "请重试",
        }
        .into();
        v.push_toast(err.message(), ToastKind::Error, cx);
        cx.notify();
    })
}
fn usage(host: &mut WgpuWindowHost, view: &View, usage: Usage) {
    host.update_entity(view, |v, cx| {
        v.hosted.used = usage.used;
        v.hosted.limit = usage.limit;
        cx.notify()
    })
}
impl Cloud {
    pub fn project_session(&self)->(Option<Arc<Session>>,u64){
        (if self.sign_out||self.locked.is_some(){None}else{self.session.clone()},self.revision)
    }

    pub fn start(host: &mut WgpuWindowHost, region: Region) -> Self {
        let login = host.app_mut().new_entity(|_| Login::new(region));
        host.mount_root_view(&login);
        let mut cloud = Self {
            region,
            login,
            session: None,
            work: None,
            cancel: Arc::default(),
            base: None,
            revision: 0,
            pending_since: None,
            next_check: Instant::now(),
            next_quota: Instant::now() + Duration::from_secs(60),
            backups: Default::default(),
            pinned:None,
            pin_to_clear:None,
            files: Vec::new(),
            conflict: false,
            sign_out: false,
            closing: false,
            locked: None,
            photo: None,
        };
        cloud.authenticate(host, false);
        cloud
    }
    fn run(&mut self, f: impl FnOnce() -> Task + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.work = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    fn authenticate(&mut self, host: &mut WgpuWindowHost, interactive: bool) {
        let region = self.region;
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        host.update_entity(&self.login, |v, cx| {
            v.region = region;
            v.busy = true;
            v.retry = false;
            v.pin_allowed=false;
            v.message = if interactive {
                "请在浏览器中确认登录，完成后自动返回"
            } else {
                "正在检查登录状态…"
            };
            cx.notify()
        });
        self.run(move || {
            let result = Session::connect(region, interactive, &cancel);
            if pinned::can_offer(interactive,result.as_ref().err(),||region.pinned_account().is_ok_and(|account|crate::project_continuity::has_pin(&account))) {
                return Ok(Outcome::Pin(pinned::Step::Offer));
            }
            if matches!(result, Err(Error::Auth)) {
                let _ = region.forget();
            }
            Ok(Outcome::Login(
                result?.map(|(s, l)| (Arc::new(s), Box::new(l))),
            ))
        })
    }
    fn gate(
        &mut self,
        host: &mut WgpuWindowHost,
        view: &mut Option<View>,
        message: &'static str,
        retry: bool,
    ) {
        crate::project_continuity::release_review();
        self.session = None;
        self.photo = None;
        self.files.clear();
        self.sign_out = false;
        self.closing = false;
        *view = None;
        host.update_entity(&self.login, |v, cx| {
            v.busy = false;
            v.message = message;
            v.retry = retry;
            v.pin_allowed=false;
            cx.notify()
        });
        host.mount_root_view(&self.login);
    }
    fn mount(&mut self, host: &mut WgpuWindowHost, view: &mut Option<View>, loaded: Loaded) {
        let session = self.session.as_ref().unwrap();
        let snapshot = workspace(
            loaded.snapshot,
            session.name.clone(),
            chrono::Utc::now().to_rfc3339(),
        );
        let editor = OpenLarkAppView::spawn_initial(
            host.app_mut(),
            Some(self.region.origin().into()),
            Some(snapshot),
        );
        host.update_entity(&editor, |v, cx| {
            if cfg!(target_os = "macos") {
                v.titlebar_inset = 34.
            }
            v.hosted.email = session.email.clone();
            v.live_sync_status = "已同步".into();
            cx.notify();
        });
        usage(host, &editor, loaded.saved.usage);
        let (tx, rx) = mpsc::channel();
        let source = session.clone();
        std::thread::spawn(move || {
            let _ = tx.send(source.photo());
        });
        self.photo = Some(rx);
        self.revision = loaded.saved.revision;
        self.base = Some(host.read_entity(&editor, |v| Arc::new(v.snapshot.clone())));
        if let Some((old, local)) = crate::draft::load(&session.account) {
            if self.base.as_deref() == Some(&local) {
                crate::draft::clear(&session.account)
            } else if confirm("此账号有未同步的加密草稿。现在恢复并与云端合并？")
            {
                host.update_entity(&editor, |v, cx| {
                    let remote = std::mem::replace(&mut v.snapshot, local);
                    if v.integrate_cloud(&old, &remote, cx).is_none() {
                        v.snapshot = remote;
                        v.push_toast("自动恢复失败，已保留加密草稿", ToastKind::Warning, cx);
                    }
                });
            }
        }
        self.recover_pin(host,&editor);
        self.pending_since = None;
        self.conflict = false;
        self.next_quota = Instant::now() + Duration::from_secs(60);
        host.mount_root_view(&editor);
        *view = Some(editor);
    }

    fn dirty(&self, host: &WgpuWindowHost, view: &View) -> bool {
        host.read_entity(view, |v| self.base.as_deref() != Some(&v.snapshot))
    }
    pub fn safe_to_restart(&self, host: &WgpuWindowHost, view: Option<&View>) -> bool {
        self.locked.is_none()
            && !self.sign_out
            && !self.closing
            && self.work.is_none()
            && view.is_none_or(|v| !self.dirty(host, v))
    }

    pub fn can_close(&mut self, host: &mut WgpuWindowHost, view: Option<&View>) -> bool {
        let Some(view) = view else {
            return self.locked.is_none() || confirm("仍有未同步的修改。确认放弃并退出？");
        };
        if self.work.is_some() || self.dirty(host, view) {
            if self.conflict || self.closing {
                return confirm("仍有未同步的修改。确认放弃并退出？");
            }
            self.closing = true;
            self.next_check = Instant::now();
            status(host, view, "同步后退出");
            return false;
        }
        true
    }

    fn finish(&mut self, host: &mut WgpuWindowHost, view: &mut Option<View>, result: Task) {
        match result {
            Ok(Outcome::Pin(step))=>self.pin_step(host,view,step),
            Ok(Outcome::Login(Some((session, loaded)))) => {
                if let Some((account, editor)) = self.locked.take() {
                    if account != session.account {
                        self.locked = Some((account, editor));
                        self.gate(host, view, "请用原账号登录以恢复未同步的修改", false);
                        return;
                    }
                    self.session = Some(session);
                    self.conflict = loaded.saved.revision != self.revision;
                    if self.conflict && self.merge(host, &editor, *loaded) {
                        self.conflict = false;
                    }
                    host.mount_root_view(&editor);
                    if self.conflict {
                        error(host, &editor, Error::Conflict)
                    }
                    *view = Some(editor);
                } else {
                    self.session = Some(session);
                    self.mount(host, view, *loaded)
                }
            }
            Ok(Outcome::Login(None)) => {
                self.gate(host, view, "使用 ZSeven 账号访问你的云文档和附件", false)
            }
            Ok(Outcome::Logout) => {
                self.pin_to_clear=None;
                self.base = None;
                self.pending_since = None;
                self.conflict = false;
                self.gate(host, view, "已退出此设备", false)
            }
            Err(Error::Auth) => {
                let _ = self.region.forget();
                if let (Some(s), Some(v)) = (&self.session, &*view) {
                    if self.dirty(host, v) {
                        self.locked = Some((s.account.clone(), v.clone()))
                    } else {
                        self.base = None
                    }
                }
                self.gate(host, view, Error::Auth.message(), false)
            }
            Err(e) if view.is_none() => self.gate(
                host,
                view,
                e.message(),
                matches!(e, Error::Network | Error::Keychain | Error::Unavailable),
            ),
            result => {
                let Some(v) = view.as_ref() else { return };
                match result {
                    Ok(Outcome::Saved(saved, snapshot)) => {
                        if let Some(key)=self.pin_to_clear.take(){crate::draft::clear(&key)}
                        self.base = Some(Arc::from(snapshot));
                        self.revision = saved.revision;
                        self.pending_since = None;
                        usage(host, v, saved.usage);
                        status(
                            host,
                            v,
                            &format!("已同步 {}", chrono::Local::now().format("%H:%M")),
                        );
                    }
                    Ok(Outcome::Link(id, reply)) => {
                        host.update_entity(v, |v, cx| v.finish_link(id, &reply, cx))
                    }
                    Ok(Outcome::Offline(backed)) => {
                        self.next_check = Instant::now() + Duration::from_secs(6);
                        self.closing = false;
                        self.sign_out = false;
                        status(
                            host,
                            v,
                            if backed {
                                "待同步 · 草稿已保护"
                            } else {
                                "待同步 · 请勿退出"
                            },
                        );
                    }
                    Ok(Outcome::Rebase(loaded)) => {
                        self.conflict = !self.merge(host, v, *loaded);
                        if self.conflict {
                            error(host, v, Error::Conflict)
                        }
                    }
                    Ok(Outcome::Discard(loaded, before)) => {
                        if host.read_entity(v, |v| v.snapshot == *before) {
                            self.mount(host, view, *loaded)
                        } else {
                            error(host, v, Error::Conflict)
                        }
                    }
                    Ok(Outcome::Reload(loaded)) => {
                        if self.dirty(host, v) {
                            error(host, v, Error::Conflict)
                        } else if loaded.saved.revision != self.revision || self.conflict {
                            self.mount(host, view, *loaded)
                        } else {
                            usage(host, v, loaded.saved.usage);
                            status(host, v, "已同步")
                        }
                    }
                    Ok(Outcome::Feedback(status)) => {
                        host.update_entity(v, |v, cx| v.finish_feedback(status, cx));
                    }
                    Ok(Outcome::Quota(q)) => usage(host, v, q),
                    Ok(Outcome::Files(files, q)) => {
                        self.files = files;
                        usage(host, v, q);
                        host.update_entity(v, |v, cx| {
                            v.hosted.files = Some(
                                self.files
                                    .iter()
                                    .map(|f| (f.name.clone(), f.size))
                                    .collect(),
                            );
                            cx.notify()
                        })
                    }
                    Ok(Outcome::Transfer(message)) => {
                        status(host, v, "已同步");
                        MessageDialog::new()
                            .set_title("OpenLark")
                            .set_description(message)
                            .show();
                    }
                    Ok(Outcome::Reviewed(path, summary, email, password)) => {
                        status(host, v, "已同步");
                        let prompt=format!("已校验 {} 个工作区、{} 篇文档和 {} 个附件。\n为 {} 在所选目录下新建独立的自建服务数据目录？不会修改云端数据。",summary.spaces,summary.docs,summary.files,email);
                        if confirm(&prompt) {
                            if let Some(parent) = FileDialog::new()
                                .set_title("选择存放自建数据的父目录")
                                .pick_folder()
                            {
                                let dir = parent
                                    .join(format!("OpenLark-{}", uuid::Uuid::new_v4().simple()));
                                status(host, v, "导入中");
                                self.run(move||{
                                    let result=openlark_server::migration::import(&path,&dir,&email,&password,&summary);
                                    Ok(Outcome::Transfer(match result{
                                       Ok(())=>format!("导入完成。将整个目录复制到自建服务器，然后使用 openlark-server --data-dir 指向此目录。\n{}",dir.display()),
                                       Err(_)=>"未能导入。请检查迁移包、可用空间和目标目录权限。".into(),
                                    }))
                                });
                            }
                        }
                    }
                    Ok(Outcome::Done) => (),
                    Err(e) => {
                        self.closing = false;
                        self.sign_out = false;
                        self.conflict |= e == Error::Conflict;
                        self.next_check = Instant::now() + Duration::from_secs(12);
                        error(host, v, e)
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    fn merge(&mut self, host: &mut WgpuWindowHost, v: &View, loaded: Loaded) -> bool {
        let Some(base) = self.base.as_deref() else {
            return false;
        };
        let Some(server) = loaded.snapshot else {
            return false;
        };
        let Some(n) = host.update_entity(v, |v, cx| v.integrate_cloud(base, &server, cx)) else {
            return false;
        };
        self.base = Some(Arc::new(server));
        self.revision = loaded.saved.revision;
        usage(host, v, loaded.saved.usage);
        status(
            host,
            v,
            if n > 0 {
                "已留冲突副本"
            } else if self.dirty(host, v) {
                "已合并 · 待同步"
            } else {
                "已同步"
            },
        );
        self.next_check = Instant::now() + Duration::from_millis(400);
        true
    }
    fn save(&mut self, host: &mut WgpuWindowHost, view: &View, session: Arc<Session>) {
        let revision = self.revision;
        let snapshot = host.read_entity(view, |v| Box::new(v.snapshot.clone()));
        status(host, view, "同步中");
        let Some(base) = self.base.clone() else {
            return;
        };
        self.run(move || match session.save(revision, &snapshot, &base) {
            Ok(saved) => {
                crate::draft::clear(&session.account);
                Ok(Outcome::Saved(saved, snapshot))
            }
            Err(e) => {
                let backed = crate::draft::save(&session.account, &base, &snapshot).is_some();
                match e {
                    Error::Conflict => session.load().map(|s| Outcome::Rebase(Box::new(s))),
                    Error::Network | Error::Timeout | Error::Unavailable => Ok(Outcome::Offline(backed)),
                    _ => Err(e),
                }
            }
        });
    }

    fn file_action(&mut self, session: Arc<Session>, i: usize, delete: bool) {
        let Some(f) = self.files.get(i).cloned() else {
            return;
        };
        if delete {
            if confirm(&format!("从云空间永久删除「{}」？", f.name)) {
                self.run(move || {
                    session.remove(f.id)?;
                    Ok(Outcome::Files(session.files()?, session.quota()?))
                })
            }
        } else if let Some(path) = FileDialog::new().set_file_name(&f.name).save_file() {
            self.run(move || {
                session.download(f.id, &path)?;
                Ok(Outcome::Done)
            })
        }
    }
    fn command(
        &mut self,
        host: &mut WgpuWindowHost,
        view: &View,
        session: Arc<Session>,
        name: &str,
    ) {
        match name {
            "backup" => {
                if self.conflict || self.dirty(host, view) {
                    host.update_entity(view, |v, cx| {
                        v.push_toast("请先完成同步，再导出迁移包", ToastKind::Info, cx)
                    });
                    return;
                }
                let name = format!(
                    "OpenLark-{}.tar",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                );
                if let Some(path) = FileDialog::new().set_file_name(name).save_file() {
                    let snapshot = host.read_entity(view, |v| v.snapshot.clone());
                    let rev = self.revision;
                    status(host, view, "导出中");
                    self.run(move || {
                        session.backup(&path, &snapshot, rev)?;
                        Ok(Outcome::Transfer(format!(
                            "已导出工作区和云附件。迁移包未加密，请妥善保管。\n{}",
                            path.display()
                        )))
                    })
                }
            }
            "restore" => {
                let Some((email, password)) =
                    host.update_entity(view, |v, cx| v.take_import_credentials(cx))
                else {
                    return;
                };
                if !email.contains('@') || password.chars().count() < 12 {
                    host.update_entity(view, |v, cx| {
                        v.push_toast(
                            "请填写管理员邮箱及至少 12 个字符的新密码",
                            ToastKind::Error,
                            cx,
                        )
                    });
                    return;
                }
                if let Some(path) = FileDialog::new()
                    .add_filter("OpenLark", &["tar"])
                    .pick_file()
                {
                    status(host, view, "校验中");
                    self.run(move || {
                        Ok(match openlark_server::migration::inspect(&path) {
                            Ok(report) => Outcome::Reviewed(path, report, email, password),
                            Err(_) => {
                                Outcome::Transfer("迁移包无效或校验失败，未导入任何内容。".into())
                            }
                        })
                    })
                }
            }
            "account" => {
                if let Err(e) = browser(&format!("{}/account", self.region.issuer())) {
                    error(host, view, e)
                }
            }
            "logout" => {
                self.sign_out = true;
                self.next_check = Instant::now()
            }
            "sync" => {
                if self.conflict {
                    if !confirm(
                        "云端有新版本。重新加载将放弃本次未同步的修改，请先导出副本。仍要继续？",
                    ) {
                        return;
                    }
                    // Only replace the snapshot if it has not changed during the request.
                    let before = host.read_entity(view, |v| Box::new(v.snapshot.clone()));
                    self.run(move || Ok(Outcome::Discard(Box::new(session.load()?), before)));
                } else if self.dirty(host, view) {
                    self.save(host, view, session)
                } else {
                    self.run(move || Ok(Outcome::Reload(Box::new(session.load()?))))
                }
            }
            "files" => {
                host.update_entity(view, |v, cx| v.open_settings(SettingsPage::Account, cx));
                self.run(move || Ok(Outcome::Files(session.files()?, session.quota()?)))
            }
            "hide-files" => host.update_entity(view, |v, cx| {
                v.hosted.files = None;
                cx.notify()
            }),
            "upload" => {
                if let Some(path) = FileDialog::new().pick_file() {
                    self.run(move || {
                        session.upload(&path)?;
                        Ok(Outcome::Files(session.files()?, session.quota()?))
                    })
                }
            }
            "export" => {
                if let Some(path) = FileDialog::new().set_file_name("OpenLark.json").save_file() {
                    let copy = host.read_entity(view, |v| v.snapshot.clone());
                    self.run(move || {
                        let data = serde_json::to_vec(&copy).map_err(|_| Error::File)?;
                        std::fs::write(path, data).map_err(|_| Error::File)?;
                        Ok(Outcome::Done)
                    })
                }
            }
            _ => (),
        }
    }

    pub fn poll(&mut self, host: &mut WgpuWindowHost, view: &mut Option<View>) -> (bool, bool) {
        if let (Some(rx), Some(editor)) = (&self.photo, view.as_ref()) {
            match rx.try_recv() {
                Ok(photo) => {
                    self.photo = None;
                    host.update_entity(editor, |v, cx| {
                        v.hosted.photo = photo;
                        cx.notify()
                    });
                    return (true, false);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.photo = None,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if let Some(rx) = &self.work {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => Err(Error::Network),
                Err(mpsc::TryRecvError::Empty) => {
                    if view.is_none()
                        && host.update_entity(&self.login, |v, _| {
                            matches!(v.action.take(), Some(Action::Cancel))
                        })
                    {
                        self.cancel.store(true, Ordering::Release);
                        host.update_entity(&self.login, |v, cx| {
                            v.message = "正在取消…";
                            cx.notify()
                        });
                        return (true, false);
                    }
                    return (false, false);
                }
            };
            self.work = None;
            self.finish(host, view, result);
            return (true, false);
        }
        if let Some(editor)=view.as_ref().filter(|_|self.pinned.is_some()){return self.poll_pin(host,editor)}
        let (Some(v), Some(session)) = (view.as_ref(), self.session.clone()) else {
            let action = host.update_entity(&self.login, |v, _| v.action.take());
            match action {
                Some(Action::SignIn) => self.authenticate(host, true),
                Some(Action::Retry) => self.authenticate(host, false),
                Some(Action::Pin)=>self.open_pin(host),
                Some(Action::Switch) => {
                    self.region = if self.region == Region::Cn {
                        Region::Global
                    } else {
                        Region::Cn
                    };
                    self.authenticate(host, false)
                }
                _ => return (false, false),
            }
            return (true, false);
        };
        self.backup_status(host,v,&session);
        if let Some(body) = host.update_entity(v, |v, _| v.take_link_action()) {
            let mut cmd = serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
            let id = cmd["id"].as_u64().unwrap_or_default();
            if cmd["action"] == "copy" {
                let ok = arboard::Clipboard::new()
                    .and_then(|mut c| c.set_text(cmd["value"].as_str().unwrap_or_default()))
                    .is_ok();
                host.update_entity(v, |v, cx| {
                    v.finish_link(id, if ok { r#"{"copied":true}"# } else { "{}" }, cx)
                });
            } else if cmd["action"] == "share" && (self.dirty(host, v) || self.conflict) {
                host.update_entity(v, |v, cx| v.finish_link(id, "{}", cx));
                if !self.conflict {
                    self.save(host, v, session);
                }
            } else {
                if cmd["action"] == "share" {
                    cmd["revision"] = self.revision.into();
                }
                self.run(move || Ok(Outcome::Link(id, session.links(cmd).unwrap_or_default())));
            }
            return (true, false);
        }
        if let Some(body) = host.update_entity(v, |v, _| v.take_feedback()) {
            self.run(move || Ok(Outcome::Feedback(session.feedback(body))));
            return (true, false);
        }
        let (action, file) = host.update_entity(v, |v, _| {
            if v.admin_extras.upload_drawer_open {
                v.admin_extras.upload_drawer_open = false;
                v.web_action = Some("files")
            }
            (v.web_action.take(), v.hosted.file_action.take())
        });
        if let Some((i, delete)) = file {
            self.file_action(session, i, delete);
            return (true, false);
        }
        if let Some(action) = action {
            self.command(host, v, session, action);
            return (true, false);
        }
        let now = Instant::now();
        if now < self.next_check {
            return (false, false);
        }
        self.next_check = now + Duration::from_millis(500);
        let dirty = self.dirty(host, v);
        if !dirty {
            self.pending_since = None;
            if self.closing {
                return (false, true);
            }
            if self.sign_out {
                self.run(move || {
                    session.logout()?;
                    Ok(Outcome::Logout)
                });
                return (true, false);
            }
        } else if self.conflict {
            if self.sign_out || self.closing {
                self.sign_out = false;
                self.closing = false;
                error(host, v, Error::Conflict);
                return (true, false);
            }
        } else if self.sign_out
            || self.closing
            || self.pending_since.get_or_insert(now).elapsed() >= Duration::from_millis(650)
        {
            self.save(host, v, session);
            return (true, false);
        }
        if now >= self.next_quota {
            self.next_quota = now + Duration::from_secs(60);
            self.run(move || Ok(Outcome::Quota(session.quota()?)))
        }
        (false, false)
    }
}
