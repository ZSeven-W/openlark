use std::path::PathBuf;

use jiange_server::{build_router, AppState};

#[tokio::main]
async fn main() {
    let mut addr = "127.0.0.1:8080".to_string();
    let mut data_file: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--addr" => {
                if let Some(v) = args.next() {
                    addr = v;
                }
            }
            "--data-file" => {
                if let Some(v) = args.next() {
                    data_file = Some(PathBuf::from(v));
                }
            }
            _ => {}
        }
    }

    let state = AppState::new_with_persistence(data_file, true);
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind jiange-server listener");
    println!("jiange-rust-server listening on http://{addr}");
    axum::serve(listener, app)
        .await
        .expect("serve jiange-server");
}
