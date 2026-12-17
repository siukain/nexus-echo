//! Desktop-only account commands. No web route, command-line secret, or token in responses.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use pilot::vault::{self, Result, Store};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, Read},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use uuid::Uuid;

struct Proof {
    secret: String,
    path: String,
    host: String,
}
impl Proof {
    fn new(port: u16) -> Self {
        Self {
            secret: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
            path: format!("/nexus/{}", Uuid::new_v4().simple()),
            host: format!("localhost:{port}"),
        }
    }
    fn url(&self) -> Url {
        let mut url = Url::parse("https://openrouter.ai/auth").unwrap();
        url.query_pairs_mut()
            .append_pair(
                "callback_url",
                &format!("http://{}{}", self.host, self.path),
            )
            .append_pair(
                "code_challenge",
                &URL_SAFE_NO_PAD.encode(Sha256::digest(self.secret.as_bytes())),
            )
            .append_pair("code_challenge_method", "S256")
            .append_pair("key_label", "Nexus Echo");
        url
    }
    fn parse(&self, header: &str) -> Option<Result<String>> {
        let mut lines = header.split("\r\n");
        let parts = lines.next()?.split_ascii_whitespace().collect::<Vec<_>>();
        if parts.len() != 3 || parts[0] != "GET" || !parts[2].starts_with("HTTP/1.") {
            return None;
        }
        let hosts = lines
            .filter_map(|line| line.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
            .collect::<Vec<_>>();
        if hosts != [self.host.as_str()] || parts[1].split_once('?')?.0 != self.path {
            return None;
        }
        let url = Url::parse(&format!("http://{}{}", self.host, parts[1])).ok()?;
        if url.query_pairs().any(|(k, _)| k == "error") {
            return Some(Err("denied"));
        }
        let codes = url
            .query_pairs()
            .filter(|(k, _)| k == "code")
            .collect::<Vec<_>>();
        if codes.len() != 1 || codes[0].1.is_empty() {
            return None;
        }
        Some(Ok(codes[0].1.to_string()))
    }
    async fn receive(&self, listener: TcpListener) -> Result<String> {
        loop {
            let (mut socket, _) = listener.accept().await.map_err(|_| "network")?;
            let request = timeout(Duration::from_secs(2), async {
                let mut buf = [0u8; 16384];
                let mut n = 0;
                while n < buf.len() {
                    let len = socket.read(&mut buf[n..]).await.ok()?;
                    if len == 0 {
                        return None;
                    }
                    n += len;
                    if let Some(end) = buf[..n].windows(4).position(|v| v == b"\r\n\r\n") {
                        return self.parse(std::str::from_utf8(&buf[..end]).ok()?);
                    }
                }
                None
            })
            .await
            .ok()
            .flatten();
            let (status, msg) = if request.is_some() {
                (
                    "200 OK",
                    "Vuelve a Nexus Echo para comprobar la conexión. Puedes cerrar esta ventana.",
                )
            } else {
                ("400 Bad Request", "Solicitud no reconocida.")
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{msg}"
            );
            let _ = socket.write_all(response.as_bytes()).await;
            if let Some(result) = request {
                return result;
            }
        }
    }
}
fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "network")
}
async fn exchange(
    client: &reqwest::Client,
    url: &str,
    code: String,
    proof: &Proof,
) -> Result<String> {
    let res = client
        .post(url)
        .json(&json!({"code":code,"code_verifier":proof.secret,"code_challenge_method":"S256"}))
        .send()
        .await
        .map_err(|_| "network")?;
    if !res.status().is_success() {
        return Err("denied");
    }
    let data = res.json::<Value>().await.map_err(|_| "network")?;
    data["key"]
        .as_str()
        .filter(|s| vault::valid(s))
        .map(String::from)
        .ok_or("denied")
}
async fn openrouter() -> Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| "network")?;
    let proof = Proof::new(listener.local_addr().map_err(|_| "network")?.port());
    let url = proof.url();
    let program = if cfg!(windows) {
        "explorer.exe"
    } else {
        "/usr/bin/open"
    };
    let status = tokio::process::Command::new(program)
        .arg(url.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map_err(|_| "browser")?;
    if !cfg!(windows) && !status.success() {
        return Err("browser");
    }
    let code = proof.receive(listener).await?;
    exchange(
        &client()?,
        "https://openrouter.ai/api/v1/auth/keys",
        code,
        &proof,
    )
    .await
}
async fn validate(id: &str, key: &str) -> Result<()> {
    if !vault::valid(key) {
        return Err("invalid");
    }
    let url = match id {
        "openai" => "https://api.openai.com/v1/models",
        "openrouter" => "https://openrouter.ai/api/v1/key",
        _ => return Err("invalid"),
    };
    let response = client()?
        .get(url)
        .bearer_auth(key)
        .send()
        .await
        .map_err(|_| "network")?;
    match response.status().as_u16() {
        200 => Ok(()),
        401 | 403 => Err("denied"),
        429 => Err("limit"),
        _ => Err("network"),
    }
}
fn metadata(store: &impl Store, legacy: &Value) -> Result<Value> {
    let mut data = json!({});
    for id in vault::PROVIDERS {
        data[id] = json!({"stored":store.get(id)?.is_some(),"legacy":legacy[id].is_string()});
    }
    Ok(data)
}
async fn perform(input: Value) -> Result<Value> {
    let root = vault::profile()
        .filter(|p| p.is_absolute())
        .ok_or("invalid")?;
    let store = vault::Native(root.clone());
    let action = input["action"].as_str().ok_or("invalid")?;
    let id = input["provider"].as_str().unwrap_or("");
    if action == "status" {
        let legacy = vault::legacy(&root);
        let mut data = metadata(&store, &legacy.clone().unwrap_or_default())?;
        data["legacyError"] = json!(legacy.is_err());
        data["codex"] = json!(pilot::codex::desktop_session("status").await?);
        return Ok(data);
    }
    if id == "codex" {
        return Ok(json!({"codex":pilot::codex::desktop_session(action).await?}));
    }
    if !vault::PROVIDERS.contains(&id) {
        return Err("invalid");
    }
    match action {
        "migrate" => vault::migrate(&store, &root, id)?,
        "disconnect" => store.put(id, None)?,
        "verify" => validate(id, &store.get(id)?.ok_or("invalid")?).await?,
        "save" | "login" => {
            let key = if action == "login" && id == "openrouter" {
                openrouter().await?
            } else if action == "save" {
                input["key"].as_str().ok_or("invalid")?.trim().to_owned()
            } else {
                return Err("invalid");
            };
            validate(id, &key).await?;
            store.put(id, Some(&key))?;
            if store.get(id)?.as_deref() != Some(&key) {
                return Err("storage");
            }
        }
        _ => return Err("invalid"),
    }
    Ok(json!({"ok":true}))
}

pub async fn run() {
    // EOF on the parent's private pipe cancels pending browser logins.
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (cancel, closed) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut pipe = std::io::stdin().lock();
        let mut first = String::new();
        let _ = (&mut pipe).take(8192).read_line(&mut first);
        let _ = tx.send(serde_json::from_str::<Value>(&first).unwrap_or_default());
        let _ = pipe.read(&mut [0u8]);
        let _ = cancel.send(());
    });
    let input = rx.await.unwrap_or_default();
    let login = input["action"] == "login";
    let result = tokio::select! {
    result=timeout(Duration::from_secs(if login{180}else{25}),perform(input))=>result.unwrap_or(Err("timeout")),
    _=closed,if login=>Err("cancelled")
    };
    println!("{}", result.unwrap_or_else(|e| json!({"error":e})));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_never_returns_credentials() {
        struct Fake;
        impl Store for Fake {
            fn get(&self, id: &str) -> Result<Option<String>> {
                Ok((id == "openai").then(|| "private-fixture".into()))
            }
            fn put(&self, _: &str, _: Option<&str>) -> Result<()> {
                panic!("status is read-only")
            }
        }
        let info = metadata(&Fake, &json!({"openrouter":"old-secret"})).unwrap();
        assert_eq!(
            info,
            json!({"openai":{"stored":true,"legacy":false},"openrouter":{"stored":false,"legacy":true}})
        );
    }
    #[tokio::test]
    async fn browser_loopback_and_exchange() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let proof = Proof::new(port);
        let url = proof.url();
        assert!(!url.as_str().contains(&proof.secret));
        assert!(url.query_pairs().any(|(k, v)| k == "code_challenge"
            && v == URL_SAFE_NO_PAD.encode(Sha256::digest(proof.secret.as_bytes()))));
        let header = |path: &str, query: &str| {
            format!("GET {path}?{query} HTTP/1.1\r\nHost: {}", proof.host)
        };
        assert_eq!(proof.parse(&header("/wrong", "code=x")), None);
        assert_eq!(proof.parse(&header(&proof.path, "code=x&code=y")), None);
        assert_eq!(
            proof.parse(&header(&proof.path, "error=denied")),
            Some(Err("denied"))
        );
        assert_eq!(
            proof.parse(&header(&proof.path, "code=x").replace("localhost", "other")),
            None
        );
        let browser = async {
            let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            stream
                .write_all(format!("{}\r\n\r\n", header(&proof.path, "code=fake")).as_bytes())
                .await
                .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).await.unwrap();
            assert!(response.contains("200 OK") && !response.contains("fake"));
        };
        let (code, _) = tokio::join!(proof.receive(listener), browser);
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        let expected = proof.secret.clone();
        let router = axum::Router::new().route(
            "/exchange",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                assert_eq!(body["code"], "fake");
                assert_eq!(body["code_verifier"], expected);
                assert_eq!(body["code_challenge_method"], "S256");
                axum::Json(json!({"key":"synthetic-secret"}))
            }),
        );
        let job = tokio::spawn(async move { axum::serve(server, router).await.unwrap() });
        let key = exchange(
            &client().unwrap(),
            &format!("http://{addr}/exchange"),
            code.unwrap(),
            &proof,
        )
        .await
        .unwrap();
        assert_eq!(key, "synthetic-secret");
        job.abort()
    }
}
