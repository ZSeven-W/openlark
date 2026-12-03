use std::path::PathBuf;

use openlark_server::{build_router, export_backup, restore_backup, AppState};

use crate::error::{CliError, CliResult};

pub async fn run_server(addr: &str, data_file: Option<PathBuf>) -> CliResult<()> {
    let state = AppState::new_with_persistence(data_file, true);
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("openlark-rust-server listening on http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

pub fn run_backup(data_file: PathBuf, out: PathBuf) -> CliResult<serde_json::Value> {
    let state = AppState::new_with_persistence(Some(data_file), false);
    let manifest = export_backup(&state, &out).map_err(CliError::Message)?;
    Ok(serde_json::to_value(&manifest)?)
}

pub fn run_restore(data_file: PathBuf, archive: PathBuf) -> CliResult<serde_json::Value> {
    let state = AppState::new_with_persistence(Some(data_file), false);
    let manifest = restore_backup(&state, &archive).map_err(CliError::Message)?;
    Ok(serde_json::to_value(&manifest)?)
}
