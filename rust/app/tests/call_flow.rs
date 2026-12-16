use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    time::sleep,
};

async fn run_app(root: &Path, provider: &str) -> (Child, String) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    drop(socket);
    let child = Command::new(env!("CARGO_BIN_EXE_pilot"))
        .env("PATH", "")
        .env("PORT", port.to_string())
        .env("COPILOT_ROOT", root)
        .env("COPILOT_DATA_DIR", root.join("data"))
        .env("COPILOT_BRAIN", "ollama")
        .env("COPILOT_TRANSCRIPTION", "whisper")
        .env("COPILOT_RETENTION_DAYS", "0")
        .env("COPILOT_WASM_UI", "0")
        .env("OLLAMA_BASE_URL", provider)
        .env("DIARIZE_URL", provider)
        .env("TTS_URL", provider)
        .env("OPENAI_API_KEY", "")
        .env("OPENROUTER_API_KEY", "")
        .env("TLS_CERT_PATH", root.join("missing.pem"))
        .env("TLS_KEY_PATH", root.join("missing.key"))
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let base = format!("http://127.0.0.1:{port}");
    for _ in 0..120 {
        if reqwest::get(format!("{base}/state"))
            .await
            .is_ok_and(|response| response.status().is_success())
        {
            return (child, base);
        }
        sleep(Duration::from_millis(25)).await;
    }
    panic!("el servidor Rust no inició");
}

async fn send(
    http: &Client,
    base: &str,
    method: Method,
    path: &str,
    body: Value,
    status: u16,
) -> Value {
    let response = http
        .request(method, format!("{base}{path}"))
        .json(&body)
        .send()
        .await
        .unwrap();
    let actual = response.status().as_u16();
    let text = response.text().await.unwrap();
    assert_eq!(actual, status, "{path}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

async fn open_review(http: &Client, base: &str) -> Value {
    send(
        http,
        base,
        Method::GET,
        "/meeting-review/current",
        Value::Null,
        200,
    )
    .await
}

async fn completion(Json(body): Json<Value>) -> Json<Value> {
    let messages = body["messages"].as_array().unwrap();
    let system = messages[0]["content"].as_str().unwrap();
    let result = if system.starts_with("Evalúa una reunión") {
        let data: Value = serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
        let segment = &data["segments"][0];
        json!({"summary":"Revisión verificada","coverage":data["coverage"],"objectiveResults":[{
            "objectiveId":"o1","status":"cumplido","rationale":"Confirmado por el interlocutor",
            "evidence":[{"segmentId":segment["id"],"speaker":segment["speaker"],"quote":"Pablo confirmó el alcance"}],
            "uncertainties":[],"nextQuestion":"¿Cuándo empezamos?"
        }],"strengths":[],"improvements":[],"commitments":[],"unknowns":[],"spokenSummary":"Alcance confirmado."})
    } else if system.contains("Actualiza la memoria previa") {
        json!({"insight":"Alcance confirmado","memory":{"summary":"Pablo confirmó el alcance","needs":[],"objections":[],"agreements":[],"nextSteps":[],"unknowns":[]}})
    } else {
        json!({"focus":"Confirma el siguiente paso.","question":"","objection":"","warning":"","critical":false,"say":""})
    };
    Json(json!({"choices":[{"message":{"content":result.to_string()}}]}))
}

#[tokio::test]
async fn native_call_survives_restart_and_keeps_review_evidence() {
    let count = Arc::new(AtomicUsize::new(0));
    let fixtures=Router::new()
        .route("/health",get(||async{Json(json!({"status":"ok"}))}))
        .route("/",get(||async{"ok"}))
        .route("/api/tags",get(||async{Json(json!({"models":[]}))}))
        .route("/v1/chat/completions",post(completion))
        .route("/transcribe",post(|State(count):State<Arc<AtomicUsize>>|async move {
            count.fetch_add(1,Ordering::SeqCst);
            Json(json!({"transcript_segments":[{"start":0,"end":2.5,"text":"Pablo confirmó el alcance","speaker":null}]}))
        })).with_state(count.clone());
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = format!("http://{}", socket.local_addr().unwrap());
    let mock = tokio::spawn(async {
        axum::serve(socket, fixtures).await.unwrap();
    });
    let data = tempfile::tempdir().unwrap();
    let (mut app, base) = run_app(data.path(), &provider).await;
    let http = Client::new();
    let state = send(&http, &base, Method::GET, "/state", Value::Null, 200).await;
    let id = state["callId"].as_str().unwrap().to_owned();
    let mut stream = http.get(format!("{base}/events")).send().await.unwrap();
    send(
        &http,
        &base,
        Method::POST,
        "/brain",
        json!({"brain":"ollama","autoAdvice":false,"autoMemory":false}),
        200,
    )
    .await;
    send(
        &http,
        &base,
        Method::POST,
        "/client",
        json!({"key":"Pablo"}),
        200,
    )
    .await;
    send(
        &http,
        &base,
        Method::POST,
        "/label-client",
        json!({"name":"Pablo"}),
        200,
    )
    .await;
    send(&http,&base,Method::POST,"/meeting-review/current/agenda",json!({"client":"Pablo","purpose":"seguimiento","context":"Alcance","objectives":[{"id":"o1","text":"Confirmar alcance"}]}),200).await;
    send(
        &http,
        &base,
        Method::POST,
        "/meeting-review/current/workflow",
        json!({"phase":"live","running":true,"progress":{"o1":"partial"}}),
        200,
    )
    .await;
    let chunk = json!({"id":"test-1","callId":id,"audio":"Zml4dHVyZQ==","speaker":"cliente","chunkStartMs":chrono::Utc::now().timestamp_millis()});
    for _ in 0..2 {
        send(
            &http,
            &base,
            Method::POST,
            "/transcribe-chunk",
            chunk.clone(),
            204,
        )
        .await;
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let mut seen = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !seen.contains("Pablo confirmó el alcance") {
            seen.push_str(&String::from_utf8_lossy(
                &stream.chunk().await.unwrap().unwrap(),
            ));
        }
    })
    .await
    .unwrap();
    send(
        &http,
        &base,
        Method::POST,
        "/capture-gap",
        json!({"id":"gap","callId":id,"channel":"cliente","startMs":7,"endMs":8,"reason":"pausa"}),
        204,
    )
    .await;
    send(
        &http,
        &base,
        Method::POST,
        "/ask",
        json!({"question":"¿Y ahora?"}),
        202,
    )
    .await;
    send(
        &http,
        &base,
        Method::POST,
        "/deep-analysis",
        Value::Null,
        202,
    )
    .await;
    send(
        &http,
        &base,
        Method::POST,
        "/meeting-review/current/workflow",
        json!({"phase":"review","running":false,"progress":{"o1":"done"}}),
        200,
    )
    .await;
    let review = send(
        &http,
        &base,
        Method::POST,
        "/meeting-review/current/reviews",
        Value::Null,
        202,
    )
    .await;
    let mut completed = false;
    for _ in 0..80 {
        let report = open_review(&http, &base).await;
        let live = send(&http, &base, Method::GET, "/state", Value::Null, 200).await;
        if report["reviews"][0]["status"] == "completed"
            && live["support"]["focus"] == "Confirma el siguiente paso."
            && live["memory"]["summary"] == "Pablo confirmó el alcance"
        {
            assert_eq!(
                report["reviews"][0]["report"]["objectiveResults"][0]["evidence"][0]["speaker"],
                "Pablo"
            );
            completed = true;
            break;
        }
        sleep(Duration::from_millis(25)).await;
    }
    assert!(completed, "consejo, memoria o revisión no se completaron");
    let cached = send(
        &http,
        &base,
        Method::POST,
        "/meeting-review/current/reviews",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(cached["id"], review["id"]);
    drop(stream);
    app.kill().await.unwrap();
    let (mut app, base) = run_app(data.path(), &provider).await;
    assert_eq!(
        open_review(&http, &base).await["reviews"][0]["status"],
        "completed"
    );
    send(&http, &base, Method::POST, "/reset", Value::Null, 200).await;
    let fresh = send(&http, &base, Method::GET, "/state", Value::Null, 200).await;
    assert_ne!(fresh["callId"], id);
    send(&http, &base, Method::POST, "/transcribe-chunk", chunk, 409).await;
    let history = send(
        &http,
        &base,
        Method::GET,
        "/meeting-review/history",
        Value::Null,
        200,
    )
    .await;
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["callId"] == id)
    );
    send(
        &http,
        &base,
        Method::DELETE,
        &format!("/meeting-review/{id}"),
        json!({}),
        200,
    )
    .await;
    assert!(
        send(
            &http,
            &base,
            Method::GET,
            "/meeting-review/history",
            Value::Null,
            200
        )
        .await
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["callId"] != id)
    );
    app.kill().await.unwrap();
    mock.abort();
}
