use std::path::PathBuf;

use openlark_server::{build_router, AppState};

#[tokio::main]
async fn main() {
    let mut addr = std::env::var("OPENLARK_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let mut data_dir: Option<PathBuf> = std::env::var("OPENLARK_DATA_DIR").ok().map(PathBuf::from);
    let mut data_file: Option<PathBuf> = std::env::var("OPENLARK_DATA_FILE").ok().map(PathBuf::from);
    let mut demo_mode = matches!(
        std::env::var("OPENLARK_DEMO_MODE").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    );

    let mut import = None;
    let mut owner = None;
    let mut inspect = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--import-cloud" => import=Some(PathBuf::from(args.next().unwrap_or_default())),
            "--owner-email" => owner=args.next(),
            "--dry-run" => inspect=true,
            "--addr" => {
                if let Some(v) = args.next() {
                    addr = v;
                }
            }
            "--data-dir" => {
                if let Some(v) = args.next() {
                    data_dir = Some(PathBuf::from(v));
                }
            }
            "--data-file" => {
                if let Some(v) = args.next() {
                    data_file = Some(PathBuf::from(v));
                }
            }
            "--demo" => {
                demo_mode = true;
            }
            _ => {}
        }
    }

    if let Some(archive)=import {
        if let Err(error)=openlark_server::migration::command(&archive,data_dir.as_deref(),owner.as_deref(),inspect){
            eprintln!("Cloud import failed: {error}");std::process::exit(1);
        }
        return;
    }
    let persistence = data_dir.or(data_file);
    let state = AppState::new_with_persistence(persistence, demo_mode);
    openlark_server::spawn_background_jobs(state.clone());
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind openlark-server listener");
    println!("openlark-rust-server listening on http://{addr} (demo_mode={demo_mode})");
    axum::serve(listener, app)
        .await
        .expect("serve openlark-server");
}
