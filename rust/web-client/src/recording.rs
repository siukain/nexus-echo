use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use js_sys::{Array, Date, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};
use web_sys::{
    AudioContext, AudioNode, BeforeUnloadEvent, Blob, BlobEvent, CustomEvent, CustomEventInit,
    Document, Element, Event, EventTarget, HtmlSelectElement, MediaRecorder, MediaRecorderOptions,
    MediaStream, MediaStreamTrack, MediaStreamTrackState, RecordingState, Window,
};

#[path = "recording_store.rs"]
mod store;
use store::RecordingStore;

const SIZE_LIMIT: f64 = 2.0 * 1024.0 * 1024.0 * 1024.0;

struct Sources {
    video: MediaStream,
    microphone: MediaStream,
    call: MediaStream,
    call_id: JsValue,
    silence: bool,
    owned: Vec<MediaStreamTrack>,
}

impl Sources {
    fn prepare(window: &Window) -> Result<Self, JsValue> {
        let sources = call(&field(window, "copilotCapture"), "recordingSources", &[])?;
        let display = live_tracks(&field(&sources, "displayStream"), false);
        if display.is_empty() {
            return Err(error(
                "Inicia primero la captura de la reunión. Se grabará exactamente la pantalla/pestaña que ya elegiste.",
            ));
        }
        let mic = live_tracks(&field(&sources, "micstream"), true);
        let meeting = live_tracks(&field(&sources, "callstream"), true);
        if mic.is_empty() || meeting.is_empty() {
            return Err(error(
                "Falta audio de reunión o micrófono: inicia ambos canales de captura primero.",
            ));
        }
        let mut prepared = Self {
            video: MediaStream::new()?,
            microphone: MediaStream::new()?,
            call: MediaStream::new()?,
            call_id: field(&sources, "callId"),
            silence: field(&sources, "callAudioIsTab").as_bool() != Some(true),
            owned: Vec::new(),
        };
        for (stream, tracks) in [
            (&prepared.video, display),
            (&prepared.microphone, mic),
            (&prepared.call, meeting),
        ] {
            for track in tracks {
                let cloned = MediaStreamTrack::clone(&track);
                stream.add_track(&cloned);
                prepared.owned.push(cloned);
            }
        }
        Ok(prepared)
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        for track in &self.owned {
            track.set_onended(None);
            track.stop();
        }
    }
}

struct Mixer {
    context: AudioContext,
    inputs: Vec<AudioNode>,
    tracks: Vec<MediaStreamTrack>,
}

impl Drop for Mixer {
    fn drop(&mut self) {
        for input in &self.inputs {
            let _ = input.disconnect();
        }
        for track in &self.tracks {
            track.stop();
        }
        let _ = self.context.close();
    }
}

struct Run {
    sources: Sources,
    mix: Option<Mixer>,
    media: Option<MediaRecorder>,
    record: JsValue,
    tail: Promise,
    done: Promise,
    resolve: Function,
    bytes: f64,
    next: u32,
    problem: Option<String>,
    stopping: bool,
    timer: Option<i32>,
    limit: Option<i32>,
}

struct Recorder {
    window: Window,
    document: Document,
    status: Element,
    history: HtmlSelectElement,
    api: Object,
    store: RecordingStore,
    prepared: RefCell<Option<Sources>>,
    run: RefCell<Option<Run>>,
    latest: RefCell<JsValue>,
    records: RefCell<Vec<JsValue>>,
    busy: Cell<bool>,
}

impl Recorder {
    fn notify(&self, value: &str) {
        self.status.set_text_content(Some(value));
    }

    fn prepare(&self) -> Result<(), JsValue> {
        if self.run.borrow().is_some() {
            return Err(error("Grabador ocupado"));
        }
        self.prepared.borrow_mut().take();
        let sources = Sources::prepare(&self.window)?;
        let _ = Reflect::set(
            &self.api,
            &"silenceAssistant".into(),
            &sources.silence.into(),
        );
        let _ = Reflect::set(&self.api, &"sourcesReady".into(), &true.into());
        *self.prepared.borrow_mut() = Some(sources);
        self.notify("Fuentes preparadas: misma pantalla elegida, micrófono y pestaña reunión. Usa audífonos.");
        Ok(())
    }

    async fn start(self: &Rc<Self>) -> Result<JsValue, JsValue> {
        if self.run.borrow().is_some() {
            return Err(error("Grabador ocupado"));
        }
        if self.prepared.borrow().is_none() {
            self.prepare()?;
        }
        let sources = self
            .prepared
            .borrow_mut()
            .take()
            .ok_or_else(|| error("Fuentes no preparadas"))?;
        if !field(&self.window, "MediaRecorder").is_function() {
            return Err(error("El navegador no admite grabación."));
        }
        let mut resolve = None;
        let done = Promise::new(&mut |value, _| resolve = Some(value));
        let _ = Reflect::set(&self.api, &"finished".into(), &done);
        *self.run.borrow_mut() = Some(Run {
            sources,
            mix: None,
            media: None,
            record: JsValue::UNDEFINED,
            tail: Promise::resolve(&JsValue::UNDEFINED),
            done,
            resolve: resolve.expect("The Promise executor is synchronous"),
            bytes: 0.0,
            next: 0,
            problem: None,
            stopping: false,
            timer: None,
            limit: None,
        });
        let _ = Reflect::set(&self.api, &"active".into(), &true.into());
        self.dispatch("copilot-recording-start", &JsValue::UNDEFINED);
        let result = self.initialize().await;
        if result.is_err() {
            self.clean(&JsValue::UNDEFINED);
        }
        result
    }

    async fn initialize(self: &Rc<Self>) -> Result<JsValue, JsValue> {
        let context = AudioContext::new()?;
        let resume = context.resume();
        self.run.borrow_mut().as_mut().expect("active run").mix = Some(Mixer {
            context: context.clone(),
            inputs: Vec::new(),
            tracks: Vec::new(),
        });
        JsFuture::from(resume?).await?;
        let destination = context.create_media_stream_destination()?;
        let mime = [
            "video/webm;codecs=vp8,opus",
            "video/webm;codecs=vp9,opus",
            "video/webm",
        ]
        .into_iter()
        .find(|mime| MediaRecorder::is_type_supported(mime))
        .ok_or_else(|| error("WebM no disponible en este navegador."))?;
        let record_stream = MediaStream::new()?;
        let record = {
            let mut current = self.run.borrow_mut();
            let run = current.as_mut().expect("active run");
            if run.stopping {
                return Err(error("Grabación cancelada antes de iniciar."));
            }
            let video = live_tracks(&run.sources.video, false)
                .into_iter()
                .next()
                .ok_or_else(|| error("Falta video de pantalla"))?;
            self.watch(&video, false);
            record_stream.add_track(&video);
            let mix = run.mix.as_mut().expect("initialized mixer");
            for stream in [&run.sources.microphone, &run.sources.call] {
                let tracks = live_tracks(stream, true);
                if tracks.is_empty() {
                    return Err(error(
                        "Una fuente de audio ya terminó; prepara audio de nuevo.",
                    ));
                }
                let input = context.create_media_stream_source(stream)?;
                input.connect_with_audio_node(&destination)?;
                mix.inputs.push(input.into());
                for track in tracks {
                    self.watch(&track, true);
                }
            }
            for track in live_tracks(&destination.stream(), true) {
                record_stream.add_track(&track);
                mix.tracks.push(track);
            }
            let options = MediaRecorderOptions::new();
            options.set_mime_type(mime);
            options.set_audio_bits_per_second(128_000);
            options.set_video_bits_per_second(1_500_000);
            let media = MediaRecorder::new_with_media_stream_and_media_recorder_options(
                &record_stream,
                &options,
            )?;
            let call_id = &run.sources.call_id;
            let actual_mime = media.mime_type();
            let record: JsValue = object(&[
                ("id", self.window.crypto()?.random_uuid().into()),
                (
                    "callId",
                    if call_id.is_undefined() {
                        JsValue::NULL
                    } else {
                        call_id.clone()
                    },
                ),
                ("startedAt", Date::new_0().to_iso_string().into()),
                (
                    "mime",
                    if actual_mime.is_empty() {
                        mime.into()
                    } else {
                        actual_mime.into()
                    },
                ),
                ("chunks", 0.into()),
                ("bytes", 0.into()),
                ("status", "recording".into()),
            ])?
            .into();
            run.media = Some(media);
            run.record = record.clone();
            record
        };
        self.store.session(&record).await?;
        let canceled = {
            let mut current = self.run.borrow_mut();
            let run = current.as_mut().expect("active run");
            if run.stopping {
                true
            } else {
                let media = run.media.as_ref().expect("initialized recorder");
                self.record_events(media);
                media.start_with_time_slice(2_000)?;
                self.start_timers(run)?;
                false
            }
        };
        if canceled {
            self.finalize().await;
            return Err(error("Grabación cancelada antes de iniciar."));
        }
        let _ = Reflect::set(&self.api, &"record".into(), &record);
        Ok(record)
    }

    fn watch(self: &Rc<Self>, track: &MediaStreamTrack, audio: bool) {
        let state = Rc::downgrade(self);
        track.set_onended(Some(Closure::<dyn FnMut()>::new(move || {
            let Some(state) = state.upgrade() else { return; };
            if let Some(run) = state.run.borrow_mut().as_mut() && !run.stopping && audio {
                run.problem = Some("Se perdió una fuente de audio; grabación detenida para evitar silencio inadvertido.".into());
            }
            state.request_stop();
        }).into_js_value().unchecked_ref()));
    }

    fn start_timers(self: &Rc<Self>, run: &mut Run) -> Result<(), JsValue> {
        let began = Date::now();
        let state = Rc::downgrade(self);
        let timer = Closure::<dyn FnMut()>::new(move || {
            let Some(state) = state.upgrade() else {
                return;
            };
            if let Some(run) = state.run.borrow().as_ref() {
                let paused = run
                    .media
                    .as_ref()
                    .is_some_and(|media| media.state() == RecordingState::Paused);
                state.notify(&format!(
                    "{} · {:.0} s · {:.0} MB locales",
                    if paused { "Pausado" } else { "Grabando" },
                    ((Date::now() - began) / 1_000.0).floor(),
                    run.bytes / 1_048_576.0
                ));
            }
        })
        .into_js_value();
        run.timer = Some(
            self.window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    timer.unchecked_ref(),
                    500,
                )?,
        );
        let state = Rc::downgrade(self);
        let limit = Closure::once_into_js(move || {
            if let Some(state) = state.upgrade() {
                state.notify("Límite de2horas; finalizando.");
                state.request_stop();
            }
        });
        run.limit = Some(
            self.window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    limit.unchecked_ref(),
                    7_200_000,
                )?,
        );
        Ok(())
    }

    fn record_events(self: &Rc<Self>, media: &MediaRecorder) {
        let state = Rc::downgrade(self);
        media.set_ondataavailable(Some(
            Closure::<dyn FnMut(BlobEvent)>::new(move |event: BlobEvent| {
                if let (Some(state), Some(blob)) = (state.upgrade(), event.data()) {
                    state.enqueue(blob);
                }
            })
            .into_js_value()
            .unchecked_ref(),
        ));
        let state = Rc::downgrade(self);
        media.set_onerror(Some(
            Closure::<dyn FnMut(Event)>::new(move |event: Event| {
                if let Some(state) = state.upgrade() {
                    let message = text(&field(&event, "error"), "message");
                    if let Some(run) = state.run.borrow_mut().as_mut() {
                        run.problem = Some(if message.is_empty() {
                            "Error de MediaRecorder".into()
                        } else {
                            message
                        });
                    }
                    state.request_stop();
                }
            })
            .into_js_value()
            .unchecked_ref(),
        ));
        let state = Rc::downgrade(self);
        media.set_onstop(Some(
            Closure::<dyn FnMut()>::new(move || {
                if let Some(state) = state.upgrade() {
                    spawn_local(async move {
                        state.finalize().await;
                    });
                }
            })
            .into_js_value()
            .unchecked_ref(),
        ));
    }

    fn enqueue(self: &Rc<Self>, blob: Blob) {
        let size = blob.size();
        let limit = {
            let mut current = self.run.borrow_mut();
            let Some(run) = current
                .as_mut()
                .filter(|run| run.problem.is_none() && size > 0.0)
            else {
                return;
            };
            let seq = run.next;
            run.next += 1;
            run.bytes += size;
            let previous = run.tail.clone();
            let state = self.clone();
            run.tail = future_to_promise(async move {
                let _ = JsFuture::from(previous).await;
                if let Err(reason) = state.save_chunk(seq, blob).await {
                    let message = message(&reason);
                    if let Some(run) = state.run.borrow_mut().as_mut() {
                        run.problem = Some(message.clone());
                    }
                    state.notify(&format!("Falló respaldo: {message}. Se detiene la grabación; descarga los bloques ya guardados."));
                    state.request_stop();
                }
                Ok(JsValue::UNDEFINED)
            });
            run.bytes >= SIZE_LIMIT
        };
        if limit {
            self.notify("Límite local2GB alcanzado; finalizando.");
            self.request_stop();
        }
    }

    async fn save_chunk(&self, seq: u32, blob: Blob) -> Result<(), JsValue> {
        let record = {
            let active = self.run.borrow();
            let Some(run) = active.as_ref().filter(|run| run.problem.is_none()) else {
                return Ok(());
            };
            let previous = &run.record;
            object(&[
                ("id", field(previous, "id")),
                ("callId", field(previous, "callId")),
                ("startedAt", field(previous, "startedAt")),
                ("mime", field(previous, "mime")),
                ("status", field(previous, "status")),
                ("chunks", (seq + 1).into()),
                (
                    "bytes",
                    (field(previous, "bytes").as_f64().unwrap_or_default() + blob.size()).into(),
                ),
            ])?
            .into()
        };
        self.store.chunk(&record, seq, blob).await?;
        if let Some(run) = self.run.borrow_mut().as_mut() {
            let _ = Reflect::set(&self.api, &"record".into(), &record);
            run.record = record;
        }
        Ok(())
    }

    fn request_stop(self: &Rc<Self>) {
        if let Some(run) = self.run.borrow_mut().as_mut()
            && !run.stopping
        {
            run.stopping = true;
            if let Some(media) = run.media.as_ref()
                && media.state() != RecordingState::Inactive
            {
                let _ = media.stop();
            }
        }
    }

    async fn stop(self: &Rc<Self>) -> Result<JsValue, JsValue> {
        let done = self.run.borrow().as_ref().map(|run| run.done.clone());
        self.request_stop();
        match done {
            Some(done) => JsFuture::from(done).await,
            None => Ok(self.latest.borrow().clone()),
        }
    }

    async fn finalize(self: &Rc<Self>) {
        let tail = self.run.borrow_mut().as_mut().map(|run| {
            run.stopping = true;
            run.tail.clone()
        });
        let Some(tail) = tail else {
            return;
        };
        let _ = JsFuture::from(tail).await;
        let (record, mut problem) = {
            let active = self.run.borrow();
            let Some(run) = active.as_ref() else {
                return;
            };
            (run.record.clone(), run.problem.clone())
        };
        let status = if problem.is_some() {
            "incomplete"
        } else {
            "complete"
        };
        let _ = Reflect::set(&record, &"status".into(), &status.into());
        let _ = Reflect::set(&record, &"endedAt".into(), &Date::new_0().to_iso_string());
        let _ = Reflect::set(
            &record,
            &"error".into(),
            &problem.as_deref().map_or(JsValue::NULL, JsValue::from),
        );
        if let Err(reason) = self.store.session(&record).await {
            problem = Some(message(&reason));
            let _ = Reflect::set(&record, &"status".into(), &"incomplete".into());
        }
        *self.latest.borrow_mut() = record.clone();
        let _ = Reflect::set(&self.api, &"record".into(), &record);
        self.clean(&record);
        self.dispatch("copilot-recording-saved", &record);
        match problem {
            Some(problem) => self.notify(&format!(
                "Grabación incompleta: {problem} · Recupera los bloques guardados."
            )),
            None => self.notify("Grabación guardada localmente. Pulsa Descargar."),
        }
        if let Err(reason) = self.refresh().await {
            self.notify(&message(&reason));
        }
    }

    fn clean(&self, value: &JsValue) {
        let _ = Reflect::set(&self.api, &"active".into(), &false.into());
        let _ = Reflect::set(&self.api, &"sourcesReady".into(), &false.into());
        if let Some(run) = self.run.borrow_mut().take() {
            if let Some(media) = &run.media {
                media.set_ondataavailable(None);
                media.set_onerror(None);
                media.set_onstop(None);
                if media.state() != RecordingState::Inactive {
                    let _ = media.stop();
                }
            }
            if let Some(id) = run.timer {
                self.window.clear_interval_with_handle(id);
            }
            if let Some(id) = run.limit {
                self.window.clear_timeout_with_handle(id);
            }
            let _ = run.resolve.call1(&JsValue::UNDEFINED, value);
        }
    }

    fn pause(&self) -> Result<(), JsValue> {
        let active = self.run.borrow();
        let media = active
            .as_ref()
            .and_then(|run| run.media.as_ref())
            .ok_or_else(|| error("No hay grabación activa"))?;
        match media.state() {
            RecordingState::Recording => media.pause(),
            RecordingState::Paused => media.resume(),
            _ => Ok(()),
        }
    }

    async fn refresh(&self) -> Result<(), JsValue> {
        let mut records: Vec<_> = self.store.list().await?.iter().collect();
        records.sort_by_key(|record| std::cmp::Reverse(text(record, "startedAt")));
        self.history.set_text_content(None);
        for record in &records {
            let option = self.document.create_element("option")?;
            option.set_attribute("value", &text(record, "id"))?;
            option.set_text_content(Some(&format!(
                "{} · {} · {} bloques",
                text(record, "startedAt"),
                text(record, "status"),
                field(record, "chunks").as_f64().unwrap_or_default()
            )));
            self.history.append_child(&option)?;
        }
        let latest = text(&field(&self.api, "record"), "id");
        if records.iter().any(|record| text(record, "id") == latest) {
            self.history.set_value(&latest);
        }
        *self.records.borrow_mut() = records;
        Ok(())
    }

    async fn download(&self) -> Result<(), JsValue> {
        if self.run.borrow().is_some() {
            return Err(error("Detén y guarda antes de descargar."));
        }
        let id = self.history.value();
        let current = self.latest.borrow().clone();
        let record = if text(&current, "id") == id {
            current
        } else {
            self.records
                .borrow()
                .iter()
                .find(|record| text(record, "id") == id)
                .cloned()
                .unwrap_or(JsValue::UNDEFINED)
        };
        self.store.download(&self.window, &record).await?;
        self.notify("Descarga iniciada; respaldo local conservado.");
        Ok(())
    }

    fn dispatch(&self, name: &str, detail: &JsValue) {
        let init = CustomEventInit::new();
        init.set_detail(detail);
        if let Ok(event) = CustomEvent::new_with_event_init_dict(name, &init) {
            let _ = self.window.dispatch_event(&event);
        }
    }
}

fn live_tracks(stream: &JsValue, audio: bool) -> Vec<MediaStreamTrack> {
    let Some(stream) = stream.dyn_ref::<MediaStream>() else {
        return Vec::new();
    };
    let tracks = if audio {
        stream.get_audio_tracks()
    } else {
        stream.get_video_tracks()
    };
    tracks
        .iter()
        .filter_map(|track| track.dyn_into::<MediaStreamTrack>().ok())
        .filter(|track| track.ready_state() == MediaStreamTrackState::Live)
        .collect()
}

pub fn install(window: &Window) -> Result<(), JsValue> {
    let Some(document) = window.document() else {
        return Ok(());
    };
    let Some(panel) = document.get_element_by_id("screen-recording-panel") else {
        return Ok(());
    };
    if !field(window, "copilotScreenRecorder").is_undefined() {
        return Ok(());
    }
    let control = |id| {
        document
            .get_element_by_id(id)
            .ok_or_else(|| error("Control de grabación ausente"))
    };
    let api = object(&[("active", false.into()), ("silenceAssistant", false.into())])?;
    let state = Rc::new(Recorder {
        window: window.clone(),
        document: document.clone(),
        status: control("rec-status")?,
        history: control("rec-history")?.dyn_into()?,
        api: api.clone(),
        store: RecordingStore::new(window),
        prepared: RefCell::new(None),
        run: RefCell::new(None),
        latest: RefCell::new(JsValue::UNDEFINED),
        records: RefCell::new(Vec::new()),
        busy: Cell::new(false),
    });
    for (method, starts) in [("start", true), ("stop", false)] {
        let state = state.clone();
        let callback = Closure::<dyn FnMut() -> Promise>::new(move || {
            let state = state.clone();
            future_to_promise(async move {
                if starts {
                    state.start().await
                } else {
                    state.stop().await
                }
            })
        })
        .into_js_value();
        Reflect::set(&api, &method.into(), &callback)?;
    }
    let prepare = state.clone();
    let callback = Closure::<dyn FnMut() -> Promise>::new(move || {
        let result = prepare.prepare();
        future_to_promise(async move { result.map(|()| JsValue::UNDEFINED) })
    })
    .into_js_value();
    Reflect::set(&api, &"prepare".into(), &callback)?;
    let pause = state.clone();
    let callback =
        Closure::<dyn FnMut() -> Result<(), JsValue>>::new(move || pause.pause()).into_js_value();
    Reflect::set(&api, &"pause".into(), &callback)?;
    let release = state.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        if release.run.borrow().is_none() {
            release.prepared.borrow_mut().take();
            let _ = Reflect::set(&release.api, &"sourcesReady".into(), &false.into());
        }
    })
    .into_js_value();
    Reflect::set(&api, &"release".into(), &callback)?;
    for (id, action) in [
        ("rec-prepare", 0),
        ("rec-start", 1),
        ("rec-pause", 2),
        ("rec-stop", 3),
        ("rec-download", 4),
        ("rec-refresh", 5),
    ] {
        let state = state.clone();
        let button = control(id)?;
        listen(&button, "click", move |_| {
            if state.busy.replace(true) {
                return;
            }
            let state = state.clone();
            spawn_local(async move {
                let result = match action {
                    0 => state.prepare(),
                    1 => {
                        async {
                            state.start().await?;
                            state.notify("Grabando pantalla + micrófono + reunión.");
                            state.refresh().await
                        }
                        .await
                    }
                    2 => state.pause(),
                    3 => {
                        async {
                            state.stop().await?;
                            state.refresh().await
                        }
                        .await
                    }
                    4 => state.download().await,
                    _ => state.refresh().await,
                };
                if let Err(reason) = result {
                    state.notify(&message(&reason));
                }
                state.busy.set(false);
            });
        })?;
    }
    let resets = state.clone();
    listen(window, "copilot-event", move |event| {
        if field(&field(&event, "detail"), "reset").is_truthy() && resets.run.borrow().is_some() {
            resets.notify("Cambió la reunión: finalizando grabación anterior.");
            resets.request_stop();
        }
    })?;
    let unload = state.clone();
    listen(window, "beforeunload", move |event| {
        if unload.run.borrow().is_some() {
            event.prevent_default();
            if let Some(event) = event.dyn_ref::<BeforeUnloadEvent>() {
                event.set_return_value("");
            }
        }
    })?;
    let hide = state.clone();
    listen(window, "pagehide", move |_| {
        hide.request_stop();
        hide.prepared.borrow_mut().take();
    })?;
    Reflect::set(window, &"copilotScreenRecorder".into(), &api)?;
    if let Some(host) = document.get_element_by_id("cw-settings-host") {
        host.append_child(&panel)?;
    }
    spawn_local(async move {
        if let Err(reason) = state.refresh().await {
            state.notify(&message(&reason));
        }
    });
    Ok(())
}

fn listen(
    target: &EventTarget,
    name: &str,
    handler: impl FnMut(Event) + 'static,
) -> Result<(), JsValue> {
    let callback = Closure::<dyn FnMut(Event)>::new(handler).into_js_value();
    target.add_event_listener_with_callback(name, callback.unchecked_ref())
}

fn object(fields: &[(&str, JsValue)]) -> Result<Object, JsValue> {
    let object = Object::new();
    for (name, value) in fields {
        Reflect::set(&object, &(*name).into(), value)?;
    }
    Ok(object)
}

fn array(items: &[JsValue]) -> Array {
    items.iter().collect()
}
fn call(target: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let method: Function = Reflect::get(target, &name.into())?.dyn_into()?;
    method.apply(target, &array(args))
}
fn field(value: &JsValue, name: &str) -> JsValue {
    Reflect::get(value, &name.into()).unwrap_or(JsValue::UNDEFINED)
}
fn text(value: &JsValue, name: &str) -> String {
    field(value, name).as_string().unwrap_or_default()
}
fn error(message: &str) -> JsValue {
    JsError::new(message).into()
}
fn message(reason: &JsValue) -> String {
    field(reason, "message")
        .as_string()
        .or_else(|| reason.as_string())
        .unwrap_or_else(|| "No se pudo completar la grabación.".into())
}
