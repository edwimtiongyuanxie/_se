use std::net::SocketAddr;

use taskboard_server::{app, AppState};

#[tokio::main]
async fn main() {
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);

    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("failed to bind server socket");
    let addr: SocketAddr = listener.local_addr().expect("local addr");
    // System tests spawn this binary with PORT=0 and parse this exact line
    // to learn the OS-assigned port, so keep the format stable.
    println!("listening on http://{addr}");

    axum::serve(listener, app(AppState::from_env()))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("server error");
}
