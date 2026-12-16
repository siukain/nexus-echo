mod turns;

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use js_sys::{Array, Date, Function, Promise};
use serde_json::{Value, json};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};
use web_sys::{
    AbortController, AbortSignal, CustomEvent, CustomEventInit, Event, Headers, MediaStream,
    MediaStreamTrack, MessageEvent, RequestInit, Response, RtcDataChannel, RtcDataChannelState,
    RtcIceGatheringState, RtcPeerConnection, RtcPeerConnectionState, RtcSdpType,
    RtcSessionDescriptionInit, Window,
};

use turns::{Transcript, Turns};

#[derive(Default)]
struct Transport {
    started: bool,
    closed: bool,
    stopping: bool,
    lease: Option<String>,
    release: Option<Promise>,
    peer: Option<RtcPeerConnection>,
    channel: Option<RtcDataChannel>,
    ttl: Option<i32>,
    failed: Option<JsValue>,
    pending_writes: VecDeque<Transcript>,
    writing: bool,
}

struct Capture {
    window: Window,
    channel_name: String,
    call_id: String,
    on_partial: Function,
    on_error: Function,
    startup: AbortController,
    transport: RefCell<Transport>,
    turns: RefCell<Turns>,
}

#[wasm_bindgen]
pub struct RealtimeCapture {
    capture: Rc<Capture>,
}

#[wasm_bindgen]
impl RealtimeCapture {
    #[wasm_bindgen(constructor)]
    pub fn new(
        channel: String,
        call: String,
        on_partial: Function,
        on_error: Function,
    ) -> Result<RealtimeCapture, JsValue> {
        let window = web_sys::window().ok_or_else(|| error("No se encontró la ventana"))?;
        Ok(Self {
            capture: Rc::new(Capture {
                window,
                channel_name: channel,
                call_id: call,
                on_partial,
                on_error,
                startup: AbortController::new()?,
                transport: RefCell::default(),
                turns: RefCell::new(Turns::new(Date::now())),
            }),
        })
    }

    #[wasm_bindgen(getter)]
    pub fn failed(&self) -> JsValue {
        self.capture
            .transport
            .borrow()
            .failed
            .clone()
            .unwrap_or(JsValue::UNDEFINED)
    }

    pub async fn start(&self, stream: MediaStream) -> Result<(), JsValue> {
        let capture = self.capture.clone();
        {
            let mut state = capture.transport.borrow_mut();
            if state.started || state.closed {
                return Err(error(
                    "La captura realtime no está disponible para iniciar.",
                ));
            }
            state.started = true;
        }
        let result = capture.establish(stream).await;
        if result.is_err() {
            capture.dispose().await;
        }
        result
    }

    pub fn observe(&self, samples: &[f32], rate: f64) {
        self.capture.observe(samples, rate);
    }

    pub async fn stop(&self) -> Result<(), JsValue> {
        let capture = self.capture.clone();
        let result = capture.finish().await;
        capture.dispose().await;
        result
    }

    pub async fn dispose(&self) {
        self.capture.clone().dispose().await;
    }
}

impl Capture {
    async fn post(
        &self,
        action: &str,
        lease: Option<&str>,
        mut body: Value,
    ) -> Result<Value, JsValue> {
        body["callId"] = json!(self.call_id);
        if let Some(lease) = lease {
            body["leaseId"] = json!(lease);
        }
        let timeout = AbortSignal::timeout_with_u32(18000);
        let response = self
            .fetch(
                &format!("/realtime-transcription/{action}"),
                "application/json",
                None,
                &body.to_string(),
                &timeout,
            )
            .await?;
        let raw = response_text(&response).await?;
        let result: Value =
            serde_json::from_str(&raw).map_err(|cause| error(&cause.to_string()))?;
        if !response.ok() {
            let message = result["error"]
                .as_str()
                .filter(|message| !message.is_empty());
            return Err(error(message.unwrap_or("Realtime no disponible")));
        }
        Ok(result)
    }

    async fn fetch(
        &self,
        url: &str,
        content_type: &str,
        bearer: Option<&str>,
        body: &str,
        signal: &AbortSignal,
    ) -> Result<Response, JsValue> {
        let headers = Headers::new()?;
        headers.set("Content-Type", content_type)?;
        if let Some(token) = bearer {
            headers.set("Authorization", &format!("Bearer {token}"))?;
        }
        let init = RequestInit::new();
        init.set_method("POST");
        init.set_headers(headers.as_ref());
        init.set_body(&body.into());
        init.set_signal(Some(signal));
        JsFuture::from(self.window.fetch_with_str_and_init(url, &init))
            .await?
            .dyn_into::<Response>()
    }

    fn active_startup(&self) -> Result<(), JsValue> {
        let state = self.transport.borrow();
        if let Some(cause) = &state.failed {
            return Err(cause.clone());
        }
        if state.closed || state.stopping {
            return Err(error("Inicio de transcripción realtime cancelado."));
        }
        Ok(())
    }

    async fn establish(self: &Rc<Self>, stream: MediaStream) -> Result<(), JsValue> {
        let token = self
            .post("secret", None, json!({"channel": self.channel_name}))
            .await?;
        let lease = token["leaseId"]
            .as_str()
            .filter(|lease| !lease.is_empty())
            .ok_or_else(|| error("Falta la sesión de transcripción realtime"))?;
        self.transport.borrow_mut().lease = Some(lease.to_owned());
        self.active_startup()?;
        let value = token["value"]
            .as_str()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| error("Falta la credencial temporal de transcripción realtime"))?;
        let peer = RtcPeerConnection::new()?;
        let channel = peer.create_data_channel("oai-events");
        {
            let mut state = self.transport.borrow_mut();
            state.peer = Some(peer.clone());
            state.channel = Some(channel.clone());
        }
        self.monitor(&peer, &channel);
        for track in stream.get_audio_tracks().iter() {
            peer.add_track_0(&track.dyn_into::<MediaStreamTrack>()?, &stream);
        }
        let offer = JsFuture::from(peer.create_offer())
            .await?
            .unchecked_into::<RtcSessionDescriptionInit>();
        self.active_startup()?;
        JsFuture::from(peer.set_local_description(&offer)).await?;
        self.wait_startup(
            || peer.ice_gathering_state() == RtcIceGatheringState::Complete,
            "ICE realtime agotado",
        )
        .await?;
        let sdp = peer
            .local_description()
            .ok_or_else(|| error("Falta la oferta WebRTC realtime"))?
            .sdp();
        let timeout = AbortSignal::timeout_with_u32(20000);
        let signals = Array::of2(self.startup.signal().as_ref(), timeout.as_ref());
        let signal = AbortSignal::any(&signals);
        let response = self
            .fetch(
                "https://api.openai.com/v1/realtime/calls",
                "application/sdp",
                Some(value),
                &sdp,
                &signal,
            )
            .await?;
        if !response.ok() {
            return Err(error(&format!(
                "OpenAI rechazó WebRTC realtime ({}). Elige Whisper local si necesitas continuar.",
                response.status(),
            )));
        }
        let answer = RtcSessionDescriptionInit::new(RtcSdpType::Answer);
        answer.set_sdp(&response_text(&response).await?);
        self.active_startup()?;
        JsFuture::from(peer.set_remote_description(&answer)).await?;
        self.wait_startup(
            || channel.ready_state() == RtcDataChannelState::Open,
            "Realtime no abrió canal",
        )
        .await?;
        self.turns.borrow_mut().ready(Date::now());
        let weak = Rc::downgrade(self);
        let expire = Closure::<dyn FnMut()>::new(move || {
            if let Some(capture) = weak.upgrade() {
                capture.fail(error(
                    "Sesión realtime llegó al límite55min; pausa y reconecta.",
                ));
            }
        })
        .into_js_value();
        let duration = token["maxDurationMs"]
            .as_i64()
            .unwrap_or(0)
            .clamp(0, i64::from(i32::MAX)) as i32;
        let ttl = self
            .window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                expire.unchecked_ref(),
                duration,
            )?;
        self.transport.borrow_mut().ttl = Some(ttl);
        Ok(())
    }

    async fn wait_startup(&self, ready: impl Fn() -> bool, timeout: &str) -> Result<(), JsValue> {
        let until = Date::now() + 10000.0;
        loop {
            self.active_startup()?;
            if ready() {
                return Ok(());
            }
            if Date::now() >= until {
                return Err(error(timeout));
            }
            self.delay(20).await?;
        }
    }

    fn monitor(self: &Rc<Self>, peer: &RtcPeerConnection, channel: &RtcDataChannel) {
        let receive = Closure::<dyn FnMut(MessageEvent)>::new({
            let weak = Rc::downgrade(self);
            move |message: MessageEvent| {
                let Some(capture) = weak.upgrade() else {
                    return;
                };
                let result = message
                    .data()
                    .as_string()
                    .ok_or_else(|| error("Evento realtime no válido"))
                    .and_then(|data| {
                        serde_json::from_str::<Value>(&data)
                            .map_err(|cause| error(&cause.to_string()))
                    })
                    .and_then(|event| capture.event(event));
                if let Err(cause) = result {
                    capture.fail(cause);
                }
            }
        })
        .into_js_value();
        channel.set_onmessage(Some(receive.unchecked_ref()));
        let close = Closure::<dyn FnMut(Event)>::new({
            let weak = Rc::downgrade(self);
            move |_| {
                if let Some(capture) = weak.upgrade() {
                    let stopping = capture.transport.borrow().stopping;
                    if !stopping {
                        capture.fail(error("Canal realtime cerrado"));
                    }
                }
            }
        })
        .into_js_value();
        channel.set_onclose(Some(close.unchecked_ref()));
        let connection = Closure::<dyn FnMut(Event)>::new({
            let weak = Rc::downgrade(self);
            move |_| {
                if let Some(capture) = weak.upgrade() {
                    let disconnected = {
                        let state = capture.transport.borrow();
                        !state.stopping
                            && state.peer.as_ref().is_some_and(|peer| {
                                matches!(
                                    peer.connection_state(),
                                    RtcPeerConnectionState::Failed
                                        | RtcPeerConnectionState::Disconnected,
                                )
                            })
                    };
                    if disconnected {
                        capture.fail(error("Conexión realtime perdida"));
                    }
                }
            }
        })
        .into_js_value();
        peer.set_onconnectionstatechange(Some(connection.unchecked_ref()));
    }

    fn fail(self: &Rc<Self>, cause: JsValue) {
        {
            let mut state = self.transport.borrow_mut();
            if state.failed.is_some() || state.closed {
                return;
            }
            state.failed = Some(cause.clone());
        }
        let _ = self.on_error.call1(&JsValue::UNDEFINED, &cause);
        let capture = self.clone();
        spawn_local(async move {
            capture.dispose().await;
        });
    }

    fn open_channel(&self) -> Option<RtcDataChannel> {
        self.transport
            .borrow()
            .channel
            .as_ref()
            .filter(|channel| channel.ready_state() == RtcDataChannelState::Open)
            .cloned()
    }

    fn observe(self: &Rc<Self>, samples: &[f32], rate: f64) {
        let state = self.transport.borrow();
        if state.stopping || state.failed.is_some() {
            return;
        }
        drop(state);
        let Some(channel) = self.open_channel() else {
            return;
        };
        let observed = self.turns.borrow_mut().observe(samples, rate, Date::now());
        if let Some(speaking) = observed.speaking {
            let detail = js_sys::Object::new();
            let _ = js_sys::Reflect::set(
                &detail,
                &"channel".into(),
                &self.channel_name.as_str().into(),
            );
            let _ = js_sys::Reflect::set(&detail, &"speaking".into(), &speaking.into());
            let init = CustomEventInit::new();
            init.set_detail(&detail);
            if let Ok(event) = CustomEvent::new_with_event_init_dict("copilot-speaking", &init) {
                let _ = self.window.dispatch_event(&event);
            }
        }
        if let Some(command) = observed.command
            && let Err(cause) = channel.send_with_str(command)
        {
            self.fail(cause);
        }
    }

    fn event(self: &Rc<Self>, event: Value) -> Result<(), JsValue> {
        if event.is_null() {
            return Err(error("Evento realtime no válido"));
        }
        let output = self
            .turns
            .borrow_mut()
            .event(event, Date::now())
            .map_err(|message| error(&message))?;
        if let Some(partial) = output.partial {
            self.on_partial
                .call1(&JsValue::UNDEFINED, &partial.into())?;
        }
        if !output.finals.is_empty() {
            let clear = output.finals.len();
            self.transport
                .borrow_mut()
                .pending_writes
                .extend(output.finals);
            self.flush_writes();
            for _ in 0..clear {
                self.on_partial.call1(&JsValue::UNDEFINED, &"".into())?;
            }
        }
        Ok(())
    }

    fn flush_writes(self: &Rc<Self>) {
        let mut state = self.transport.borrow_mut();
        if state.writing {
            return;
        }
        state.writing = true;
        drop(state);
        let capture = self.clone();
        spawn_local(async move {
            let result = capture.write_queue().await;
            {
                let mut state = capture.transport.borrow_mut();
                state.writing = false;
                if result.is_err() {
                    state.pending_writes.clear();
                }
            }
            if let Err(cause) = result {
                capture.fail(cause);
            }
        });
    }

    async fn write_queue(&self) -> Result<(), JsValue> {
        loop {
            let (transcript, lease) = {
                let mut state = self.transport.borrow_mut();
                (state.pending_writes.pop_front(), state.lease.clone())
            };
            let Some(transcript) = transcript else {
                return Ok(());
            };
            let Some(lease) = lease else {
                return Err(error(
                    "Sesión realtime cerrada antes de persistir los finales",
                ));
            };
            self.post(
                "final",
                Some(&lease),
                json!({
                    "itemId": transcript.item,
                    "text": transcript.text,
                    "captureStart": transcript.start,
                    "captureEnd": transcript.end,
                    "transcriptAvailable": transcript.available
                }),
            )
            .await?;
        }
    }

    async fn finish(&self) -> Result<(), JsValue> {
        {
            let mut state = self.transport.borrow_mut();
            if state.closed {
                return state.failed.clone().map_or(Ok(()), Err);
            }
            state.stopping = true;
            if let Some(ttl) = state.ttl.take() {
                self.window.clear_timeout_with_handle(ttl);
            }
        }
        if let Some(channel) = self.open_channel()
            && let Some(command) = self.turns.borrow_mut().commit(Date::now())
        {
            channel.send_with_str(command)?;
        }
        let until = Date::now() + 10000.0;
        while self.turns.borrow().pending()
            && Date::now() < until
            && self.transport.borrow().failed.is_none()
        {
            self.delay(40).await?;
        }
        if self.turns.borrow().pending() {
            return Err(error(
                "Faltan finales realtime; respaldo de audio conservado.",
            ));
        }
        while self.transport.borrow().writing {
            self.delay(40).await?;
        }
        self.transport.borrow().failed.clone().map_or(Ok(()), Err)
    }

    async fn dispose(self: &Rc<Self>) {
        let (ttl, channel, peer, lease, previous_release) = {
            let mut state = self.transport.borrow_mut();
            state.closed = true;
            state.stopping = true;
            (
                state.ttl.take(),
                state.channel.take(),
                state.peer.take(),
                state.lease.take(),
                state.release.clone(),
            )
        };
        self.startup.abort();
        if let Some(ttl) = ttl {
            self.window.clear_timeout_with_handle(ttl);
        }
        if let Some(channel) = channel {
            channel.set_onmessage(None);
            channel.set_onclose(None);
            channel.close();
        }
        if let Some(peer) = peer {
            peer.set_onconnectionstatechange(None);
            peer.close();
        }
        let release = if let Some(lease) = lease {
            let capture = self.clone();
            let release = future_to_promise(async move {
                let _ = capture.post("release", Some(&lease), json!({})).await;
                Ok(JsValue::UNDEFINED)
            });
            self.transport.borrow_mut().release = Some(release.clone());
            Some(release)
        } else {
            previous_release
        };
        if let Some(release) = release {
            let _ = JsFuture::from(release).await;
        }
    }

    async fn delay(&self, ms: i32) -> Result<(), JsValue> {
        let mut timer = Ok(0);
        let promise = Promise::new(&mut |resolve, _| {
            timer = self
                .window
                .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        });
        timer?;
        JsFuture::from(promise).await?;
        Ok(())
    }
}

async fn response_text(response: &Response) -> Result<String, JsValue> {
    JsFuture::from(response.text()?)
        .await?
        .as_string()
        .ok_or_else(|| error("Respuesta de transcripción realtime no válida"))
}

fn error(message: &str) -> JsValue {
    JsError::new(message).into()
}
