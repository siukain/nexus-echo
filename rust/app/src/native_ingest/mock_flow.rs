use super::*;
use axum::{Router, routing::any};
use futures_util::{SinkExt, StreamExt};
use std::{net::SocketAddr, time::Duration};
use tokio::{net::TcpListener, sync::oneshot, time::timeout};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest, handshake::server},
};

// Compile the pilot sender only in this cross-component test.
#[path = "../../../../tmp/nexus-echo/src/capture/transcription_fanout.rs"]
mod transcription_fanout;
#[path = "../../../../tmp/nexus-echo/src/capture/transcription_sender.rs"]
mod transcription_sender;
const TEST_KEY: &str = "fixture-realtime-key";

async fn read_event<S>(ws: &mut WebSocketStream<S>) -> Value
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let text = ws.next().await.unwrap().unwrap().into_text().unwrap();
    serde_json::from_str(&text).unwrap()
}

async fn write_event<S>(ws: &mut WebSocketStream<S>, event: Value)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    ws.send(Message::Text(event.to_string().into()))
        .await
        .unwrap();
}

async fn mock_realtime(
    tcp: tokio::net::TcpStream,
    sample: u8,
    label: &'static str,
    held_turn: Option<oneshot::Sender<()>>,
) {
    let mut ws = tokio_tungstenite::accept_hdr_async(
        tcp,
        |request: &server::Request, response: server::Response| {
            assert!(request.headers()["authorization"] == format!("Bearer {TEST_KEY}"));
            Ok(response)
        },
    )
    .await
    .unwrap();
    let update = read_event(&mut ws).await;
    assert_eq!(update["type"], "session.update");
    assert_eq!(update["session"]["type"], "transcription");
    assert_eq!(
        update["session"]["audio"]["input"]["format"]["rate"],
        24_000
    );
    write_event(
        &mut ws,
        json!({"type":"session.updated","session":update["session"]}),
    )
    .await;

    let mut held_turn = held_turn;
    for sequence in 0..2 {
        let append = read_event(&mut ws).await;
        assert_eq!(append["type"], "input_audio_buffer.append");
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(append["audio"].as_str().unwrap())
                .unwrap(),
            vec![sample; MIN_PCM_BYTES],
        );
        assert_eq!(
            read_event(&mut ws).await["type"],
            "input_audio_buffer.commit"
        );
        if sequence == 1
            && let Some(notice) = held_turn.take()
        {
            notice.send(()).unwrap();
            // The HTTP stop must release the provider socket, even while it owes a final item.
            assert!(matches!(
                ws.next().await,
                None | Some(Err(_)) | Some(Ok(Message::Close(_)))
            ));
            return;
        }
        let item = format!("{label}:{sequence}");
        write_event(
            &mut ws,
            json!({
                "type":"input_audio_buffer.committed","item_id":item,
            }),
        )
        .await;
        write_event(
            &mut ws,
            json!({
                "type":"conversation.item.input_audio_transcription.completed",
                "item_id":item,"transcript":format!("texto sintético {item}"),
            }),
        )
        .await;
    }
    assert!(matches!(
        ws.next().await,
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
}

async fn post(http: &reqwest::Client, base: &str, path: &str, body: Value) -> (u16, Value) {
    let response = http
        .post(format!("{base}/native-transcription/{path}"))
        .header("Origin", base)
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status().as_u16();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let text = response.text().await.unwrap();
    assert!(
        !text.contains(TEST_KEY),
        "credential escaped into HTTP response"
    );
    (status, serde_json::from_str(&text).unwrap())
}

#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeRequests {
    start: u64,
    accepted_start: u64,
    chunk: u64,
    accepted_chunk: u64,
    stop: u64,
    accepted_stop: u64,
}

impl NativeRequests {
    fn record(&mut self, path: &str, accepted: bool) {
        let count = match (path, accepted) {
            ("/native-transcription/start", false) => &mut self.start,
            ("/native-transcription/start", true) => &mut self.accepted_start,
            ("/native-transcription/chunk", false) => &mut self.chunk,
            ("/native-transcription/chunk", true) => &mut self.accepted_chunk,
            ("/native-transcription/stop", false) => &mut self.stop,
            ("/native-transcription/stop", true) => &mut self.accepted_stop,
            _ => return,
        };
        *count += 1;
    }
}

struct FixtureServer {
    state: Server,
    requests: Arc<Mutex<NativeRequests>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn start_http(calls: Arc<crate::calls::Calls>, provider_url: String) -> FixtureServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Server {
        port,
        calls,
        realtime: Arc::default(),
        native_ingest: Arc::default(),
        scheme: "http",
    };
    let requests = Arc::new(Mutex::new(NativeRequests::default()));
    let counted = requests.clone();
    let counters = requests.clone();
    let app = Router::new()
        .route(
            "/fixture/native-requests",
            axum::routing::get(move || async move { Json(counters.lock().unwrap().clone()) }),
        )
        .route(
            "/application-audio",
            axum::routing::get(|| async {
                Json(json!({"sources":[{"pid":1,"started":1,"name":"Audio sintético"}]}))
            }),
        )
        .route(
            "/brain",
            axum::routing::get(|| async { Json(json!({"current":"openai","providers":[]})) }),
        )
        .route("/events", axum::routing::get(crate::calls::route))
        .route("/state", axum::routing::get(crate::calls::route))
        .route("/context", axum::routing::get(crate::calls::route))
        .route("/mode", axum::routing::get(crate::calls::route))
        .route(
            "/meeting-review/{*path}",
            axum::routing::get(crate::calls::route).post(
                |state: State<Server>, req: Request| async move {
                    if req.uri().path().ends_with("/workflow")
                        || req.uri().path().ends_with("/agenda")
                    {
                        crate::calls::route(state, req).await
                    } else {
                        StatusCode::METHOD_NOT_ALLOWED.into_response()
                    }
                },
            ),
        )
        .route(
            "/native-transcription/{*path}",
            any(move |State(server): State<Server>, req: Request| {
                let url = provider_url.clone();
                let counted = counted.clone();
                async move {
                    let path = req.uri().path().to_owned();
                    let post = req.method() == Method::POST;
                    if post {
                        counted.lock().unwrap().record(&path, false);
                    }
                    let response = route_with_provider(
                        server,
                        req,
                        || Some(TEST_KEY.to_owned()),
                        move |key, session| async move {
                            let mut request = url.into_client_request().unwrap();
                            request
                                .headers_mut()
                                .insert("Authorization", format!("Bearer {key}").parse().unwrap());
                            let (socket, _) =
                                tokio_tungstenite::connect_async(request).await.unwrap();
                            Session::configure(socket, session).await
                        },
                    )
                    .await;
                    if post && response.status().is_success() {
                        counted.lock().unwrap().record(&path, true);
                    }
                    response
                }
            }),
        )
        .with_state(state.clone());
    let http_task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    FixtureServer {
        state,
        requests,
        task: http_task,
    }
}

#[tokio::test]
async fn native_http_websocket_runs_two_channels_and_cancels_one_in_flight() {
    timeout(Duration::from_secs(12), async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let calls = crate::calls::Calls::from_paths(root, root.join("data"), "realtime").unwrap();
        let id = calls.id();

        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_url = format!("ws://{}", provider.local_addr().unwrap());
        let (awaiting_final, provider_committed) = oneshot::channel();
        let provider_task = tokio::spawn(async move {
            let (mic, _) = provider.accept().await.unwrap();
            let mic = tokio::spawn(mock_realtime(mic, 0, "mic", None));
            let (other, _) = provider.accept().await.unwrap();
            mock_realtime(other, 1, "participants", Some(awaiting_final)).await;
            mic.await.unwrap();
        });

        let server = start_http(calls.clone(), provider_url).await;
        let port = server.state.port;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://localhost:{port}");
        let start = |channel| json!({"callId":id,"channel":channel,"consent":true,"provider":"openai"});
        let mut refused = start("yo");
        refused["provider"] = "ollama".into();
        assert_eq!(post(&http, &base, "start", refused).await.0, 400);
        let (status, mic) = post(&http, &base, "start", start("yo")).await;
        assert_eq!(status, 200);
        assert_eq!(mic["channel"], "yo");
        let (status, other) = post(&http, &base, "start", start("cliente")).await;
        assert_eq!(status, 200);
        assert_eq!(other["channel"], "cliente");
        assert_ne!(mic["token"], other["token"]);

        let chunk = |session: &Value, sample: u8, sequence: u64, start: u64| json!({
            "callId":id,"token":session["token"],"sequence":sequence,
            "captureStart":start,"captureEnd":start+100,
            "audio":base64::engine::general_purpose::STANDARD.encode(vec![sample; MIN_PCM_BYTES]),
        });
        let mic_first = chunk(&mic, 0, 0, 100);
        let (a, b) = tokio::join!(
            post(&http, &base, "chunk", mic_first.clone()),
            post(&http, &base, "chunk", chunk(&other, 1, 0, 100)),
        );
        assert_eq!(a, (200, json!({"accepted":true,"hasText":true})));
        assert_eq!(b, a);
        assert_eq!(post(&http, &base, "chunk", mic_first).await, (200, json!({"duplicate":true})));

        let in_flight = chunk(&other, 1, 1, 200);
        let pending = {
            let http = http.clone();
            let base = base.clone();
            tokio::spawn(async move { post(&http, &base, "chunk", in_flight).await })
        };
        provider_committed.await.unwrap();
        assert_eq!(post(&http, &base, "stop", json!({"callId":"different","token":other["token"]})).await.0, 409);
        assert_eq!(post(&http, &base, "stop", json!({"callId":id,"token":other["token"]})).await, (200, json!({"stopped":true})));
        assert_eq!(pending.await.unwrap().0, 409);
        assert_eq!(post(&http, &base, "chunk", chunk(&other, 1, 1, 200)).await.0, 409);
        assert_eq!(post(&http, &base, "chunk", chunk(&mic, 0, 1, 200)).await.0, 200);
        assert_eq!(post(&http, &base, "stop", json!({"callId":id,"token":mic["token"]})).await.0, 200);

        let state = calls.reviews.store.load(&id).unwrap();
        let segments = state["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 3);
        assert!(segments.iter().any(|segment| segment["speaker"] == "yo"
            && segment["text"] == "texto sintético mic:1"));
        assert!(segments.iter().any(|segment| segment["speaker"] == "Participantes (identidad no verificada)"
            && segment["text"] == "texto sintético participants:0"));
        assert!(!segments.iter().any(|segment| segment["text"] == "texto sintético participants:1"));
        provider_task.await.unwrap();
        drop(server);
    }).await.expect("Tiempo agotado en el recorrido HTTP y WebSocket local");
}

#[tokio::test]
async fn capture_sender_reaches_native_http_and_realtime_provider() {
    timeout(Duration::from_secs(12), async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let calls = crate::calls::Calls::from_paths(root, root.join("data"), "realtime").unwrap();
        let id = calls.id();
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_url = format!("ws://{}", provider.local_addr().unwrap());
        let provider_task = tokio::spawn(async move {
            let (socket, _) = provider.accept().await.unwrap();
            mock_realtime(socket, 0, "sender", None).await;
        });
        let server = start_http(calls.clone(), provider_url).await;
        let port = server.state.port;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://localhost:{port}");
        let (status, session) = post(
            &http,
            &base,
            "start",
            json!({"callId":id,"channel":"yo","consent":true,"provider":"openai"}),
        )
        .await;
        assert_eq!(status, 200);

        let mut config = transcription_sender::Config {
            port,
            call_id: id.clone(),
            token: session["token"].as_str().unwrap().into(),
        };
        let (tx, rx) = transcription_fanout::channel();
        let frame = [0; 19_200]; // 100 ms mono f32 at 48 kHz
        assert!(tx.offer(&frame, 10_000_000, false).unwrap());
        assert!(tx.offer(&frame, 11_000_000, false).unwrap());
        drop(tx);

        let events = tokio::task::spawn_blocking(move || {
            let mut events = Vec::new();
            transcription_sender::run(rx, &mut config, "yo", &AtomicBool::new(false), |event| {
                events.push(event)
            })
            .unwrap();
            transcription_sender::close(&config).unwrap();
            events
        })
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![json!({"event":"transcription_chunk","hasText":true}); 2]
        );
        provider_task.await.unwrap();
        let state = calls.reviews.store.load(&id).unwrap();
        let segments = state["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0]["text"], "texto sintético sender:0");
        assert_eq!(segments[1]["text"], "texto sintético sender:1");
        assert_eq!(
            segments[1]["ts"].as_f64().unwrap() - segments[0]["ts"].as_f64().unwrap(),
            100.0
        );
        drop(server);
    })
    .await
    .expect(
        "Tiempo agotado en el recorrido emisor de captura, servidor HTTP y proveedor WebSocket",
    );
}

#[tokio::test]
#[ignore = "requires GPUI_CAPTURE_WORKER_FIXTURE from the pilot's test build"]
async fn synthetic_worker_reaches_native_http_and_realtime_provider() {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::process::Command;

    let worker = std::env::var_os("GPUI_CAPTURE_WORKER_FIXTURE")
        .expect("Indica la ruta absoluta del capture-worker compilado para pruebas");
    let worker = std::path::PathBuf::from(worker);
    assert!(
        worker.is_absolute() && worker.is_file(),
        "Falta el ejecutable de prueba del worker"
    );
    timeout(Duration::from_secs(20), async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let calls = crate::calls::Calls::from_paths(root, root.join("data"), "realtime").unwrap();
        let id = calls.id();
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_url = format!("ws://{}", provider.local_addr().unwrap());
        let provider_task = tokio::spawn(async move {
            let (mic, _) = provider.accept().await.unwrap();
            let mic = tokio::spawn(mock_realtime(mic, 0, "worker:yo", None));
            let (other, _) = provider.accept().await.unwrap();
            mock_realtime(other, 1, "worker:cliente", None).await;
            mic.await.unwrap();
        });
        let server = start_http(calls.clone(), provider_url).await;
        let port = server.state.port;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://localhost:{port}");
        let start = |channel| json!({"callId":id,"channel":channel,"consent":true,"provider":"openai"});
        let (status, mic) = post(&http, &base, "start", start("yo")).await;
        assert_eq!(status, 200);
        let (status, other) = post(&http, &base, "start", start("cliente")).await;
        assert_eq!(status, 200);

        let mut command = Command::new(worker);
        command.env_clear();
        // Winsock needs the Windows installation path even in an isolated child.
        #[cfg(windows)]
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", system_root);
        }
        let mut child = command
            .args(["--exact", "capture::transcription_session::tests::synthetic_worker_process", "--ignored", "--nocapture"])
            .env("GPUI_SYNTHETIC_WORKER", "1")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let command = json!({
            "command":"start_transcription","version":1,"request_id":"fixture-start",
            "port":port,"callId":id,"tokenYo":mic["token"],
            "participant":{"pid":1,"started":1,"tokenCliente":other["token"]},
        });
        stdin.write_all(format!("{command}\n").as_bytes()).await.unwrap();
        let mut trace = Vec::new();
        let mut counts = HashMap::new();
        let mut started = HashMap::new();
        let mut stopped = HashMap::new();
        let mut gaps = 0;
        while let Some(line) = lines.next_line().await.unwrap() {
            // libtest may prefix the first line with its own test status.
            assert!(
                !line.contains(TEST_KEY)
                    && !line.contains(mic["token"].as_str().unwrap())
                    && !line.contains(other["token"].as_str().unwrap()),
                "La salida del worker expuso credenciales del fixture",
            );
            let Some(offset) = line.find('{') else { continue };
            let Ok(event) = serde_json::from_str::<Value>(&line[offset..]) else { continue };
            assert_eq!(event["version"], 1);
            assert_eq!(event["callId"], id);
            assert_eq!(event["sequence"], trace.len() + 1);
            let channel = event["channel"].as_str().unwrap_or("").to_owned();
            match event["event"].as_str().unwrap() {
                "transcription_started" => {
                    assert_eq!(event["request_id"], "fixture-start");
                    *started.entry(channel).or_insert(0) += 1;
                }
                "transcription_chunk" => {
                    assert_eq!(event["request_id"], "fixture-start");
                    assert_eq!(event["hasText"], true);
                    *counts.entry(channel).or_insert(0) += 1;
                    if counts.get("yo") == Some(&2) && counts.get("cliente") == Some(&2) {
                        let command = json!({"command":"stop_transcription","version":1,"request_id":"fixture-stop","callId":id});
                        stdin.write_all(format!("{command}\n").as_bytes()).await.unwrap();
                    }
                }
                "transcription_gap" => {
                    assert_eq!(event["request_id"], "fixture-start");
                    assert_eq!(channel, "yo");
                    assert_eq!(counts.get("yo"), Some(&1));
                    assert_eq!(event["discontinuity"], true);
                    gaps += 1;
                }
                "transcription_stopped" => {
                    assert_eq!(event["request_id"], "fixture-stop");
                    assert!(event["message"].is_null());
                    if channel.is_empty() {
                        trace.push(event);
                        break;
                    }
                    *stopped.entry(channel).or_insert(0) += 1;
                }
                other => panic!("Evento inesperado del worker sintético: {other}; {event}"),
            }
            trace.push(event);
        }
        drop(stdin);
        let status = child.wait().await.unwrap();
        assert!(status.success());
        for channel in ["yo", "cliente"] {
            assert_eq!(started.get(channel), Some(&1));
            assert_eq!(counts.get(channel), Some(&2));
            assert_eq!(stopped.get(channel), Some(&1));
        }
        assert_eq!(gaps, 1);
        assert!(trace.last().is_some_and(|event| event["channel"].is_null()
            && event["event"] == "transcription_stopped"));
        provider_task.await.unwrap();
        let state = calls.reviews.store.load(&id).unwrap();
        let segments = state["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 4);
        for (tag, speaker) in [("yo", "yo"), ("cliente", "Participantes (identidad no verificada)")] {
            for sequence in 0..2 {
                let expected = format!("texto sintético worker:{tag}:{sequence}");
                assert!(segments.iter().any(|entry| entry["speaker"] == speaker && entry["text"] == expected));
            }
        }
        assert_eq!(state["transcriptVersion"], 4);
        if let Some(path) = std::env::var_os("GPUI_CAPTURE_WORKER_REVIEW_STATE") {
            let review = calls.review_route("GET", "/meeting-review/current", Value::Null).await;
            assert_eq!(review.status(), StatusCode::OK);
            let bytes = to_bytes(review.into_body(), 64 * 1024).await.unwrap();
            use std::io::Write;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .unwrap()
                .write_all(&bytes)
                .unwrap();
        }
        if let Some(path) = std::env::var_os("GPUI_CAPTURE_WORKER_NDJSON_TRACE") {
            use std::io::Write;
            let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(path).unwrap();
            for event in trace {
                writeln!(output, "{event}").unwrap();
            }
        }
        drop(server);
    }).await.expect("Tiempo agotado en el recorrido worker sintético, servidor HTTP y proveedor WebSocket");
}

fn write_fixture_json(path: &std::path::Path, data: &Value) {
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .unwrap();
    serde_json::to_writer_pretty(file, data).unwrap();
}

#[tokio::test]
#[ignore = "requires a Windows GPUI fixture client and a new GPUI_UI_BACKEND_FIXTURE_DIR"]
async fn external_ui_uses_isolated_native_backend() {
    let directory = std::path::PathBuf::from(
        std::env::var_os("GPUI_UI_BACKEND_FIXTURE_DIR")
            .expect("Indica un directorio absoluto nuevo"),
    );
    assert!(directory.is_absolute() && directory.is_dir());
    assert!(std::fs::read_dir(&directory).unwrap().next().is_none());
    timeout(Duration::from_secs(600), async {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let calls = crate::calls::Calls::from_paths(root, root.join("data"), "realtime").unwrap();
        let id = calls.id();
        calls
            .reviews
            .store
            .save_agenda(
                &id,
                &json!({
                    "client":"Reunión de prueba",
                    "purpose":"seguimiento",
                    "context":"Pauta sintética local",
                    "objectives":[{"id":"fixture-hito","text":"Confirmar el alcance","priority":2}],
                }),
            )
            .unwrap();
        calls
            .reviews
            .store
            .workflow(
                &id,
                &json!({
                    "phase":"live","running":false,"progress":{}
                }),
            )
            .unwrap();
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_url = format!("ws://{}", provider.local_addr().unwrap());
        let provider_task = tokio::spawn(async move {
            let (mic, _) = provider.accept().await.unwrap();
            let mic = tokio::spawn(mock_realtime(mic, 0, "ui:yo", None));
            let (other, _) = provider.accept().await.unwrap();
            mock_realtime(other, 1, "ui:cliente", None).await;
            mic.await.unwrap();
        });
        let server = start_http(calls.clone(), provider_url).await;
        let port = server.state.port;
        let ready = json!({"port":port,"baseUrl":format!("http://localhost:{port}"),"callId":id});
        write_fixture_json(&directory.join("ready.tmp"), &ready);
        std::fs::rename(directory.join("ready.tmp"), directory.join("ready.json")).unwrap();
        eprintln!(
            "Fixture Axum/WS listo en loopback; evidencia escrita en {}",
            directory.display()
        );

        while !directory.join("finish").is_file() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let requests = server.requests.lock().unwrap().clone();
        assert_eq!(requests.accepted_start, 2);
        assert_eq!(requests.accepted_chunk, 4);
        assert_eq!(requests.accepted_stop, 2);
        assert!(server.state.native_ingest.active.lock().unwrap().is_empty());
        timeout(Duration::from_secs(3), provider_task)
            .await
            .unwrap()
            .unwrap();

        let result = calls
            .review_route("GET", &format!("/meeting-review/{id}"), Value::Null)
            .await;
        assert_eq!(result.status(), StatusCode::OK);
        let bytes = to_bytes(result.into_body(), 64 * 1024).await.unwrap();
        let review: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(review["transcriptVersion"], 4);
        assert_eq!(review["workflow"]["progress"]["fixture-hito"], "partial");
        let segments = review["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 4);
        for (channel, speaker) in [
            ("yo", "yo"),
            ("cliente", "Participantes (identidad no verificada)"),
        ] {
            for sequence in 0..2 {
                let expected = format!("texto sintético ui:{channel}:{sequence}");
                assert!(
                    segments
                        .iter()
                        .any(|entry| entry["speaker"] == speaker && entry["text"] == expected)
                );
            }
        }
        write_fixture_json(&directory.join("meeting-review.json"), &review);
        write_fixture_json(
            &directory.join("result.json"),
            &json!({"passed":true,"http":requests}),
        );
    })
    .await
    .expect("Tiempo agotado esperando la prueba de UI y su confirmación de cierre");
}

#[tokio::test]
async fn cancel_start_is_idempotent_and_blocks_late_start() {
    let dir=tempfile::tempdir().unwrap();
    let calls=crate::calls::Calls::from_paths(dir.path(),dir.path().join("data"),"realtime").unwrap();
    let call=calls.id();
    let server=start_http(calls,"ws://127.0.0.1:9".into()).await;
    let base=format!("http://localhost:{}",server.state.port);
    let http=reqwest::Client::builder().no_proxy().build().unwrap();
    let request_id=uuid::Uuid::new_v4().to_string();
    let cancel=json!({"callId":call,"channel":"yo","requestId":request_id});
    assert_eq!(post(&http,&base,"cancel-start",cancel.clone()).await.0,200);
    assert_eq!(post(&http,&base,"cancel-start",cancel).await.0,200);
    let start=json!({"callId":call,"channel":"yo","requestId":request_id,"consent":true,"provider":"openai"});
    assert_eq!(post(&http,&base,"start",start).await.0,409);
    assert!(server.state.native_ingest.active.lock().unwrap().is_empty());
    server.task.abort();
}

#[path = "meeting_full.rs"]
mod meeting_full;
