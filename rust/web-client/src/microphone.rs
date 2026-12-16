use js_sys::{Array, Date, Function, Object, Promise, Reflect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};
use web_sys::{
    AudioContext, Document, Element, Event, HtmlButtonElement, HtmlMeterElement, HtmlOptionElement,
    HtmlSelectElement, MediaDeviceInfo, MediaDeviceKind, MediaDevices, MediaStream,
    MediaStreamConstraints, MediaStreamTrack, Window,
};

const KEY: &str = "copilot_microphone";
const DEFAULT_LABEL: &str = "Micrófono seleccionado";

struct Microphone {
    window: Window,
    document: Document,
    devices: Option<MediaDevices>,
    select: HtmlSelectElement,
    status: Element,
    level: HtmlMeterElement,
    test: HtmlButtonElement,
    selected: RefCell<String>,
    stream: RefCell<Option<MediaStream>>,
    context: RefCell<Option<AudioContext>>,
    timer: Cell<Option<i32>>,
    generation: Cell<u64>,
}

impl Microphone {
    fn status(&self, value: &str) {
        self.status.set_text_content(Some(value));
    }

    fn active_capture(&self) -> bool {
        let result = (|| {
            let capture = Reflect::get(&self.window, &"copilotCapture".into())?;
            let status = Reflect::get(&capture, &"status".into())?.dyn_into::<Function>()?;
            Reflect::get(&status.call0(&capture)?, &"microphone".into())
        })();
        result
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    fn constraints(&self) -> Result<Object, JsValue> {
        let options = Object::new();
        for key in ["echoCancellation", "autoGainControl", "noiseSuppression"] {
            Reflect::set(&options, &key.into(), &false.into())?;
        }
        let selected = self.selected.borrow();
        if !selected.is_empty() {
            let device = Object::new();
            Reflect::set(&device, &"exact".into(), &selected.as_str().into())?;
            Reflect::set(&options, &"deviceId".into(), &device)?;
        }
        Ok(options)
    }

    fn stop_preview(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.test.set_disabled(false);
        if let Some(timer) = self.timer.take() {
            self.window.clear_interval_with_handle(timer);
        }
        if let Some(stream) = self.stream.take() {
            stop_stream(&stream);
        }
        if let Some(context) = self.context.take()
            && let Ok(closed) = context.close()
        {
            spawn_local(async move {
                let _ = JsFuture::from(closed).await;
            });
        }
        self.level.set_value(0.0);
    }

    fn add_option(&self, value: &str, label: &str) -> Result<(), JsValue> {
        let option = self
            .document
            .create_element("option")?
            .dyn_into::<HtmlOptionElement>()?;
        option.set_value(value);
        option.set_text_content(Some(label));
        self.select.append_child(&option)?;
        Ok(())
    }

    async fn refresh(&self) -> Result<(), JsValue> {
        let Some(devices) = &self.devices else {
            return Ok(());
        };
        let available = JsFuture::from(devices.enumerate_devices()?)
            .await?
            .dyn_into::<Array>()?;
        self.select.set_text_content(None);
        self.add_option("", "Predeterminado del sistema")?;
        let selected = self.selected.borrow();
        let mut found = selected.is_empty();
        for item in available.iter() {
            let device = item.dyn_into::<MediaDeviceInfo>()?;
            if device.kind() != MediaDeviceKind::Audioinput {
                continue;
            }
            let id = device.device_id();
            let name = device.label();
            found |= id == *selected;
            self.add_option(
                &id,
                if name.is_empty() {
                    "Micrófono (autoriza acceso para ver nombre)"
                } else {
                    &name
                },
            )?;
        }
        if !found {
            self.add_option(&selected, "Micrófono guardado no disponible")?;
            self.status("El micrófono elegido no está disponible. Conéctalo o elige otro.");
        }
        self.select.set_value(&selected);
        Ok(())
    }

    async fn preview(self: Rc<Self>) -> Result<(), JsValue> {
        if self.active_capture() {
            return Err(
                JsError::new("Pausa la reunión antes de probar o cambiar el micrófono.").into(),
            );
        }
        self.stop_preview();
        let generation = self.generation.get();
        self.test.set_disabled(true);
        if let Err(error) = self.clone().start_preview(generation).await
            && generation == self.generation.get()
        {
            self.stop_preview();
            return Err(error);
        }
        Ok(())
    }

    async fn start_preview(self: Rc<Self>, generation: u64) -> Result<(), JsValue> {
        let devices = self
            .devices
            .as_ref()
            .ok_or_else(|| JsError::new("El navegador no permite acceder al micrófono."))?;
        let constraints = MediaStreamConstraints::new();
        constraints.set_audio(self.constraints()?.as_ref());
        let stream = JsFuture::from(devices.get_user_media_with_constraints(&constraints)?)
            .await?
            .dyn_into::<MediaStream>()?;
        if generation != self.generation.get() {
            stop_stream(&stream);
            return Ok(());
        }
        self.stream.replace(Some(stream.clone()));
        let track = stream
            .get_audio_tracks()
            .get(0)
            .dyn_into::<MediaStreamTrack>()?;
        let label = track.label();
        self.status(&format!(
            "Probando: {}. Habla: la barra debe moverse. Prueba local de 8 segundos; no se envía audio.",
            label_or(&label, DEFAULT_LABEL)
        ));
        self.refresh().await?;
        if generation != self.generation.get() {
            return Ok(());
        }
        let context = AudioContext::new()?;
        self.context.replace(Some(context.clone()));
        JsFuture::from(context.resume()?).await?;
        if generation != self.generation.get() {
            return Ok(());
        }
        let analyser = context.create_analyser()?;
        analyser.set_fft_size(256);
        let source = context.create_media_stream_source(&stream)?;
        source.connect_with_audio_node(&analyser)?;
        let mut samples = vec![0.0; analyser.fft_size() as usize];
        let mut detected = false;
        let end = Date::now() + 8000.0;
        let controls = self.clone();
        let tick = Closure::<dyn FnMut()>::new(move || {
            if generation != controls.generation.get() {
                return;
            }
            analyser.get_float_time_domain_data(&mut samples);
            let energy = samples
                .iter()
                .map(|&sample| f64::from(sample).powi(2))
                .sum::<f64>();
            let rms = (energy / samples.len() as f64).sqrt();
            controls.level.set_value((rms * 500.0).round().min(100.0));
            detected |= rms > 0.008;
            if Date::now() >= end {
                controls.stop_preview();
                let message = if detected {
                    format!(
                        "Se detectó audio en {}.",
                        label_or(&label, "el micrófono elegido")
                    )
                } else {
                    "No se detectó señal. Revisa mute, conexión o elige otro micrófono.".to_owned()
                };
                controls.status(&message);
            }
        })
        .into_js_value();
        let timer = self
            .window
            .set_interval_with_callback_and_timeout_and_arguments_0(tick.unchecked_ref(), 100)?;
        self.timer.set(Some(timer));
        Ok(())
    }

    fn active(&self, track: MediaStreamTrack) {
        let label = track.label();
        self.status(&format!("En uso: {}", label_or(&label, DEFAULT_LABEL)));
        set_text(
            &self.document,
            "cw-mic-ready",
            &format!("Micrófono · {}", label_or(&label, "conectado")),
        );
        set_text(
            &self.document,
            "cw-active-mic",
            &format!("Micrófono: {}", label_or(&label, "seleccionado")),
        );
        self.select.set_disabled(true);
    }

    fn idle(&self) {
        self.select.set_disabled(false);
        set_text(
            &self.document,
            "cw-active-mic",
            "Micrófono · captura detenida",
        );
    }
}

fn label_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() { fallback } else { value }
}

fn set_text(document: &Document, id: &str, text: &str) {
    if let Some(element) = document.get_element_by_id(id) {
        element.set_text_content(Some(text));
    }
}

fn stop_stream(stream: &MediaStream) {
    for track in stream
        .get_tracks()
        .iter()
        .filter_map(|track| track.dyn_into::<MediaStreamTrack>().ok())
    {
        track.stop();
    }
}

fn listen(
    target: &web_sys::EventTarget,
    event: &str,
    handler: impl FnMut(Event) + 'static,
) -> Result<(), JsValue> {
    let callback = Closure::<dyn FnMut(Event)>::new(handler).into_js_value();
    target.add_event_listener_with_callback(event, callback.unchecked_ref())
}

fn report_error(controls: &Microphone, error: JsValue) {
    let message = Reflect::get(&error, &"message".into())
        .ok()
        .and_then(|value| value.as_string());
    controls.status(
        message
            .as_deref()
            .unwrap_or("No se pudo acceder al micrófono."),
    );
}

fn refreshing(controls: Rc<Microphone>, report: bool) {
    spawn_local(async move {
        if let Err(error) = controls.refresh().await
            && report
        {
            report_error(&controls, error);
        }
    });
}

fn export_microphone(controls: &Rc<Microphone>) -> Result<(), JsValue> {
    let api = Object::new();
    let constraints = Closure::<dyn FnMut() -> Result<Object, JsValue>>::new({
        let controls = controls.clone();
        move || controls.constraints()
    });
    let stop = Closure::<dyn FnMut()>::new({
        let controls = controls.clone();
        move || controls.stop_preview()
    });
    let refresh = Closure::<dyn FnMut() -> Promise>::new({
        let controls = controls.clone();
        move || {
            let controls = controls.clone();
            future_to_promise(async move { controls.refresh().await.map(|()| JsValue::UNDEFINED) })
        }
    });
    let test = Closure::<dyn FnMut() -> Promise>::new({
        let controls = controls.clone();
        move || {
            let controls = controls.clone();
            future_to_promise(async move { controls.preview().await.map(|()| JsValue::UNDEFINED) })
        }
    });
    let active = Closure::<dyn FnMut(MediaStreamTrack)>::new({
        let controls = controls.clone();
        move |track| controls.active(track)
    });
    let idle = Closure::<dyn FnMut()>::new({
        let controls = controls.clone();
        move || controls.idle()
    });
    for (key, value) in [
        ("constraints", constraints.into_js_value()),
        ("stopPreview", stop.into_js_value()),
        ("refresh", refresh.into_js_value()),
        ("test", test.into_js_value()),
        ("active", active.into_js_value()),
        ("idle", idle.into_js_value()),
    ] {
        Reflect::set(&api, &key.into(), &value)?;
    }
    Reflect::set(&controls.window, &"copilotMicrophone".into(), &api)?;
    Ok(())
}

pub fn install(window: &Window) -> Result<(), JsValue> {
    let Some(document) = window.document() else {
        return Ok(());
    };
    let Some(select) = document.get_element_by_id("cw-mic-select") else {
        return Ok(());
    };
    let by_id = |id| {
        document
            .get_element_by_id(id)
            .ok_or_else(|| JsError::new("Control de micrófono ausente"))
    };
    let status = by_id("cw-mic-status")?;
    let level = by_id("cw-mic-level")?.dyn_into::<HtmlMeterElement>()?;
    let test = by_id("cw-mic-test")?.dyn_into::<HtmlButtonElement>()?;
    let refresh = by_id("cw-mic-refresh")?;
    let selected = window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|store| store.get_item(KEY).ok().flatten())
        .unwrap_or_default();
    let controls = Rc::new(Microphone {
        window: window.clone(),
        document,
        devices: window.navigator().media_devices().ok(),
        select: select.dyn_into()?,
        status,
        level,
        test,
        selected: RefCell::new(selected),
        stream: RefCell::default(),
        context: RefCell::default(),
        timer: Cell::default(),
        generation: Cell::default(),
    });
    export_microphone(&controls)?;
    listen(&controls.select, "change", {
        let controls = controls.clone();
        move |_| {
            if controls.active_capture() {
                return;
            }
            controls.stop_preview();
            let selected = controls.select.value();
            if let Some(store) = controls.window.local_storage().ok().flatten() {
                let _ = store.set_item(KEY, &selected);
            }
            controls.selected.replace(selected);
            controls.status("Elección guardada. Pulsa Probar micrófono para comprobarla.");
        }
    })?;
    listen(&controls.test, "click", {
        let controls = controls.clone();
        move |_| {
            let controls = controls.clone();
            spawn_local(async move {
                if let Err(error) = controls.clone().preview().await {
                    report_error(&controls, error);
                }
            });
        }
    })?;
    listen(&refresh, "click", {
        let controls = controls.clone();
        move |_| refreshing(controls.clone(), true)
    })?;
    if let Some(devices) = &controls.devices {
        listen(devices, "devicechange", {
            let controls = controls.clone();
            move |_| refreshing(controls.clone(), false)
        })?;
    }
    listen(window, "pagehide", {
        let controls = controls.clone();
        move |_| controls.stop_preview()
    })?;
    refreshing(controls, true);
    Ok(())
}
