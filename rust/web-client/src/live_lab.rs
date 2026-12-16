use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use js_sys::{Array, ArrayBuffer, Date, Object, Promise, Reflect};
use serde_json::{Map, Value, json};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, AbortSignal, AudioBuffer, AudioBufferSourceNode, AudioContext, Blob,
    BlobPropertyBag, Document, Element, Event, EventTarget, File, Headers, HtmlAnchorElement,
    HtmlButtonElement, HtmlInputElement, HtmlMediaElement, HtmlTextAreaElement, MediaStream,
    MediaStreamConstraints, MediaStreamTrack, MessageEvent, Performance, RequestInit, Response,
    RtcDataChannel, RtcDataChannelState, RtcIceGatheringState, RtcPeerConnection,
    RtcPeerConnectionState, RtcSdpType, RtcSessionDescriptionInit, RtcTrackEvent, Url, Window,
};

const STORAGE_KEY: &str = "copilot-live-last";
const CLOSE_EVENT: &str = r#"{"type":"session.close"}"#;

struct Controls {
    start: HtmlButtonElement,
    stop: HtmlButtonElement,
    export: HtmlButtonElement,
    text: HtmlTextAreaElement,
    agenda: HtmlInputElement,
    microphone: HtmlInputElement,
    fixture: HtmlInputElement,
    output: HtmlMediaElement,
    clock: Element,
    status: Element,
    metrics: Element,
    transcript: Element,
}

impl Controls {
    fn new(document: &Document, start: HtmlButtonElement) -> Result<Self, JsValue> {
        let el = |id| {
            document
                .get_element_by_id(id)
                .ok_or_else(|| error("Control de Live Lab ausente"))
        };
        Ok(Self {
            start,
            stop: el("stop")?.dyn_into()?,
            export: el("export")?.dyn_into()?,
            text: el("text")?.dyn_into()?,
            agenda: el("agenda")?.dyn_into()?,
            microphone: el("mic")?.dyn_into()?,
            fixture: el("fixture")?.dyn_into()?,
            output: el("output")?.dyn_into()?,
            clock: el("clock")?,
            status: el("status")?,
            metrics: el("metrics")?,
            transcript: el("transcript")?,
        })
    }
}

#[derive(Default)]
struct History {
    metrics: Map<String, Value>,
    events: Vec<Value>,
    input_at: Option<i64>,
}

struct Session {
    attempt: u64,
    started: f64,
    startup_abort: AbortController,
    submitted: bool,
    closing: bool,
    peer: Option<RtcPeerConnection>,
    channel: Option<RtcDataChannel>,
    stream: Option<MediaStream>,
    context: Option<AudioContext>,
    fixture: Option<AudioBufferSourceNode>,
    voice_context: Option<AudioContext>,
    deadline: Option<i32>,
    close_timer: Option<i32>,
    voice_timer: Option<i32>,
    clock_timer: Option<i32>,
}

impl Session {
    fn new(attempt: u64, started: f64) -> Result<Self, JsValue> {
        Ok(Self {
            attempt,
            started,
            startup_abort: AbortController::new()?,
            submitted: false,
            closing: false,
            peer: None,
            channel: None,
            stream: None,
            context: None,
            fixture: None,
            voice_context: None,
            deadline: None,
            close_timer: None,
            voice_timer: None,
            clock_timer: None,
        })
    }
}

struct Lab {
    window: Window,
    document: Document,
    perf: Performance,
    ui: Controls,
    attempts: Cell<u64>,
    session: RefCell<Option<Session>>,
    history: RefCell<History>,
}

impl Lab {
    fn status(&self, text: &str) {
        self.ui.status.set_text_content(Some(text));
    }

    fn valid(&self, attempt: u64) -> bool {
        self.session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.attempt == attempt)
    }

    fn elapsed(&self) -> i64 {
        self.session.borrow().as_ref().map_or(0, |session| {
            (self.perf.now() - session.started).round() as i64
        })
    }

    fn metric(&self, key: &str, value: Value) {
        self.history
            .borrow_mut()
            .metrics
            .insert(key.to_owned(), value);
    }

    fn mark(&self, key: &str) {
        let now = self.elapsed();
        let mut history = self.history.borrow_mut();
        if history.metrics.contains_key(key) {
            return;
        }
        history.metrics.insert(key.to_owned(), json!(now));
        if let Some(input_at) = history.input_at {
            history
                .metrics
                .insert(format!("{key}FromInputMs"), json!(now - input_at));
        }
    }

    fn save(&self) -> Value {
        let history = self.history.borrow();
        json!({"metrics": history.metrics, "events": history.events})
    }

    fn draw(&self) {
        let payload = self.save();
        if let Ok(pretty) = serde_json::to_string_pretty(&payload["metrics"]) {
            self.ui.metrics.set_text_content(Some(&pretty));
        }
        if let Some(storage) = self.window.local_storage().ok().flatten() {
            let _ = storage.set_item(STORAGE_KEY, &payload.to_string());
        }
    }

    fn restore(&self) {
        let Some(recording) = self
            .window
            .local_storage()
            .ok()
            .flatten()
            .and_then(|storage| storage.get_item(STORAGE_KEY).ok().flatten())
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
        else {
            return;
        };
        let (Some(metrics), Some(events)) = (
            recording["metrics"].as_object(),
            recording["events"].as_array(),
        ) else {
            return;
        };
        self.history.replace(History {
            metrics: metrics.clone(),
            events: events.clone(),
            input_at: None,
        });
        self.draw();
    }

    fn cleanup(&self) {
        let Some(session) = self.session.take() else {
            return;
        };
        for timer in [session.deadline, session.close_timer]
            .into_iter()
            .flatten()
        {
            self.window.clear_timeout_with_handle(timer);
        }
        for timer in [session.voice_timer, session.clock_timer]
            .into_iter()
            .flatten()
        {
            self.window.clear_interval_with_handle(timer);
        }
        close_context(session.voice_context);
        if let Some(stream) = session.stream {
            stop_tracks(&stream);
        }
        if let Some(source) = session.fixture {
            let source = source.unchecked_ref::<web_sys::AudioScheduledSourceNode>();
            source.set_onended(None);
            let _ = source.stop();
        }
        if let Some(channel) = session.channel {
            channel.set_onclose(None);
            channel.set_onmessage(None);
            channel.close();
        }
        if let Some(peer) = session.peer {
            peer.set_ontrack(None);
            peer.set_onconnectionstatechange(None);
            peer.close();
        }
        close_context(session.context);
        self.ui.output.set_src_object(None);
        self.ui.start.set_disabled(false);
        self.ui.stop.set_disabled(true);
        self.draw();
    }

    fn timer(
        self: &Rc<Self>,
        attempt: u64,
        ms: i32,
        interval: bool,
        action: impl FnMut(&Rc<Lab>) + 'static,
    ) -> Result<i32, JsValue> {
        let weak = Rc::downgrade(self);
        let mut action = action;
        let callback = Closure::<dyn FnMut()>::new(move || {
            if let Some(lab) = weak.upgrade()
                && lab.valid(attempt)
            {
                action(&lab);
            }
        })
        .into_js_value();
        if interval {
            self.window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    callback.unchecked_ref(),
                    ms,
                )
        } else {
            self.window
                .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), ms)
        }
    }

    fn send_close(&self) -> bool {
        let channel = self
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.channel.clone());
        channel.is_some_and(|channel| {
            channel.ready_state() == RtcDataChannelState::Open
                && channel.send_with_str(CLOSE_EVENT).is_ok()
        })
    }

    fn stop(self: &Rc<Self>, reason: &str) {
        let (attempt, abort) = {
            let mut state = self.session.borrow_mut();
            let Some(session) = state.as_mut() else {
                return;
            };
            if session.closing {
                return;
            }
            session.closing = true;
            (
                session.attempt,
                (!session.submitted).then(|| session.startup_abort.clone()),
            )
        };
        if let Some(abort) = abort {
            abort.abort();
            self.metric("finalization", json!("not-created"));
            self.status("Prueba cancelada antes de crear sesión.");
            self.cleanup();
            return;
        }
        self.metric("stopReason", json!(reason));
        self.mark("stopRequestedMs");
        self.draw();
        let sent = self.send_close();
        let delay = if sent {
            self.status("Cerrando sesión…");
            15000
        } else {
            self.status("Esperando cierre de conexión inicial…");
            (120000 - self.elapsed()).clamp(0, 35000) as i32
        };
        let result = self.timer(attempt, delay, false, move |lab| {
            lab.metric("finalization", json!("unconfirmed"));
            if sent {
                lab.status("Cierre sin confirmación de uso final. Conexión liberada.");
            }
            lab.cleanup();
        });
        if let (Ok(timer), Some(session)) = (result, self.session.borrow_mut().as_mut()) {
            session.close_timer = Some(timer);
        }
    }

    fn abandon(&self) {
        let abort = {
            let session = self.session.borrow();
            let Some(session) = session.as_ref() else {
                return;
            };
            (!session.submitted).then(|| session.startup_abort.clone())
        };
        if let Some(abort) = abort {
            abort.abort();
        }
        self.send_close();
        self.metric("finalization", json!("unconfirmed"));
        self.cleanup();
    }

    fn startup_error(self: &Rc<Self>, attempt: u64, error: JsValue) {
        if !self.valid(attempt) {
            return;
        }
        let message = error_text(error);
        self.metric("error", json!(message));
        self.status(&message);
        if self
            .session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.closing)
        {
            self.metric("finalization", json!("unconfirmed"));
            self.cleanup();
        } else {
            self.stop("startup-error");
        }
    }

    fn session_started(self: &Rc<Self>) -> Result<(), JsValue> {
        let (closing, fixture, has_stream) = {
            let session = self.session.borrow();
            let session = session
                .as_ref()
                .ok_or_else(|| error("Sesión inexistente"))?;
            (
                session.closing,
                session.fixture.clone(),
                session.stream.is_some(),
            )
        };
        if closing {
            self.send_close();
            return Ok(());
        }
        self.mark("sessionStartedMs");
        self.status("Conectado. Prueba limitada a 105 s.");
        if fixture.is_some() || has_stream || !self.ui.text.value().trim().is_empty() {
            let now = self.elapsed();
            self.history.borrow_mut().input_at = Some(now);
            self.metric("inputStartedMs", json!(now));
        }
        if let Some(source) = fixture {
            source.start()?;
        }
        Ok(())
    }

    fn transcript(&self, prefix: &str, delta: &Value) {
        let line = format!("{prefix}: {}\n", delta.as_str().unwrap_or("undefined"));
        let node = self.document.create_text_node(&line);
        let _ = self.ui.transcript.append_child(&node);
    }

    fn event(self: &Rc<Self>, event: Value) -> Result<(), JsValue> {
        let elapsed = self.elapsed();
        self.history
            .borrow_mut()
            .events
            .push(json!({"receivedMs": elapsed, "event": event}));
        match event["type"].as_str() {
            Some("session.started") => self.session_started()?,
            Some("session.input_transcript.delta") => {
                self.mark("firstTranscriptMs");
                self.transcript("Entrada", &event["delta"]);
            }
            Some("session.output_transcript.delta") => {
                self.mark("firstOutputTextMs");
                self.transcript("Salida", &event["delta"]);
            }
            Some("response.event") => {
                self.mark("firstDelegatedEventMs");
                match event["event"]["type"].as_str() {
                    Some("response.output_text.delta") => self.mark("firstDelegatedTextMs"),
                    Some("response.completed") => {
                        self.mark("delegatedCompletedMs");
                        self.metric_from("backendUsage", event["event"]["response"].get("usage"));
                    }
                    _ => {}
                }
            }
            Some("session.usage.updated") => self.metric_from("voiceUsage", event.get("usage")),
            Some("session.closed") => {
                self.metric("finalization", json!("confirmed"));
                self.metric_from("voiceUsage", event.get("usage"));
                self.metric_from("closeReason", event.get("reason"));
                self.mark("closedMs");
                self.status("Sesión cerrada y uso final recibido.");
                self.cleanup();
                return Ok(());
            }
            Some("error") => {
                self.metric_from("lastError", event.get("error"));
                self.status("Error de Live; cerrando.");
                self.stop("upstream-error");
            }
            _ => {}
        }
        self.draw();
        Ok(())
    }

    fn metric_from(&self, key: &str, value: Option<&Value>) {
        if let Some(value) = value {
            self.metric(key, value.clone());
        } else {
            self.history.borrow_mut().metrics.shift_remove(key);
        }
    }

    fn accept_channel(self: &Rc<Self>, attempt: u64, channel: &RtcDataChannel) {
        let lab = Rc::downgrade(self);
        let receive = Closure::<dyn FnMut(MessageEvent)>::new(move |message: MessageEvent| {
            let Some(lab) = lab.upgrade().filter(|lab| lab.valid(attempt)) else {
                return;
            };
            let valid = message
                .data()
                .as_string()
                .and_then(|data| serde_json::from_str::<Value>(&data).ok())
                .is_some_and(|event| !event.is_null() && lab.event(event).is_ok());
            if !valid {
                lab.status("Evento no válido");
                lab.stop("invalid-event");
            }
        })
        .into_js_value();
        channel.set_onmessage(Some(receive.unchecked_ref()));
        let lab = Rc::downgrade(self);
        let close = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Some(lab) = lab.upgrade().filter(|lab| lab.valid(attempt)) {
                lab.metric("finalization", json!("unconfirmed"));
                lab.status("Canal desconectado sin cierre confirmado.");
                lab.cleanup();
            }
        })
        .into_js_value();
        channel.set_onclose(Some(close.unchecked_ref()));
    }

    fn remote_track(self: &Rc<Self>, attempt: u64, track: MediaStreamTrack) -> Result<(), JsValue> {
        let remote = MediaStream::new()?;
        remote.add_track(&track);
        self.ui.output.set_src_object(Some(&remote));
        let context = AudioContext::new()?;
        let analyser = context.create_analyser()?;
        context
            .create_media_stream_source(&remote)?
            .connect_with_audio_node(&analyser)?;
        let mut samples = vec![0.0; analyser.fft_size() as usize];
        let timer = self.timer(attempt, 20, true, move |lab| {
            analyser.get_float_time_domain_data(&mut samples);
            let energy = samples
                .iter()
                .map(|&sample| f64::from(sample).powi(2))
                .sum::<f64>();
            if (energy / samples.len() as f64).sqrt() > 0.008 {
                lab.mark("firstAudibleOutputMs");
                lab.draw();
                if let Some(session) = lab.session.borrow_mut().as_mut()
                    && let Some(timer) = session.voice_timer.take()
                {
                    lab.window.clear_interval_with_handle(timer);
                }
            }
        })?;
        if let Some(session) = self.session.borrow_mut().as_mut() {
            if let Some(old) = session.voice_timer.replace(timer) {
                self.window.clear_interval_with_handle(old);
            }
            close_context(session.voice_context.replace(context));
        }
        let play = self.ui.output.play()?;
        let lab = self.clone();
        spawn_local(async move {
            if JsFuture::from(play).await.is_err() && lab.valid(attempt) {
                lab.status("Pulsa reproducir para oír la respuesta.");
            }
        });
        Ok(())
    }

    fn monitor_peer(self: &Rc<Self>, attempt: u64, peer: &RtcPeerConnection) {
        let lab = Rc::downgrade(self);
        let track = Closure::<dyn FnMut(RtcTrackEvent)>::new(move |event: RtcTrackEvent| {
            if let Some(lab) = lab.upgrade().filter(|lab| lab.valid(attempt))
                && lab.remote_track(attempt, event.track()).is_err()
            {
                lab.status("Pulsa reproducir para oír la respuesta.");
            }
        })
        .into_js_value();
        peer.set_ontrack(Some(track.unchecked_ref()));
        let lab = Rc::downgrade(self);
        let state = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Some(lab) = lab.upgrade().filter(|lab| lab.valid(attempt)) {
                let current =
                    lab.session.borrow().as_ref().and_then(|session| {
                        session.peer.as_ref().map(|peer| peer.connection_state())
                    });
                if matches!(
                    current,
                    Some(RtcPeerConnectionState::Failed | RtcPeerConnectionState::Disconnected)
                ) {
                    lab.stop("connection-failed");
                }
            }
        })
        .into_js_value();
        peer.set_onconnectionstatechange(Some(state.unchecked_ref()));
    }

    async fn acquire(
        self: &Rc<Self>,
        attempt: u64,
        file: Option<File>,
        microphone: bool,
    ) -> Result<Option<MediaStream>, JsValue> {
        if microphone {
            let audio = Object::new();
            Reflect::set(&audio, &"echoCancellation".into(), &true.into())?;
            let constraints = MediaStreamConstraints::new();
            constraints.set_audio(audio.as_ref());
            let devices = self.window.navigator().media_devices()?;
            let stream = JsFuture::from(devices.get_user_media_with_constraints(&constraints)?)
                .await?
                .dyn_into::<MediaStream>()?;
            if !self.valid(attempt) {
                stop_tracks(&stream);
                return Ok(None);
            }
            return Ok(Some(stream));
        }
        let context = AudioContext::new()?;
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.context = Some(context.clone());
        }
        JsFuture::from(context.resume()?).await?;
        if !self.valid(attempt) {
            return Ok(None);
        }
        let destination = context.create_media_stream_destination()?;
        if let Some(file) = file {
            if file.size() > 20_000_000.0 {
                return Err(error("Audio supera 20 MB"));
            }
            let bytes = JsFuture::from(file.array_buffer())
                .await?
                .dyn_into::<ArrayBuffer>()?;
            if !self.valid(attempt) {
                return Ok(None);
            }
            let buffer = JsFuture::from(context.decode_audio_data(&bytes)?)
                .await?
                .dyn_into::<AudioBuffer>()?;
            if !self.valid(attempt) {
                return Ok(None);
            }
            let source = context.create_buffer_source()?;
            source.set_buffer(Some(&buffer));
            source.connect_with_audio_node(&destination)?;
            let lab = Rc::downgrade(self);
            let end = Closure::<dyn FnMut(Event)>::new(move |_| {
                if let Some(lab) = lab.upgrade().filter(|lab| lab.valid(attempt)) {
                    lab.metric("fixtureEndedMs", json!(lab.elapsed()));
                    lab.draw();
                }
            })
            .into_js_value();
            source
                .unchecked_ref::<web_sys::AudioScheduledSourceNode>()
                .set_onended(Some(end.unchecked_ref()));
            if let Some(session) = self.session.borrow_mut().as_mut() {
                session.fixture = Some(source);
            }
        } else {
            let oscillator = context.create_oscillator()?;
            let mute = context.create_gain()?;
            mute.gain().set_value(0.0);
            oscillator.connect_with_audio_node(&mute)?;
            mute.connect_with_audio_node(&destination)?;
            oscillator
                .unchecked_ref::<web_sys::AudioScheduledSourceNode>()
                .start()?;
        }
        Ok(Some(destination.stream()))
    }

    async fn await_ice(
        &self,
        peer: &RtcPeerConnection,
        signal: &AbortSignal,
    ) -> Result<(), JsValue> {
        let started = self.perf.now();
        while !signal.aborted() && peer.ice_gathering_state() != RtcIceGatheringState::Complete {
            if self.perf.now() - started >= 10000.0 {
                return Err(error("ICE agotó 10 s"));
            }
            let mut timer = Ok(0);
            let delay = Promise::new(&mut |resolve, _| {
                timer = self
                    .window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 20);
            });
            timer?;
            JsFuture::from(delay).await?;
        }
        Ok(())
    }

    async fn fetch_session(
        &self,
        peer: &RtcPeerConnection,
        signal: &AbortSignal,
    ) -> Result<Value, JsValue> {
        let sdp = peer
            .local_description()
            .ok_or_else(|| error("Falta la oferta WebRTC"))?
            .sdp();
        let body = json!({"sdp": sdp, "text": self.ui.text.value(), "includeAgenda": self.ui.agenda.checked()}).to_string();
        let headers = Headers::new()?;
        headers.set("Content-Type", "application/json")?;
        let init = RequestInit::new();
        init.set_method("POST");
        init.set_headers(headers.as_ref());
        init.set_body(&body.into());
        let timeout = AbortSignal::timeout_with_u32(25000);
        let signals = Array::of2(signal.as_ref(), timeout.as_ref());
        init.set_signal(Some(&AbortSignal::any(&signals)));
        let response = JsFuture::from(
            self.window
                .fetch_with_str_and_init("/live-lab/session", &init),
        )
        .await?
        .dyn_into::<Response>()?;
        let raw = JsFuture::from(response.text()?)
            .await?
            .as_string()
            .ok_or_else(|| error("Respuesta de Live no válida"))?;
        let result: Value =
            serde_json::from_str(&raw).map_err(|cause| error(&cause.to_string()))?;
        if !response.ok() {
            let message = result["error"].as_str().unwrap_or("Error de Live");
            let status = result["upstreamStatus"]
                .as_u64()
                .filter(|status| *status != 0)
                .unwrap_or_else(|| u64::from(response.status()));
            return Err(error(&format!("{message} ({status})")));
        }
        Ok(result)
    }

    async fn establish(self: &Rc<Self>, attempt: u64, signal: AbortSignal) -> Result<(), JsValue> {
        let file = self.ui.fixture.files().and_then(|list| list.get(0));
        let microphone = self.ui.microphone.checked();
        if file.is_none() && !microphone && self.ui.text.value().trim().is_empty() {
            return Err(error(
                "Carga un audio, escribe un fragmento o activa el micrófono antes de iniciar.",
            ));
        }
        if microphone && file.is_some() {
            return Err(error("Elige micrófono o archivo, no ambos."));
        }
        let peer = RtcPeerConnection::new()?;
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.peer = Some(peer.clone());
        }
        self.monitor_peer(attempt, &peer);
        let Some(stream) = self.acquire(attempt, file, microphone).await? else {
            return Ok(());
        };
        for track in stream.get_audio_tracks().iter() {
            peer.add_track_0(&track.dyn_into::<MediaStreamTrack>()?, &stream);
        }
        let channel = peer.create_data_channel("oai-events");
        self.accept_channel(attempt, &channel);
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.stream = Some(stream);
            session.channel = Some(channel);
        }
        let offer = JsFuture::from(peer.create_offer())
            .await?
            .unchecked_into::<RtcSessionDescriptionInit>();
        if !self.valid(attempt) {
            return Ok(());
        }
        JsFuture::from(peer.set_local_description(&offer)).await?;
        if !self.valid(attempt) {
            return Ok(());
        }
        self.await_ice(&peer, &signal).await?;
        if !self.valid(attempt) || signal.aborted() {
            return Ok(());
        }
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.submitted = true;
        }
        let answer = self.fetch_session(&peer, &signal).await?;
        if !self.valid(attempt) {
            return Ok(());
        }
        self.metric_from("sessionId", answer["session"].get("id"));
        self.mark("sessionCreatedMs");
        self.draw();
        let description = RtcSessionDescriptionInit::new(RtcSdpType::Answer);
        description.set_sdp(
            answer["transport"]["sdp"]
                .as_str()
                .ok_or_else(|| error("Falta la respuesta SDP"))?,
        );
        JsFuture::from(peer.set_remote_description(&description)).await?;
        Ok(())
    }

    fn start(self: &Rc<Self>) -> Result<(), JsValue> {
        if self.session.borrow().is_some() {
            return Ok(());
        }
        let attempt = self.attempts.get().wrapping_add(1);
        self.attempts.set(attempt);
        let mut session = Session::new(attempt, self.perf.now())?;
        let signal = session.startup_abort.signal();
        session.deadline = Some(self.timer(attempt, 105000, false, |lab| lab.stop("time-limit"))?);
        session.clock_timer = Some(self.timer(attempt, 250, true, |lab| {
            lab.ui.clock.set_text_content(Some(&format!(
                "Tiempo de prueba: {} s / 105 s antes de solicitar cierre",
                lab.elapsed() / 1000
            )));
        })?);
        self.session.replace(Some(session));
        self.history.replace(History::default());
        self.metric(
            "startedAt",
            json!(String::from(Date::new_0().to_iso_string())),
        );
        self.metric(
            "model",
            json!(
                self.ui
                    .start
                    .get_attribute("data-live-model")
                    .as_deref()
                    .unwrap_or("gpt-live-1.1")
            ),
        );
        self.metric("backend", json!("gpt-6.1-terra"));
        self.metric("finalization", json!("pending"));
        self.metric(
            "clock",
            json!("arrival relative to start; not end-of-turn latency"),
        );
        self.ui.start.set_disabled(true);
        self.ui.stop.set_disabled(false);
        self.ui.transcript.set_text_content(None);
        self.status("Conectando…");
        let lab = self.clone();
        spawn_local(async move {
            if let Err(error) = lab.establish(attempt, signal).await {
                lab.startup_error(attempt, error);
            }
        });
        Ok(())
    }

    fn export(&self) -> Result<(), JsValue> {
        let json = serde_json::to_string_pretty(&self.save())
            .map_err(|cause| error(&cause.to_string()))?;
        let props = BlobPropertyBag::new();
        props.set_type("application/json");
        let blob = Blob::new_with_str_sequence_and_options(&Array::of1(&json.into()), &props)?;
        let link = self
            .document
            .create_element("a")?
            .dyn_into::<HtmlAnchorElement>()?;
        let url = Url::create_object_url_with_blob(&blob)?;
        link.set_href(&url);
        link.set_download(&format!("copilot-live-{}.json", Date::now() as i64));
        link.click();
        Url::revoke_object_url(&url)
    }
}

fn error(message: &str) -> JsValue {
    JsError::new(message).into()
}

fn error_text(cause: JsValue) -> String {
    Reflect::get(&cause, &"message".into())
        .ok()
        .and_then(|message| message.as_string())
        .or_else(|| cause.as_string())
        .unwrap_or_else(|| "Error de Live".to_owned())
}

fn close_context(context: Option<AudioContext>) {
    if let Some(context) = context
        && let Ok(closed) = context.close()
    {
        spawn_local(async move {
            let _ = JsFuture::from(closed).await;
        });
    }
}

fn stop_tracks(stream: &MediaStream) {
    for track in stream
        .get_tracks()
        .iter()
        .filter_map(|track| track.dyn_into::<MediaStreamTrack>().ok())
    {
        track.stop();
    }
}

fn listen(
    target: &EventTarget,
    name: &str,
    lab: &Rc<Lab>,
    mut action: impl FnMut(&Rc<Lab>) + 'static,
) -> Result<(), JsValue> {
    let lab = lab.clone();
    let listener = Closure::<dyn FnMut(Event)>::new(move |_| action(&lab)).into_js_value();
    target.add_event_listener_with_callback(name, listener.unchecked_ref())
}

pub fn install(window: &Window) -> Result<(), JsValue> {
    let Some(document) = window.document() else {
        return Ok(());
    };
    let Some(start) = document.query_selector("[data-live-model]")? else {
        return Ok(());
    };
    let ui = Controls::new(&document, start.dyn_into()?)?;
    let lab = Rc::new(Lab {
        window: window.clone(),
        document,
        perf: window
            .performance()
            .ok_or_else(|| error("Reloj del navegador no disponible"))?,
        ui,
        attempts: Cell::default(),
        session: RefCell::default(),
        history: RefCell::default(),
    });
    listen(&lab.ui.start, "click", &lab, |lab| {
        if let Err(error) = lab.start() {
            lab.status(&error_text(error));
        }
    })?;
    listen(&lab.ui.stop, "click", &lab, |lab| lab.stop("manual"))?;
    listen(&lab.ui.export, "click", &lab, |lab| {
        if let Err(error) = lab.export() {
            lab.status(&error_text(error));
        }
    })?;
    listen(&lab.ui.output, "playing", &lab, |lab| {
        if lab.session.borrow().is_some() {
            lab.mark("firstPlaybackStartedMs");
            lab.draw();
        }
    })?;
    listen(window, "pagehide", &lab, |lab| lab.abandon())?;
    lab.restore();
    lab.ui.start.set_disabled(false);
    lab.ui.export.set_disabled(false);
    Ok(())
}
