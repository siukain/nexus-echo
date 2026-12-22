//! Opt-in integration fixture. Only the provider and PCM sources are simulated.
use super::*;
use pilot::reviews::ReviewCallbacks;
use std::path::Path;
use tokio::time::{Instant, sleep};

const NEED: &str = "Necesitamos entregar antes de enero.";
const AGREEMENT: &str = "Confirmo que entregaré el informe el 15 de diciembre.";
const GOALS: [&str; 5] = [
    "Alcance",
    "Presupuesto",
    "Aprobación",
    "Plazo",
    "Seguimiento",
];

async fn gate(dir: &Path, name: &str) {
    while !dir.join(name).exists() {
        sleep(Duration::from_millis(40)).await;
    }
}

async fn provider(tcp: tokio::net::TcpStream, offline: Arc<AtomicBool>) {
    let mut ws =
        tokio_tungstenite::accept_hdr_async(tcp, |req: &server::Request, res: server::Response| {
            assert_eq!(req.headers()["authorization"], format!("Bearer {TEST_KEY}"));
            Ok(res)
        })
        .await
        .unwrap();
    let update = read_event(&mut ws).await;
    assert_eq!(update["type"], "session.update");
    assert_eq!(update["session"]["type"], "transcription");
    assert_eq!(update["session"]["audio"]["input"]["format"]["rate"], 24000);
    if offline.load(Ordering::SeqCst) {
        return;
    }
    write_event(
        &mut ws,
        json!({"type":"session.updated","session":update["session"]}),
    )
    .await;
    while let Some(Ok(Message::Text(frame))) = ws.next().await {
        let append: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(append["type"], "input_audio_buffer.append");
        let pcm = base64::engine::general_purpose::STANDARD
            .decode(append["audio"].as_str().unwrap())
            .unwrap();
        assert_eq!(pcm.len(), MIN_PCM_BYTES);
        assert_eq!(
            read_event(&mut ws).await["type"],
            "input_audio_buffer.commit"
        );
        if offline.load(Ordering::SeqCst) {
            return;
        }
        let code = i16::from_le_bytes([pcm[0], pcm[1]]);
        let text = match code {
            1 => "¿Revisamos el alcance del piloto?".to_owned(),
            2 => NEED.into(),
            3 => "¿Quién aprueba el presupuesto?".to_owned(),
            4 => "Lo aprueba compras.".into(),
            5 => "¿Confirmas la entrega del informe?".to_owned(),
            6 => AGREEMENT.into(),
            7 => panic!("An ambiguous turn was replayed"),
            _ => format!("Seguimiento sintético {code}"),
        };
        let item = format!("turn-{code}");
        write_event(
            &mut ws,
            json!({"type":"input_audio_buffer.committed","item_id":item}),
        )
        .await;
        write_event(&mut ws,json!({"type":"conversation.item.input_audio_transcription.completed","item_id":item,"transcript":text})).await;
    }
}

struct Channel {
    tx: transcription_fanout::Sender,
    task: tokio::task::JoinHandle<(Result<(), &'static str>, Vec<Value>)>,
    origin: Instant,
}
impl Channel {
    async fn open(server: &FixtureServer, id: &str, channel: &'static str) -> Self {
        let port = server.state.port;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let (status, session) = post(
            &http,
            &format!("http://localhost:{port}"),
            "start",
            json!({"callId":id,"channel":channel,"consent":true,"provider":"openai"}),
        )
        .await;
        assert_eq!(status, 200, "{session}");
        let mut config = transcription_sender::Config {
            port,
            call_id: id.into(),
            token: session["token"].as_str().unwrap().into(),
        };
        let (tx, rx) = transcription_fanout::channel();
        let task = tokio::task::spawn_blocking(move || {
            let mut events = vec![];
            let result = transcription_sender::run(
                rx,
                &mut config,
                channel,
                &AtomicBool::new(false),
                |event| events.push(event),
            );
            transcription_sender::close(&config).unwrap();
            (result, events)
        });
        Self {
            tx,
            task,
            origin: Instant::now(),
        }
    }
    fn say(&self, code: i16) {
        let bytes = (code as f32 / 32767.).to_le_bytes().repeat(4800);
        assert!(
            self.tx
                .offer(
                    &bytes,
                    1 + self.origin.elapsed().as_nanos() as u64 / 100,
                    false
                )
                .unwrap()
        );
    }
    async fn finish(self, outage: bool) -> Vec<Value> {
        drop(self.tx);
        let (result, events) = self.task.await.unwrap();
        if outage {
            assert!(result.unwrap_err().contains("manualmente"));
            let retries: Vec<_> = events
                .iter()
                .filter_map(|e| e["after_seconds"].as_u64())
                .collect();
            assert_eq!(retries, [1, 2, 4, 8]);
            assert!(
                events
                    .iter()
                    .any(|e| e["reason"] == "provider_unavailable" && e["uncertain"] == true)
            );
        } else {
            result.unwrap();
        }
        events
    }
}

fn simulated_review(prompt: &str) -> String {
    let input: Value = serde_json::from_str(prompt).unwrap();
    let segments = input["segments"].as_array().unwrap();
    let accepted = segments.iter().find(|s| s["text"] == AGREEMENT).unwrap();
    let evidence = json!([{"segmentId":accepted["id"],"speaker":accepted["speaker"],"quote":accepted["text"]}]);
    let results:Vec<_>=GOALS.iter().map(|goal|{
        let covered=*goal=="Plazo";
        json!({"objectiveId":goal,"status":if covered{"cumplido"}else{"no_evaluable"},
               "rationale":"Revisión sintética","evidence":if covered{evidence.clone()}else{json!([])},
               "uncertainties":[],"nextQuestion":"¿Cuál es el siguiente paso?"})
    }).collect();
    json!({"summary":"Entrega del informe","coverage":"Parcial","objectiveResults":results,
           "strengths":[],"improvements":[],"unknowns":["Presupuesto"],"spokenSummary":"Validar entrega",
           "commitments":[{"action":"Entregar el informe","owner":null,"date":"15 de diciembre","evidence":evidence}]}).to_string()
}

#[tokio::test]
#[ignore = "requires scripts/test-meeting-full.mjs and synthetic Windows capture"]
async fn meeting_full_synthetic() {
    let dir = std::path::PathBuf::from(std::env::var_os("NEXUS_MEETING_TEST").unwrap());
    assert!(dir.is_absolute() && dir.read_dir().unwrap().next().is_none());
    timeout(Duration::from_secs(800), scenario(dir))
        .await
        .unwrap();
}

async fn scenario(dir: std::path::PathBuf) {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let calls = crate::calls::Calls::from_paths(root, root.join("data"), "realtime").unwrap();
    let id = calls.id();
    let store = &calls.reviews.store;
    let goals: Vec<_> = GOALS
        .iter()
        .map(|g| json!({"id":g,"text":g,"priority":2}))
        .collect();
    store
        .save_agenda(
            &id,
            &json!({"client":"Ejemplo","purpose":"seguimiento","objectives":goals}),
        )
        .unwrap();
    let mut workflow = json!({"phase":"live","running":true,"progress":{"Alcance":"done","Presupuesto":"done","Aprobación":"done","Plazo":"pending","Seguimiento":"pending"},"manualLocks":{}});
    store.workflow(&id, &workflow).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = start_http(
        calls.clone(),
        format!("ws://{}", listener.local_addr().unwrap()),
    )
    .await;
    let offline = Arc::new(AtomicBool::new(false));
    let flag = offline.clone();
    let service = tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            tokio::spawn(provider(tcp, flag.clone()));
        }
    });
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let base = format!("http://localhost:{}", server.state.port);
    assert_eq!(
        post(
            &http,
            &base,
            "start",
            json!({"callId":id,"channel":"yo","provider":"openai","consent":false})
        )
        .await
        .0,
        400
    );
    assert!(server.state.native_ingest.active.lock().unwrap().is_empty());
    write_fixture_json(&dir.join("ready.tmp"), &json!({"callId":id}));
    std::fs::rename(dir.join("ready.tmp"), dir.join("ready.json")).unwrap();
    gate(&dir, "live").await;
    let mic = Channel::open(&server, &id, "yo").await;
    let remote = Channel::open(&server, &id, "cliente").await;
    mic.say(1);
    remote.say(2);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(
        store.load(&id).unwrap()["segments"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let lost = now_ms();
    offline.store(true, Ordering::SeqCst);
    mic.say(7);
    remote.say(7);
    let (a, b) = tokio::join!(mic.finish(true), remote.finish(true));
    assert!(now_ms() - lost >= 15000);
    sleep(Duration::from_millis(
        30000u64.saturating_sub(now_ms() - lost),
    ))
    .await;
    offline.store(false, Ordering::SeqCst);
    let restored = now_ms();
    for channel in ["yo", "cliente"] {
        store.capture_gap(&id,&json!({"id":format!("outage-{channel}"),"channel":channel,"reason":"Corte sintético observado","startMs":lost,"endMs":restored})).unwrap();
    }
    let mic = Channel::open(&server, &id, "yo").await;
    let remote = Channel::open(&server, &id, "cliente").await;
    mic.say(3);
    remote.say(4);
    gate(&dir, "pause").await;
    mic.finish(false).await;
    remote.finish(false).await;
    workflow["running"] = json!(false);
    let paused = store.workflow(&id, &workflow).unwrap();
    assert_eq!(paused["segments"].as_array().unwrap().len(), 4);
    assert!(server.state.native_ingest.active.lock().unwrap().is_empty());
    std::fs::write(dir.join("paused"), "ok").unwrap();
    gate(&dir, "resume").await;
    assert_eq!(
        store.load(&id).unwrap()["transcriptVersion"],
        paused["transcriptVersion"]
    );
    workflow["running"] = json!(true);
    store.workflow(&id, &workflow).unwrap();
    let mic = Channel::open(&server, &id, "yo").await;
    let remote = Channel::open(&server, &id, "cliente").await;
    mic.say(5);
    remote.say(6);
    sleep(Duration::from_millis(600)).await;
    let snapshot = store.load(&id).unwrap();
    let marker = snapshot["segments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["text"] == AGREEMENT)
        .unwrap();
    write_fixture_json(&dir.join("marker.tmp"), marker);
    std::fs::rename(dir.join("marker.tmp"), dir.join("marker.json")).unwrap();
    workflow["progress"]["Plazo"] = json!("done");
    store.workflow(&id, &workflow).unwrap();
    workflow["progress"]["Plazo"] = json!("partial");
    workflow["manualLocks"]["Plazo"] = json!(true);
    store.workflow(&id, &workflow).unwrap();
    let mut count = 6;
    while timeout(Duration::from_secs(30), gate(&dir, "finish"))
        .await
        .is_err()
    {
        count += 1;
        if count % 2 == 0 {
            remote.say(count + 10)
        } else {
            mic.say(count + 10)
        }
    }
    mic.finish(false).await;
    remote.finish(false).await;
    assert!(server.state.native_ingest.active.lock().unwrap().is_empty());
    workflow["phase"] = json!("review");
    workflow["running"] = json!(false);
    workflow["elapsedMs"] =
        serde_json::from_slice(&std::fs::read(dir.join("finish")).unwrap()).unwrap();
    let state = store.workflow(&id, &workflow).unwrap();
    let segments = state["segments"].as_array().unwrap();
    assert_eq!(segments.len(), count as usize);
    assert_eq!(
        segments
            .iter()
            .map(|s| s["text"].as_str().unwrap())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        segments.len()
    );
    let callbacks = ReviewCallbacks {
        provider: "OpenAI simulado".into(),
        emit: Arc::new(|_| {}),
        delete_call: None,
        agenda_changed: None,
        evaluate: Arc::new(|prompt, _, _| Box::pin(async move { Ok(simulated_review(&prompt)) })),
    };
    let (status, job) = calls.reviews.handle(
        "POST",
        "/meeting-review/current/reviews",
        &id,
        json!({}),
        callbacks,
    );
    assert_eq!(status, 202, "{job}");
    let review = timeout(Duration::from_secs(5), async {
        loop {
            let current = store.load(&id).unwrap();
            let review = &current["reviews"][0];
            if review["status"] != "running" {
                break review.clone();
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(review["status"], "completed", "{review}");
    let final_state = store
        .apply_report_progress(&id, review["id"].as_str().unwrap())
        .unwrap();
    assert_eq!(final_state["workflow"]["progress"]["Plazo"], "partial");
    assert_eq!(final_state["captureGaps"].as_array().unwrap().len(), 2);
    assert_eq!(
        final_state["reviews"][0]["report"]["commitments"][0]["evidence"][0]["segmentId"],
        marker["id"]
    );
    write_fixture_json(&dir.join("review.json"), &final_state);
    write_fixture_json(
        &dir.join("network.json"),
        &json!({"lost":lost,"restored":restored,"yo":a,"cliente":b}),
    );
    service.abort();
}
