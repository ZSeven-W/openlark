use super::{Config, Error, Result, Space};
use mysql::{
    prelude::Queryable, OptsBuilder, Pool, PoolConstraints, PoolOpts, PooledConn, SslOpts,
};
use std::{path::PathBuf, time::Duration};

#[derive(Clone)]
pub struct Db(Pool);
pub type FeedbackRow = (Vec<u8>, Vec<u8>, String, Vec<u8>);
pub type FileRow = (Vec<u8>, Vec<u8>, u64);

pub(super) fn db_error(e: mysql::Error) -> Error {
    match e {
        mysql::Error::MySqlError(ref err) if err.code == 1062 => Error::Conflict,
        mysql::Error::MySqlError(ref err) => {
            eprintln!("MySQL returned {}", err.code);
            Error::Storage
        }
        _ => Error::Storage,
    }
}

pub const FREE_BYTES: u64 = 1024 * 1024 * 1024;
const PART: usize = 2 * 1024 * 1024;
const ENVELOPE_BYTES: u64 = 12 + 16; // AES-GCM nonce and tag are not user storage.

pub(super) fn check_quota(used: u64, old: u64, new: u64) -> Result<()> {
    if new > old && used.saturating_add(new - old) > FREE_BYTES {
        Err(Error::Quota)
    } else {
        Ok(())
    }
}

// Serialize every capacity-increasing mutation against the same account row.
// An account can upload its first attachment before making its first edit.
pub(super) fn lock_usage(tx: &mut mysql::Transaction<'_>, space: Space) -> Result<(u64, u64)> {
    tx.exec_drop("INSERT INTO ol_web_spaces(space_id,revision,sealed_snapshot) VALUES (?,0,X'') ON DUPLICATE KEY UPDATE revision=revision",(&space[..],)).map_err(db_error)?;
    let (rev,len):(u64,u64)=tx.exec_first("SELECT revision,OCTET_LENGTH(sealed_snapshot) FROM ol_web_spaces WHERE space_id=? FOR UPDATE",(&space[..],)).map_err(db_error)?.ok_or(Error::Storage)?;
    Ok((rev, len.saturating_sub(ENVELOPE_BYTES) + extra(tx, space)?))
}

fn extra(c: &mut impl Queryable, space: Space) -> Result<u64> {
    c.exec_first("SELECT CAST(COALESCE(SUM(OCTET_LENGTH(payload)),0) AS UNSIGNED) FROM ol_web_chunks WHERE space_id=?",(&space[..],)).map_err(db_error)?.ok_or(Error::Storage)
}

pub(super) fn file_usage(c: &mut impl Queryable, space: Space) -> Result<u64> {
    c.exec_first(
        "SELECT CAST((SELECT COALESCE(SUM(byte_size),0) FROM ol_web_files WHERE space_id=?) + \
         (SELECT COALESCE(SUM(body_size),0) FROM ol_web_deliveries WHERE space_id=?) AS UNSIGNED)",
        (&space[..], &space[..]),
    )
    .map_err(db_error)?
    .ok_or(Error::Storage)
}

impl Db {
    pub fn new(cfg: &Config) -> Result<Self> {
        let tls = match &cfg.mysql_ca {
            Some(path) => Some(SslOpts::default().with_root_cert_path(Some(PathBuf::from(path)))),
            None if cfg.allow_non_tls_mysql => None,
            None => Some(SslOpts::default()),
        };
        let pool_opts =
            PoolOpts::default().with_constraints(PoolConstraints::new(0, 8).ok_or(Error::Config)?);
        let opts = OptsBuilder::default()
            .ip_or_hostname(Some(&cfg.mysql_host))
            .tcp_port(cfg.mysql_port)
            .user(Some(&cfg.mysql_user))
            .pass(Some(&cfg.mysql_password))
            .db_name(Some(&cfg.mysql_db))
            .ssl_opts(tls)
            .prefer_socket(false)
            .pool_opts(pool_opts)
            .tcp_connect_timeout(Some(Duration::from_secs(6)))
            .read_timeout(Some(Duration::from_secs(15)))
            .write_timeout(Some(Duration::from_secs(15)));
        Pool::new(opts).map(Self).map_err(db_error)
    }

    pub(super) async fn run<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut PooledConn) -> Result<T> + Send + 'static,
    {
        let pool = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut c = pool
                .try_get_conn(Duration::from_secs(8))
                .map_err(db_error)?;
            f(&mut c)
        })
        .await
        .map_err(|_| Error::Storage)?
    }

    pub async fn initialize(&self) -> Result<()> {
        self.run(|conn| {
            for q in include_str!("schema.sql")
                .split(';')
                .map(str::trim)
                .filter(|q| !q.is_empty())
            {
                conn.query_drop(q).map_err(db_error)?;
            }
            Ok(())
        })
        .await
    }

    pub async fn ready(&self) -> Result<()> {
        self.run(|conn| {
            conn.query_drop(
                "SELECT space_id,request_id,sealed_body,created_at FROM ol_web_feedback LIMIT 0",
            )
            .map_err(db_error)?;
            conn.query_drop("SELECT space_id,delivery_id,digest,expires,sealed_summary,sealed_body,body_size,visits FROM ol_web_deliveries LIMIT 0").map_err(db_error)?;
            conn.query_drop("SELECT space_id,part,payload FROM ol_web_chunks LIMIT 0").map_err(db_error)?;
            conn.query_drop("SELECT space_id,doc_id,digest,expires,editable,pass_hash FROM ol_web_links LIMIT 0").map_err(db_error)?;
            conn.query_drop("SELECT id,owner_id,member_id,workspace,generation,sealed_record FROM ol_web_team_memberships LIMIT 0")
                .map_err(db_error)?;
            conn.query_drop("SELECT space_id,revision,sealed_snapshot FROM ol_web_spaces LIMIT 0")
                .map_err(db_error)?;
            conn.query_drop(
                "SELECT space_id,file_id,sealed_name,byte_size FROM ol_web_files LIMIT 0",
            )
            .map_err(db_error)
        })
        .await
    }

    pub async fn insert_report(
        &self,
        space: Space,
        id: [u8; 16],
        body: Vec<u8>,
    ) -> Result<Option<Vec<u8>>> {
        self.run(move |c| {
            let mut tx = c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
            // Use the existing per-account lock. No snapshot revision or quota change.
            lock_usage(&mut tx,space)?;
            let key = (&space[..],&id[..]);
            let old: Option<Vec<u8>> = tx.exec_first("SELECT sealed_body FROM ol_web_feedback WHERE space_id=? AND request_id=?",key).map_err(db_error)?;
            if old.is_none() {
                let recent: u64 = tx.exec_first("SELECT COUNT(*) FROM ol_web_feedback WHERE space_id=? AND created_at>=NOW(6)-INTERVAL 1 HOUR",(&space[..],)).map_err(db_error)?.ok_or(Error::Storage)?;
                if recent >= 10 { return Err(Error::Busy); }
                tx.exec_drop("INSERT INTO ol_web_feedback (space_id,request_id,sealed_body) VALUES (?,?,?)",(&space[..],&id[..],body)).map_err(db_error)?;
            }
            tx.commit().map_err(db_error)?;
            Ok(old)
        }).await
    }

    pub async fn reports(&self, limit: u32) -> Result<Vec<FeedbackRow>> {
        self.run(move |c| c.exec("SELECT space_id,request_id,CAST(created_at AS CHAR),sealed_body FROM ol_web_feedback ORDER BY created_at DESC LIMIT ?",(limit,)).map_err(db_error)).await
    }

    pub async fn read(&self, s: Space) -> Result<Option<(u64, Vec<u8>)>> {
        self.run(move |conn| {
            let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
            let found:Option<(u64,Vec<u8>)>=tx.exec_first("SELECT revision,sealed_snapshot FROM ol_web_spaces WHERE space_id=? AND revision>0",(&s[..],)).map_err(db_error)?;
            let Some((revision,mut body))=found else{return Ok(None)};
            if body.len()>=PART {
                let parts:Vec<Vec<u8>>=tx.exec("SELECT payload FROM ol_web_chunks WHERE space_id=? ORDER BY part",(&s[..],)).map_err(db_error)?;
                for p in parts{body.extend(p)}
            }
            tx.commit().map_err(db_error)?;
            Ok(Some((revision,body)))
        })
        .await
    }

    pub async fn usage(&self, space: Space) -> Result<u64> {
        self.run(move |c| {
            let len = c
                .exec_first::<u64, _, _>(
                    "SELECT OCTET_LENGTH(sealed_snapshot) FROM ol_web_spaces WHERE space_id=?",
                    (&space[..],),
                )
                .map_err(db_error)?
                .unwrap_or(0);
            Ok(len
                .saturating_sub(ENVELOPE_BYTES)
                .saturating_add(extra(c, space)?)
                .saturating_add(file_usage(c, space)?))
        })
        .await
    }

    pub async fn write(
        &self,
        space: Space,
        revision: u64,
        body: Vec<u8>,
        live: std::collections::HashSet<u64>,
        guard: Option<Vec<u8>>,
    ) -> Result<u64> {
        self.write_guarded(space, revision, body, live, guard, None).await
    }

    pub(super) async fn write_guarded(
        &self, space: Space, revision: u64, body: Vec<u8>,
        live: std::collections::HashSet<u64>, guard: Option<Vec<u8>>,
        team: Option<super::teams::WriteGuard>,
    ) -> Result<u64> {
        self.run(move |c| {
            let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
            let (current,previous)=lock_usage(&mut tx,space)?;
            if current!=revision{return Err(Error::Conflict);}
            if let Some(team)=team { team.validate(&mut tx,space)?; }
            let files=file_usage(&mut tx,space)?;
            let bytes=(body.len() as u64).saturating_sub(ENVELOPE_BYTES);
            check_quota(files.saturating_add(previous),previous,bytes)?;
            if let Some(digest)=guard {
                let ok:Option<u64>=tx.exec_first("SELECT doc_id FROM ol_web_links WHERE space_id=? AND digest=? AND editable=1 AND expires>UNIX_TIMESTAMP() FOR UPDATE",(&space[..],digest)).map_err(db_error)?;
                if ok.is_none(){return Err(Error::Unauthorized)}
            }
            let links:Vec<u64>=tx.exec("SELECT doc_id FROM ol_web_links WHERE space_id=? FOR UPDATE",(&space[..],)).map_err(db_error)?;
            for id in links.into_iter().filter(|id|!live.contains(id)){
                tx.exec_drop("DELETE FROM ol_web_links WHERE space_id=? AND doc_id=?",(&space[..],id)).map_err(db_error)?;
            }
            tx.exec_drop("DELETE FROM ol_web_chunks WHERE space_id=?",(&space[..],)).map_err(db_error)?;
            for (i,chunk) in body.chunks(PART).enumerate().skip(1) {
                tx.exec_drop("INSERT INTO ol_web_chunks(space_id,part,payload) VALUES(?,?,?)",(&space[..],i as u32,chunk)).map_err(db_error)?;
            }
            tx.exec_drop("UPDATE ol_web_spaces SET sealed_snapshot=?,revision=revision+1 WHERE space_id=? AND revision=?",(&body[..body.len().min(PART)],&space[..],revision)).map_err(db_error)?;
            if tx.affected_rows()!=1 {return Err(Error::Conflict);}
            tx.commit().map_err(db_error)?;
            Ok(files+bytes)
        }).await
    }

    pub async fn insert_file(
        &self,
        space: Space,
        id: [u8; 16],
        name: Vec<u8>,
        len: u64,
    ) -> Result<()> {
        self.run(move |c|{
            let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
            let (_,snapshot)=lock_usage(&mut tx,space)?;
            check_quota(file_usage(&mut tx,space)?.saturating_add(snapshot),0,len)?;
            tx.exec_drop("INSERT INTO ol_web_files (space_id,file_id,sealed_name,byte_size) VALUES (?,?,?,?)",
                (&space[..],&id[..],name,len)).map_err(db_error)?;
            tx.commit().map_err(db_error)
        }).await
    }
    pub async fn files(&self, space: Space) -> Result<Vec<FileRow>> {
        self.run(move |conn|conn.exec("SELECT file_id,sealed_name,byte_size FROM ol_web_files WHERE space_id=? ORDER BY created_at DESC",
            (&space[..],)).map_err(db_error)).await
    }
    pub async fn file_exists(&self, space: Space, id: [u8; 16]) -> Result<()> {
        self.run(move |conn| {
            conn.exec_first::<u8, _, _>(
                "SELECT 1 FROM ol_web_files WHERE space_id=? AND file_id=?",
                (&space[..], &id[..]),
            )
            .map_err(db_error)?
            .map(|_| ())
            .ok_or(Error::Missing)
        })
        .await
    }
    pub async fn remove_file(&self, space: Space, id: [u8; 16]) -> Result<()> {
        self.run(move |conn| {
            conn.exec_drop(
                "DELETE FROM ol_web_files WHERE space_id=? AND file_id=?",
                (&space[..], &id[..]),
            )
            .map_err(db_error)
        })
        .await
    }
}

#[test]
fn quota_boundaries() {
    assert!(check_quota(FREE_BYTES - 1, 0, 1).is_ok());
    assert!(check_quota(FREE_BYTES - 1, 0, 2).is_err());
    assert!(check_quota(FREE_BYTES, 256, 257).is_err());
    assert!(check_quota(FREE_BYTES, 256, 256).is_ok());
    assert!(check_quota(FREE_BYTES + 1, 256, 150).is_ok());
}
