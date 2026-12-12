//! Starts the whole app in-process on a real socket and talks HTTP to it.

use rusted_punk_server::{db, local, serve, AppState};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use tokio::net::TcpListener;

fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[tokio::test]
async fn health_route_answers_over_http() {
    let dir = tempfile::tempdir().unwrap();
    let conn = db::open(&dir.path().join("test.sqlite")).unwrap();
    let gm = local::local_gm(&conn).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(serve(
        listener,
        AppState::new(conn, gm),
        std::future::pending(),
    ));

    let (health, missing) = tokio::task::spawn_blocking(move || {
        (http_get(addr, "/health"), http_get(addr, "/no-such-page"))
    })
    .await
    .unwrap();
    server.abort();

    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    let body = health.split("\r\n\r\n").nth(1).unwrap();
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["schema_version"], db::MIGRATIONS.len());

    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");
}
