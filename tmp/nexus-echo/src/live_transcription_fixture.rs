use super::*;
use crate::{gpui_interaction_tests::fixture_demo, meeting_ui::Stage, supervisor::CaptureClient};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use std::{fs, path::PathBuf, time::Instant};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let center = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"))
        .center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
}

fn wait_for(
    cx: &mut VisualTestContext,
    view: &Entity<Demo>,
    description: &str,
    mut ready: impl FnMut(&Demo) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        let (matched, phase, message) = cx.update(|_, app| {
            view.update(app, |demo, cx| {
                while let Ok(event) = demo.capture.events.try_recv() {
                    demo.update_capture(event, cx);
                }
                (
                    ready(demo),
                    demo.live_transcription.phase,
                    demo.live_transcription.message.clone(),
                )
            })
        });
        if matched {
            cx.run_until_parked();
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waiting for {description}: {phase:?} · {message}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires the isolated backend and synthetic capture test processes"]
fn synthetic_live_meeting_uses_the_worker_and_server() {
    let fixture =
        PathBuf::from(std::env::var_os("GPUI_UI_BACKEND_FIXTURE_DIR").expect("fixture dir"));
    let worker = PathBuf::from(
        std::env::var_os("GPUI_CAPTURE_WORKER_FIXTURE").expect("synthetic worker executable"),
    );
    assert!(fixture.is_absolute() && worker.is_absolute() && worker.is_file());
    let ready: Value =
        serde_json::from_slice(&fs::read(fixture.join("ready.json")).unwrap()).unwrap();
    let port = u16::try_from(ready["port"].as_u64().unwrap()).unwrap();
    let call = ready["callId"].as_str().unwrap();
    let review = format!("/meeting-review/{call}");
    let stats = || request(port, "GET", "/fixture/native-requests", None).unwrap();
    let readiness = request(port, "GET", "/native-transcription/status", None).unwrap();
    assert_eq!(readiness["provider"], "openai");
    assert_eq!(readiness["mode"], "realtime");
    assert_eq!(readiness["available"], true);
    assert_eq!(readiness["hasOpenAiKey"], true);
    let snapshot = request(port, "GET", &review, None).unwrap();
    assert_eq!(snapshot["callId"], call);
    assert_eq!(snapshot["transcriptVersion"], 0);
    assert_eq!(snapshot["agenda"]["objectives"][0]["id"], "fixture-hito");

    let mut app = TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| {
        let mut demo = fixture_demo(cx);
        demo.capture = CaptureClient::with_transcription_fixture(fixture.join("capture"), worker);
        demo.port = port;
        demo.server_online = true;
        demo.accept_meeting_snapshot(snapshot);
        demo.meeting_ui.set_stage(Stage::Live);
        demo.live_transcription.update_readiness(Some(readiness));
        demo
    });
    cx.simulate_resize(size(px(1050.), px(850.)));
    assert!(cx.debug_bounds("transcription-start").is_none());
    assert_eq!(stats()["start"], 0);
    cx.update(|_, app| {
        view.update(app, |demo, cx| {
            demo.live_transcription.available = true;
            cx.notify();
        })
    });

    click(cx, "transcription-select-app");
    wait_for(cx, &view, "fuente sintética", |demo| {
        demo.live_transcription.sources.len() == 1
    });
    click(cx, "transcription-app");
    cx.update(|_, app| {
        assert_eq!(
            view.read(app)
                .live_transcription
                .source
                .as_ref()
                .unwrap()
                .pid,
            1
        )
    });
    assert_eq!(
        stats()["start"],
        0,
        "selecting a source does not consent to transcription"
    );

    click(cx, "transcription-consent");
    click(cx, "transcription-start");
    wait_for(
        cx,
        &view,
        "cuatro intervenciones en ambos canales",
        |demo| {
            demo.live_transcription.phase == Phase::Active
                && demo.live_transcription.mic.turns == 2
                && demo.live_transcription.participants.turns == 2
                && demo.meeting_review["transcriptVersion"] == 4
        },
    );
    assert_eq!(stats()["acceptedStart"], 2);
    assert_eq!(stats()["acceptedChunk"], 4);
    assert_eq!(stats()["stop"], 0);
    cx.update(|_, app| assert!(view.read(app).live_transcription.mic.gaps));

    click(cx, "meeting-progress-control");
    click(cx, "meeting-progress-partial");
    wait_for(cx, &view, "hito en conversación", |demo| {
        demo.meeting_review["workflow"]["progress"]["fixture-hito"] == "partial"
            && !demo.meeting_ui.progress_pending
    });
    cx.simulate_resize(size(px(420.), px(400.)));
    cx.update(|window, app| window.draw(app).clear(app));
    let stop = cx.debug_bounds("transcription-stop").expect("compact stop");
    assert!(
        stop.right() <= px(420.) && stop.bottom() <= px(400.),
        "compact stop bounds: {stop:?}"
    );
    click(cx, "transcription-stop");
    wait_for(cx, &view, "cierre confirmado por worker", |demo| {
        demo.live_transcription.phase == Phase::Idle
            && demo.live_transcription.message == "Transcripción detenida."
    });
    assert!(cx.debug_bounds("transcription-stop").is_none());
    cx.update(|_, app| {
        let demo = view.read(app);
        assert_eq!(
            demo.live_transcription.mic.label(),
            "Detenido · 2 intervenciones transcritas"
        );
        assert_eq!(
            demo.live_transcription.participants.label(),
            "Detenido · 2 intervenciones transcritas"
        );
    });

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        cx.run_until_parked();
        if stats()["acceptedStop"] == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing backend stop confirmations"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let final_snapshot = request(port, "GET", &review, None).unwrap();
    assert_eq!(final_snapshot["transcriptVersion"], 4);
    assert_eq!(final_snapshot["segments"].as_array().unwrap().len(), 4);
    assert_eq!(
        final_snapshot["workflow"]["progress"]["fixture-hito"],
        "partial"
    );
    fs::write(
        fixture.join("finish"),
        "GPUI completed and checked both channels\n",
    )
    .unwrap();
}

