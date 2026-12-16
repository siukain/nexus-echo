use std::{io, net::SocketAddr, path::PathBuf, time::Duration};

use axum::Router;
use axum_server::{Handle, tls_rustls::RustlsConfig};
use tokio::net::TcpListener;

use crate::{app_root, shutdown_signal, speech::setting};

pub async fn load() -> io::Result<Option<RustlsConfig>> {
    let root = app_root();
    let cert = setting("TLS_CERT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("certs/copilot-cert.pem"));
    let key = setting("TLS_KEY_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("certs/copilot-key.pem"));
    if !cert.try_exists()? || !key.try_exists()? {
        return Ok(None);
    }
    RustlsConfig::from_pem_file(cert, key).await.map(Some)
}

pub async fn serve(listener: TcpListener, app: Router, config: RustlsConfig) -> io::Result<()> {
    let server = axum_server::from_tcp_rustls(listener.into_std()?, config)?;
    let handle = Handle::<SocketAddr>::new();
    let shutdown = tokio::spawn({
        let handle = handle.clone();
        async move {
            shutdown_signal().await;
            handle.graceful_shutdown(Some(Duration::from_secs(10)));
        }
    });
    let result = server
        .handle(handle)
        .serve(app.into_make_service_with_connect_info::<SocketAddr>())
        .await;
    shutdown.abort();
    result
}
