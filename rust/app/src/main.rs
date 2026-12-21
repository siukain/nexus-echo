mod accounts;
mod audio_health;
mod application_audio;
mod native_ingest;
mod desktop_metrics;
mod calls;
mod codex_notices;
mod live_lab;
mod pages;
mod providers;
mod realtime;
mod settings;
mod speech;
mod tls;
mod units;
mod web;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    extract::{ConnectInfo, Request},
    serve::ListenerExt,
};
use futures_util::FutureExt;
#[derive(Clone)]
pub struct Server {
    port: u16,
    pub calls: Arc<calls::Calls>,
    pub realtime: Arc<realtime::Realtime>,
    pub native_ingest: Arc<native_ingest::NativeIngest>,
    pub scheme: &'static str,
}

impl Server {
    pub fn public_host(&self) -> String {
        format!("localhost:{}", self.port)
    }
    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.public_host())
    }
}

fn local_peer(req: &Request) -> bool {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|peer| match peer.0.ip() {
            std::net::IpAddr::V4(ip) => ip == std::net::Ipv4Addr::LOCALHOST,
            std::net::IpAddr::V6(ip) => {
                ip.is_loopback() || ip.to_ipv4_mapped() == Some(std::net::Ipv4Addr::LOCALHOST)
            }
        })
}

fn app_root() -> PathBuf {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    match std::env::var_os("COPILOT_ROOT") {
        Some(path) => root.join(path),
        None => root,
    }
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref()==Some("--desktop-account"){accounts::run().await;return}
    web::enabled();
    settings::initialize();
    if let Some(log) = std::env::var_os("RUST_ANYTHING_FALLBACK_LOG") {
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log);
    }
    let port = std::env::var("PORT")
        .or_else(|_| std::env::var("COPILOT_PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3003);
    let host = speech::service_url("COPILOT_HOST", "127.0.0.1");
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("binding the port");
    let _notice_worker = if std::env::var("NEXUS_ECHO_EXTERNAL_NOTICES").as_deref() == Ok("1") { None } else { codex_notices::start_worker() };
    let certificates = tls::load().await.expect("loading TLS configuration");
    let state = Server {
        port: listener.local_addr().expect("bound address").port(),
        calls: calls::Calls::new().expect("loading meeting data"),
        realtime: Arc::default(),
        native_ingest: Arc::default(),
        scheme: if certificates.is_some() {
            "https"
        } else {
            "http"
        },
    };
    if std::env::var_os("COPILOT_ANNOUNCE_PORT").is_some() {
        use std::io::Write;
        println!("COPILOT_READY {}", state.origin());
        let _ = std::io::stdout().flush();
    }
    let app = units::router().with_state(state);
    if let Some(config) = certificates {
        tls::serve(listener, app, config)
            .await
            .expect("serving HTTPS");
        return;
    }
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    let shutdown = shutdown_signal().boxed().shared();
    let serving = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown.clone());
    tokio::select! {
        served = std::future::IntoFuture::into_future(serving) => served.expect("serving"),
        () = async {
            shutdown.await;
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        } => {}
    }
}

async fn shutdown_signal() {
    if std::env::var_os("COPILOT_SHUTDOWN_STDIN").is_some() {
        let _ = tokio::task::spawn_blocking(|| {
            use std::io::Read;
            let _ = std::io::stdin().read(&mut [0u8; 1]);
        }).await;
        return;
    }
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("registering SIGTERM");
        tokio::select! { _=tokio::signal::ctrl_c()=>{}, _=term.recv()=>{} }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
