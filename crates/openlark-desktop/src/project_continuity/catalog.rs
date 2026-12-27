use super::*;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use store::Target;

#[derive(Debug, Serialize, Deserialize)]
struct Plan {
    target: Target,
    hours: u32,
    keep: usize,
    next: i64,
}

#[derive(Serialize, Deserialize, Debug)]
struct Record {
    id: Uuid,
    target: Target,
    date: i64,
    docs: usize,
    files: usize,
    bytes: u64,
    scheduled: bool,
    root: Option<u64>,
    digest: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Catalog {
    schedule: Option<Plan>,
    items: Vec<Record>,
    failure: Option<String>,
}
fn root_dir(account: &str) -> Result<PathBuf> {
    if account.len() != 64 || !account.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("No active account".into());
    }
    Ok(std::env::home_dir()
        .ok_or("Home directory not available")?
        .join(".openlark")
        .join("continuity")
        .join(account))
}
fn prepare_dir(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Err("Cannot use a symbolic link for backups".into());
    }
    let mut d = fs::DirBuilder::new();
    d.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        d.mode(0o700);
    }
    d.create(path).map_err(io_error)
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn label(stamp: i64) -> String {
    chrono::DateTime::from_timestamp(stamp, 0)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
impl Catalog {
    pub fn has_pin(&self) -> bool {
        self.items.iter().any(|r| r.root.is_some())
    }
    pub fn choose_pin(&self, account: &str) -> Result<migration::Reader> {
        let pins = self
            .items
            .iter()
            .filter(|r| r.root.is_some())
            .collect::<Vec<_>>();
        if let [pin] = pins.as_slice() {
            return self.read(account, pin.id);
        }
        for pin in pins {
            let answer = rfd::MessageDialog::new()
                .set_title("OpenLark")
                .set_description(format!(
                    "{} · 离线项目 #{} · {} 项 · {} 份附件。打开这份副本？
选择「否」查看下一份。",
                    label(pin.date),
                    pin.root.unwrap_or(0),
                    pin.docs,
                    pin.files
                ))
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show();
            match answer {
                rfd::MessageDialogResult::Yes => return self.read(account, pin.id),
                rfd::MessageDialogResult::No => continue,
                _ => break,
            }
        }
        Err("No offline project selected".into())
    }
    pub fn load(account: &str) -> Result<Self> {
        let path = root_dir(account)?.join("catalog.json");
        match fs::read(path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "Backup catalog is unreadable".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(io_error(e)),
        }
    }
    pub fn save(&self, account: &str) -> Result<()> {
        let dir = root_dir(account)?;
        prepare_dir(&dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(io_error)?;
        serde_json::to_writer(&mut temp, self).map_err(|_| "Cannot save backup catalog")?;
        temp.flush().map_err(io_error)?;
        temp.as_file().sync_all().map_err(io_error)?;
        temp.persist(dir.join("catalog.json"))
            .map_err(|_| "Cannot publish backup catalog")?;
        Ok(())
    }
    pub fn summary(&self) -> Value {
        let items=self.items.iter().map(|r|json!({"id":r.id,"date":label(r.date),"docs":r.docs,"files":r.files,"bytes":r.bytes,
            "scope":match r.root{Some(id)=>format!("离线项目 #{id}"),None=>match r.target{Target::S3{..}=>"S3".to_owned(),Target::Directory(_)=>"本地备份".to_owned()}}
        })).collect::<Vec<_>>();
        json!({"schedule":self.schedule.as_ref().map(|p|format!("{} · {} h × {} · {}",p.target.description(),p.hours,p.keep,label(p.next))),"items":items,"failure":self.failure})
    }
    pub fn read(&self, account: &str, id: Uuid) -> Result<migration::Reader> {
        let entry = self
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or("Backup entry not found")?;
        let mut ciphertext = entry.target.load(account, id)?;
        if hex::encode(store::digest(&mut ciphertext)?) != entry.digest {
            return Err("Backup replaced or damaged".into());
        }
        let key = sealed::stored(account, false)?;
        migration::Reader::from_file(sealed::open(&mut ciphertext, &key)?)
    }
    pub fn stop(&mut self) {
        self.schedule = None;
        self.failure = None;
    }
    pub fn configure(&mut self, account: &str, data: &Value) -> Result<()> {
        let hours = data["hours"]
            .as_str()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|n| (1..=720).contains(n))
            .ok_or("Choose an interval of 1–720 hours")?;
        let keep = data["keep"]
            .as_str()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .filter(|n| (1..=365).contains(n))
            .ok_or("Keep 1–365 copies")?;
        let target = if data["target"] == "s3" {
            Target::from_env()?
        } else {
            Self::pick_directory()?
        };
        let description=format!("加密备份全部工作区与云附件，每 {hours} 小时，保留最近 {keep} 份。\\nBack up all projects and cloud files every {hours} hours, retain {keep} scheduled copies.\\n{}",target.description()).replace("\\n","\n");
        if rfd::MessageDialog::new()
            .set_title("OpenLark")
            .set_description(description)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            != rfd::MessageDialogResult::Ok
        {
            return Err("Cancelled".into());
        }
        sealed::stored(account, true)?;
        self.schedule = Some(Plan {
            target,
            hours,
            keep,
            next: now(),
        });
        self.failure = None;
        Ok(())
    }
    fn pick_directory() -> Result<Target> {
        let selected = rfd::FileDialog::new()
            .set_title("OpenLark · 备份目录")
            .pick_folder()
            .ok_or("Cancelled")?;
        Ok(Target::Directory(
            selected.canonicalize().map_err(io_error)?,
        ))
    }
    fn due(&self, t: i64) -> bool {
        self.schedule.as_ref().is_some_and(|p| p.next <= t)
    }
    pub fn create(
        &mut self,
        account: &str,
        session: Option<&Session>,
        snapshot: &WorkspaceSnapshot,
        revision: u64,
        job: Job,
    ) -> Result<()> {
        let scheduled = matches!(job, Job::Scheduled);
        let root = if let Job::Pin(id, _) = job {
            Some(id)
        } else {
            None
        };
        let target = if root.is_some() {
            let dir = root_dir(account)?.join("offline");
            prepare_dir(&dir)?;
            Target::Directory(dir.canonicalize().map_err(io_error)?)
        } else if let Some(plan) = &self.schedule {
            plan.target.clone()
        } else if !scheduled {
            Self::pick_directory()?
        } else {
            return Err("Backup schedule paused".into());
        };
        let key = sealed::stored(account, true)?;
        let mut clear = make_tar(
            session,
            snapshot,
            revision,
            root,
            matches!(job, Job::Pin(_, true)),
        )?;
        let mut encrypted = tempfile::tempfile().map_err(io_error)?;
        sealed::encrypt(&mut clear, &mut encrypted, &key)?;
        drop(clear);
        let checked = migration::Reader::from_file(sealed::open(&mut encrypted, &key)?)?;
        let id = Uuid::new_v4();
        let bytes = encrypted.metadata().map_err(io_error)?.len();
        let hash = store::digest(&mut encrypted)?;
        target.save(account, id, &mut encrypted, hash)?;
        self.items.insert(
            0,
            Record {
                id,
                target: target.clone(),
                date: now(),
                docs: checked.inspection.snapshot.docs.len(),
                files: checked.inspection.files.len(),
                bytes,
                scheduled,
                root,
                digest: hex::encode(hash),
            },
        );
        self.failure = None;
        if let Some(plan) = &mut self.schedule {
            if scheduled {
                plan.next = now() + i64::from(plan.hours) * 3600;
            }
        }
        self.save(account)?;
        if scheduled {
            self.retain(account, &target)?;
            self.save(account)?;
        }
        Ok(())
    }
    fn retain(&mut self, account: &str, target: &Target) -> Result<()> {
        let Some(plan) = &self.schedule else {
            return Ok(());
        };
        let old = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, r)| r.scheduled && r.target == *target)
            .skip(plan.keep.max(1))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        for i in old.into_iter().rev() {
            let r = &self.items[i];
            r.target.prune(account, r.id, &r.digest)?;
            self.items.remove(i);
            self.save(account)?;
        }
        Ok(())
    }
}

pub enum Job {
    Manual,
    Scheduled,
    Pin(u64, bool),
}

/// Poll only while signed in. Derive due times from persisted wall clock so
/// sleep, restarts and missed runs cause one catch-up, never a burst.
pub struct Scheduler {
    next: Instant,
    pending: Option<mpsc::Receiver<(String, Result<bool>)>>,
}
impl Default for Scheduler {
    fn default() -> Self {
        Self {
            next: Instant::now(),
            pending: None,
        }
    }
}
impl Scheduler {
    pub fn poll(
        &mut self,
        session: &Arc<Session>,
        base: Option<&Arc<WorkspaceSnapshot>>,
        revision: u64,
    ) -> Option<Result<bool>> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((account, result)) => {
                    self.pending = None;
                    if account == session.account && result != Ok(false) {
                        return Some(result);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => {
                    self.pending = None;
                    return Some(Err("Backup worker interrupted".into()));
                }
            }
        }
        if Instant::now() < self.next {
            return None;
        }
        let snapshot = base?.clone();
        self.next = Instant::now() + Duration::from_secs(60);
        let (tx, rx) = mpsc::channel();
        let session = session.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let result = run_schedule(&session, &snapshot, revision);
            let _ = tx.send((session.account.clone(), result));
        });
        None
    }
}

fn run_schedule(s: &Session, snapshot: &WorkspaceSnapshot, revision: u64) -> Result<bool> {
    if !root_dir(&s.account)?.join("catalog.json").exists() {
        return Ok(false);
    }
    let _guard = BACKUP_LOCK
        .try_lock()
        .map_err(|_| "Backup is already running")?;
    let mut catalog = Catalog::load(&s.account)?;
    if !catalog.due(now()) {
        return Ok(false);
    }
    if let Err(error) = catalog.create(&s.account, Some(s), snapshot, revision, Job::Scheduled) {
        catalog.failure = Some(error.clone());
        if let Some(plan) = &mut catalog.schedule {
            plan.next = now() + 300;
        }
        catalog.save(&s.account)?;
        return Err(error);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_after_several_missed_runs_is_due_once() {
        let target = Target::Directory("test".into());
        let mut catalog = Catalog {
            schedule: Some(Plan {
                target,
                hours: 24,
                keep: 7,
                next: 1000,
            }),
            ..Default::default()
        };
        assert!(!catalog.due(999));
        assert!(catalog.due(1000));
        assert!(catalog.due(900000));
        catalog.stop();
        assert!(!catalog.due(900000));
    }
    #[test]
    fn streams_to_private_directory_and_refuses_to_prune_changed_bytes() {
        let root = tempfile::tempdir().unwrap();
        let target = Target::Directory(root.path().canonicalize().unwrap());
        let mut source = tempfile::tempfile().unwrap();
        source.write_all(b"test").unwrap();
        let hash = store::digest(&mut source).unwrap();
        let id = Uuid::new_v4();
        target.save("user", id, &mut source, hash).unwrap();
        assert!(target.prune("user", id, "incorrect").is_err());
        assert!(target.load("user", id).is_ok());
        target.prune("user", id, &hex::encode(hash)).unwrap();
        assert!(target.load("user", id).is_err());
    }
}
