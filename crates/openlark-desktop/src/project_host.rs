//! Non-blocking native I/O. Match both the view and request so responses
//! from an account that signed out cannot reach its replacement.
use crate::{cloud::Cloud, project_vault::Port};
use jian_ui::{Entity, Modifiers, WgpuWindowHost};
use openlark_ui::OpenLarkAppView;
use serde_json::Value;
use std::sync::{
    mpsc::{self, Receiver, TryRecvError},
    Arc, Mutex,
};

type View = Entity<OpenLarkAppView>;
type Answer = Result<Value, String>;
#[derive(Default)]
pub struct Bridge {
    owner: Option<u64>,
    vault: Arc<Mutex<Port>>,
    pending: Option<(u64, Receiver<Answer>)>,
}
impl Bridge {
    pub fn poll(
        &mut self,
        host: &mut WgpuWindowHost,
        view: Option<&View>,
        cloud: Option<&Cloud>,
        embedded: Option<(&str,&std::path::Path)>,
    ) -> bool {
        let owner = view.map(|v| v.entity_id().raw());
        if self.owner != owner {
            *self = Self {
                owner,
                ..Default::default()
            }
        }
        let Some(view) = view else { return false };
        if let Some((id, rx)) = &self.pending {
            let answer = match rx.try_recv() {
                Ok(out) => out,
                Err(TryRecvError::Disconnected) => Err("操作中断 · Task interrupted".into()),
                Err(TryRecvError::Empty) => return false,
            };
            host.update_entity(view, |v, c| v.finish_project(*id, answer, c));
            self.pending = None;
            return true;
        }
        if !host.read_entity(view, |v| v.workbench.busy) {
            return false;
        }
        let Some(job) = host.update_entity(view, |v, _| v.workbench.take()) else {
            return false;
        };
        let (session, revision) = cloud.map(Cloud::project_session).unwrap_or_default();
        let port = self.vault.clone();
        let continuity=(job.area=="continuity").then(||host.read_entity(view,|v|{
            use crate::project_continuity::Scope;
            let scope=if let Some(hosted)=cloud{
                hosted.backup_scope()
            }else if v.web_storage||!v.server_connected{
                Scope::Denied
            }else if let Some((_,path))=embedded.filter(|(url,_)|*url==v.server_url){
                Scope::Embedded(path.to_owned())
            }else{
                Scope::SelfHosted(v.server_url.clone())
            };
            (v.snapshot.clone(),scope)
        }));
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending = Some((job.id, rx));
        std::thread::spawn(move || {
            let result = match job.area.as_str() {
                "notebooks" => crate::project_notebooks::handle(&job.op, job.data),
                "codegraph" => crate::project_codegraph::handle(&job.op, job.data),
                "agents" => crate::project_agents::handle(&job.op, job.data, session.as_deref()),
                "teams" => crate::project_teams::handle(&job.op, job.data, session.as_deref()),
                "studio" => crate::project_studio::handle(&job.op, job.data),
                "media" => crate::project_media::handle(&job.op, job.data),
                "experiment" => crate::project_experiment::handle(&job.op, job.data),
                "vault" => {
                    port.lock()
                        .map_err(|_| "笔记库不可用".to_owned())
                        .and_then(|mut vault| {
                            vault.handle(if job.op == "watch" { "scan" } else { &job.op }, job.data)
                        })
                }
                "formats" => crate::project_formats::handle(&job.op, job.data, session.as_deref()),
                "delivery" => {
                    crate::project_delivery::handle(&job.op, job.data, session.as_deref())
                }
                "continuity" => {
                    let (snapshot,scope)=continuity.expect("captured continuity request");
                    crate::project_continuity::handle(&job.op,job.data,session,&snapshot,revision,scope)
                },
                _ => Err("Unsupported operation".into()),
            };
            let _ = tx.send(result);
        });
        true
    }
}
pub fn shortcut(
    host: &mut WgpuWindowHost,
    view: Option<&View>,
    key: &str,
    mods: Modifiers,
    repeat: bool,
) -> bool {
    let Some(view) = view else { return false };
    if repeat {
        return false;
    }
    if key == "escape" && host.read_entity(view, |v| v.workbench.open) {
        host.update_entity(view, |v, c| v.close_project(c));
        return true;
    }
    if !mods.intersects(Modifiers::META | Modifiers::CONTROL) {
        return false;
    }
    if mods.contains(Modifiers::SHIFT) {
        if key.eq_ignore_ascii_case("p") {
            host.update_entity(view, |v, c| v.go_project("palette", c));
            return true;
        }
        if key.eq_ignore_ascii_case("j") {
            host.update_entity(view, openlark_ui::workbench::vault::capture);
            return true;
        }
    }
    if key.eq_ignore_ascii_case("v")
        && host.read_entity(view, |v| v.workbench.is_focused(host.window()))
    {
        if let Ok(value) = arboard::Clipboard::new().and_then(|mut clip| clip.get_text()) {
            let win = host.window().focused();
            host.update_entity(view, |v, c| {
                v.workbench.paste(win, &value);
                c.notify()
            });
        }
        return true;
    }
    false
}
