mod accounts;
use super::*;
use gpui::Div;
pub(crate) fn t(es: &'static str, en: &'static str) -> &'static str {
    if i18n::english() { en } else { es }
}
impl Demo {
    fn sound_preferences(&self, cx: &Context<Self>) -> Div {
        let mut v = stack();
        #[cfg(target_os = "macos")]
        {
            v = v.child(
                card("mic", t("Entrada de audio", "Audio input"))
                    .child(self.audio_inputs(cx))
                    .child(self.input_meter(cx))
                    .child(note(t(
                        "Para cambiar de micrófono, abre Ajustes del Sistema → Sonido → Entrada.",
                        "To change the microphone, open System Settings → Sound → Input.",
                    )))
                    .child(
                        button("input-settings")
                            .child(t("Abrir Sonido", "Open Sound"))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.open_url(
                                    "x-apple.systempreferences:com.apple.Sound-Settings.extension",
                                )
                            })),
                    ),
            );
        }
        v.child(card("sound",t("Voz del asistente","Assistant voice"))
.child(note(t("Realtime envía texto a OpenAI y puede generar costos.","Realtime sends text to OpenAI and may incur charges.")))
.child(div().flex().flex_wrap().gap_2()
.children([("local","Kokoro · Local"),("realtime","OpenAI · Realtime")].into_iter().map(|(mode,label)|choice(self.settings_scroll.button(mode,cx),label,(mode=="realtime")==self.voice_realtime).child(label).on_click(cx.listener(move|this,_,_,cx|{if this.voice_realtime!=(mode=="realtime"){this.set_voice_mode(mode,"marin",cx)}})))))
.when(!self.voice_realtime,|v|v
                    .child(div().flex().flex_wrap().gap_1().children([("em_alex","Alex"),("ef_dora","Dora"),("em_santa","Santa")].into_iter().map(|(value,label)|self.model_option("kokoroVoice",value,label,cx))))
.child(t("Velocidad de lectura","Reading speed"))
.child(div().flex().flex_wrap().gap_2().children([("0.8","0.8×"),("1.0","1×"),("1.15","1.15×"),("1.2","1.2×")].into_iter().map(|(speed,label)|self.model_option("kokoroSpeed",speed,label,cx))))
.child(note(t("Prueba la selección con el servicio local de Kokoro activo.","Preview your selection while the local Kokoro service is running."))))
.when(self.voice_realtime, |v| v
                    .child(crate::i18n::text("Idioma de salida"))
                    .child(div().w_full().max_w(px(600.)).flex().flex_wrap().gap_1().children([("es",crate::i18n::text("Español")),("en","English"),("pt","Português"),("fr","Français"),("de","Deutsch")].into_iter().map(|(lang,label)| {let active=self.voice_language==lang;choice(self.settings_scroll.button(label, cx), label, active).on_click(cx.listener(move |this,_,_,cx|this.set_voice_language(lang,cx))).child(label)})))
                    .child(div().w_full().max_w(px(600.)).min_w(px(0.)).flex().flex_wrap().gap_1().children([("realtime","marin","Marin"),("realtime","cedar","Cedar"),("realtime","alloy","Alloy"),("realtime","ash","Ash"),("realtime","ballad","Ballad"),("realtime","coral","Coral"),("realtime","echo","Echo"),("realtime","sage","Sage"),("realtime","shimmer","Shimmer"),("realtime","verse","Verse")].into_iter().map(|(mode,voice,label)| {let selected=(mode=="realtime")==self.voice_realtime && (mode=="local" || self.voice_choice==voice); self.settings_scroll.button(label, cx).aria_label(label).p_2().bg(rgb(if selected {theme::ACCENT} else {theme::CONTROL})).text_color(rgb(if selected {theme::CANVAS} else {theme::TEXT})).rounded_lg().cursor_pointer().on_click(cx.listener(move |this,_,_,cx|this.set_voice_mode(mode,voice,cx))).child(label)})))
                    .child(crate::i18n::text("Tono y personalidad"))
                    .child(div().flex().flex_wrap().gap_1().children(voice_style::TONES.iter().enumerate().map(|(index,(prompt,label))|{let active=self.voice_personality==*prompt;let prompt=*prompt;let label=i18n::text(*label);choice(self.settings_scroll.button(("voice-tone",index), cx), label, active).on_click(cx.listener(move |this,_,_,cx|this.update_voice(json!({"personality":prompt}),cx))).child(label)})))
                    .child(div().max_w(px(600.)).whitespace_normal().text_color(rgb(theme::MUTED)).child(if self.voice_personality.is_empty(){crate::i18n::text("Personalidad: sin instrucciones adicionales").to_owned()}else{crate::ui_format!("Personalidad: {}","Personality: {}",self.voice_personality)}))
                    .child(self.settings_scroll.button("paste-voice-style", cx).aria_label(crate::i18n::text("Pegar descripción de personalidad")).p_2().rounded_lg().bg(rgb(theme::CONTROL)).cursor_pointer().on_click(cx.listener(|this,_,_,cx|{let text=cx.read_from_clipboard().and_then(|item|item.text()).unwrap_or_default();match voice_style::validate_personality(&text) {Ok(style) if !style.is_empty()=>this.update_voice(json!({"personality":style}),cx),Ok(_)=>{this.settings_message=crate::i18n::text("Copia primero una descripción de voz.").into();cx.notify();},Err(e)=>{this.settings_message=e.into();cx.notify();}}})).child(crate::i18n::text("Pegar descripción personalizada")))
                    .child(crate::i18n::text("Velocidad"))
                    .child(div().flex().flex_wrap().gap_1().children(voice_style::SPEEDS.iter().enumerate().map(|(index,(speed,label))|{let speed=*speed;let label=i18n::text(*label);let active=(self.voice_speed-speed).abs()<0.001;choice(self.settings_scroll.button(("voice-speed",index), cx), &crate::ui_format!("Velocidad {label} {speed} veces","Speed {label} {speed} times"), active).on_click(cx.listener(move |this,_,_,cx|this.update_voice(json!({"speed":speed}),cx))).child(format!("{label} · {speed}×"))})))
)
                    .child(self.settings_scroll.button("preview-voice", cx).aria_label(crate::i18n::text("Probar voz")).p_2().rounded_lg().bg(rgb(theme::CONTROL)).cursor_pointer().on_click(cx.listener(|this,_,_,cx|{if this.voice_busy{return}this.voice_busy=true;this.voice_cancel=Default::default();let cancel=this.voice_cancel.clone();this.settings_message=crate::i18n::text("Generando muestra de voz…").into();cx.notify();let port=this.port;let language=this.voice_language.clone();let local=(!this.voice_realtime).then(||json!({"voice":this.pref("kokoroVoice"),"speed":this.pref("kokoroSpeed")}));let task=cx.background_executor().spawn(async move {preview_voice(port,&language,local,&cancel)});cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{this.voice_busy=false;this.settings_message=result.unwrap_or_else(|_|t("No se pudo reproducir la muestra. Revisa el servicio de voz seleccionado.","Preview failed. Check the selected voice service.").into());cx.notify();});}).detach();})).child(crate::i18n::text("▶ Probar voz"))))
    }
    fn advanced(&self, cx: &Context<Self>) -> Div {
        stack()
            .child(self.pref_link(9,t("Cuentas de IA","AI accounts"),"",cx))
            .child(
                card("target", t("Proveedor de análisis", "Analysis provider")).child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            ("codex", "Codex"),
                            ("openai", "OpenAI"),
                            ("openrouter", "OpenRouter"),
                            ("ollama", "Ollama"),
                            ("cli", "CLI"),
                        ]
                        .into_iter()
                        .map(|(value, label)| self.model_option("brain", value, label, cx)),
                    ),
                ),
            )
            .child(
                card("mic", t("Rendimiento de Whisper", "Whisper performance")).child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            ("cpu", "CPU"),
                            ("cuda", "CUDA"),
                            ("auto", crate::i18n::text("Automático")),
                        ]
                        .into_iter()
                        .filter(|(v, _)| !cfg!(target_os = "macos") || *v != "cuda")
                        .map(|(value, label)| self.model_option("whisperDevice", value, label, cx)),
                    ),
                ),
            )
            .child(
                card(
                    "paste",
                    t("Resumen de notificaciones", "Notification summaries"),
                )
                .child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            ("codex", crate::i18n::text("Avisos: Codex")),
                            ("openai", crate::i18n::text("Avisos: OpenAI")),
                            ("openrouter", crate::i18n::text("Avisos: OpenRouter")),
                            ("ollama", crate::i18n::text("Avisos: Ollama")),
                        ]
                        .into_iter()
                        .map(|(value, label)| {
                            choice(
                                self.settings_scroll.button(label, cx),
                                label,
                                self.notice_provider == value,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_notice_provider(value, cx)
                            }))
                            .child(label)
                        }),
                    ),
                )
                .when(!self.notice_catalog.is_empty(), |panel| {
                    panel.child(
                        div()
                            .flex()
                            .h(px(150.))
                            .child(
                                div()
                                    .id("notice-models")
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.models_scroll.scroll)
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .children(self.notice_catalog.iter().enumerate().map(
                                        |(index, model)| {
                                            let chosen = model.clone();
                                            let provider = self.notice_provider.clone();
                                            self.models_scroll
                                                .button(("notice-model", index), cx)
                                                .aria_label(chosen.clone())
                                                .flex_shrink_0()
                                                .bg(rgb(theme::CANVAS))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_notice_model(
                                                        provider.clone(),
                                                        chosen.clone(),
                                                        cx,
                                                    )
                                                }))
                                                .child(model.clone())
                                        },
                                    )),
                            )
                            .child(
                                self.models_scroll
                                    .scrollbar(crate::i18n::text("Desplazar modelos de avisos")),
                            ),
                    )
                }),
            )
    }
    fn transcription_preferences(&self, cx: &Context<Self>) -> Div {
        card("mic",t("Servicio de transcripción","Transcription service"))
                    .child(div().flex().flex_wrap().gap_1().children([("whisper",crate::i18n::text("Whisper local")),("realtime",crate::i18n::text("Realtime · transcripción"))].into_iter().map(|(value,label)|self.model_option("transcriptionMode",value,label,cx))))

.when(self.pref("transcriptionMode")=="realtime",|v|v.child(div().id("lang-active").debug_selector(||"realtime-languages".into())).child(note(t("El audio se envía a OpenAI y puede generar costos.","Audio is sent to OpenAI and may incur charges.")))
                    .child(crate::i18n::text("Idiomas esperados en la reunión · Realtime"))
                    .child(div().flex().flex_wrap().gap_1().children(transcription_languages::OPTIONS.iter().enumerate().map(|(index,(code,label))|{let code=*code;let label=i18n::text(*label);let chosen=self.models["realtimeLanguages"]["saved"].as_str().or_else(||self.models["realtimeLanguages"]["active"].as_str()).unwrap_or("auto")==code;choice(self.settings_scroll.button(("transcription-language",index), cx), label, chosen).on_click(cx.listener(move |this,_,_,cx|this.save_setting("realtimeLanguages",code,cx))).child(label)})))
                    .child(div().text_color(rgb(theme::MUTED)).whitespace_normal().child(crate::i18n::text("El idioma de entrada es independiente de la voz. Reinicia la app para aplicarlo.")))
)
.when(self.pref("transcriptionMode")=="whisper",|v|v.child(note(t("Whisper procesa el audio en el equipo. Activa la transcripción al preparar la reunión.","Whisper runs on this device. Enable transcription when preparing your meeting."))))
    }
}

#[derive(Default)]
pub(crate) struct Preferences {
    pub(crate) tab: usize,
    menu: bool,
    checking: bool,
    measuring: bool,
    level: Option<i32>,
    guide: bool,
    accounts:accounts::Accounts,
}
fn sections() -> [(&'static str, &'static str, &'static str); 10] {
    [
        ("home", "home", t("General", "General")),
        ("ai", "spark", t("Inteligencia artificial", "AI assistant")),
        ("sound", "sound", t("Audio y voz", "Audio and voice")),
        ("text", "mic", t("Transcripción", "Transcription")),
        ("apps", "link", t("Integraciones", "Integrations")),
        ("privacy", "lock", t("Privacidad", "Privacy")),
        ("keys", "keys", t("Atajos", "Shortcuts")),
        ("storage", "disk", t("Almacenamiento", "Storage")),
        ("more", "\u{e713}", t("Avanzado", "Advanced")),
        ("accounts","link",t("Cuentas de IA","AI accounts")),
    ]
}
fn stack() -> Div {
    div().flex().flex_col().gap_4().min_w_0().flex_shrink_0()
}
fn card(icon: &'static str, title: &'static str) -> Div {
    theme::card().gap_3().child(theme::section(icon, title))
}
fn note(s: impl Into<String>) -> Div {
    div()
        .text_sm()
        .whitespace_normal()
        .text_color(rgb(theme::MUTED))
        .child(s.into())
}
fn provider_name(id: &str) -> &'static str {
    match id {
        "codex" => "Codex",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "cli" => "CLI",
        "ollama" => "Ollama",
        "whisper" => "Whisper",
        "realtime" => "Realtime",
        _ => "—",
    }
}
fn available(v: &Value, id: &str) -> bool {
    v["options"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["id"] == id && item["available"] == true)
    })
}
impl Demo {
    fn pref(&self, key: &str) -> &str {
        let v = &self.models[key];
        v["saved"]
            .as_str()
            .or_else(|| v["active"].as_str())
            .unwrap_or("")
    }
    pub(crate) fn show_setup(&mut self, cx: &mut Context<Self>) {
        self.open_pref(0, cx);
        self.prefs.guide = true;
    }
    pub(crate) fn open_pref(&mut self, index: usize, cx: &mut Context<Self>) {
        self.prefs.tab = index;
        self.prefs.menu = false;
        self.prefs.guide = false;
        self.clear_account_input();
        self.settings_scroll.scroll.set_offset(Default::default());
        self.settings_message.clear();
        if index==9 && !cfg!(test){self.account_action("status","",cx)}
        cx.notify()
    }
    fn profile(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.prefs.checking {
            return;
        }
        if !self.server_online {
            self.settings_message = t(
                "Esperando conexión con la app. Vuelve a intentarlo.",
                "Waiting for the app. Try again.",
            )
            .into();
            cx.notify();
            return;
        }
        let port = self.port;
        self.prefs.checking = true;
        self.settings_message = t("Comprobando conexión…", "Checking connection…").into();
        cx.notify();
        let model = self.pref("ollama").to_string();
        let task = cx.background_executor().spawn(async move {
            if id == "ollama" {
                let response = request(port, "GET", "/settings/catalog?provider=ollama", None)?;
                Ok::<_, String>(
                    response["models"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|m| m == &model)),
                )
            } else {
                Ok(available(&request(port, "GET", "/brain", None)?, id))
            }
        });
        cx.spawn(async move|this,cx|{
let result=task.await;let _=this.update(cx,|this,cx|{
this.prefs.checking=false;
if this.page!=Page::Settings||this.prefs.tab!=1{return}
if let Ok(true)=result{
if this.pref("brain")==id{this.settings_message=t("Conexión disponible.","Connection available.").into()}
else{this.save_setting("brain",id,cx)}
}else{
this.settings_message=match (result,id){
(Err(_),_)=>t("No se pudo comprobar la conexión. Revisa el servicio e inténtalo de nuevo.","Cannot check connection. Check the service and retry."),
(_,"codex")=>t("Conecta ChatGPT en Cuentas de IA y vuelve a intentarlo.","Connect ChatGPT in AI accounts and try again."),
(_,"ollama")=>t("Revisa si Ollama está en ejecución y el modelo está instalado.","Check that Ollama is running and the model is installed."),
_=>t("Conecta OpenAI en Cuentas de IA.","Connect OpenAI under AI accounts.")}.into()}
cx.notify()
});}).detach();
    }
    fn analysis_profiles(&self, narrow: bool, cx: &Context<Self>) -> Div {
        stack().child(note(t("Elige quién analiza los textos de tus reuniones. La voz, la transcripción y los avisos se configuran por separado.","Choose how meeting text is analyzed. Voice, transcription and notifications have separate settings.")))
.child(div().flex().when(narrow,|v|v.flex_col()).gap_3().children([
("ollama","lock",t("Local","Local"),t("Usa el servicio Ollama configurado en tu equipo.","Use Ollama on your device."),theme::HINT),
("codex","spark",t("Equilibrado","Balanced"),t("Usa tu sesión de Codex y los límites de tu plan.","Uses your Codex sign-in and plan limits."),theme::VIOLET),
("openai","target",t("Avanzado","Advanced"),t("Envía texto a la API de OpenAI. Se cobra por uso.","Send text to the OpenAI API. Usage charges apply."),0xc2a5ff)
].into_iter().map(|(id,icon,label,desc,color)|{
let selected=self.pref("brain")==id;
self.settings_scroll.button(("profile",if id=="codex"{1usize}else if id=="ollama"{0}else{2}),cx).debug_selector(move||format!("profile-{id}")).aria_label(label).aria_selected(selected)
.when(!narrow,|v|v.flex_1()).min_w_0().flex().flex_col().gap_2().p_4().rounded_xl()
.bg(rgb(if selected{theme::SELECTED}else{theme::SURFACE})).border_color(rgb(if selected{theme::ACCENT}else{theme::EDGE})).hover(|v|v.border_color(rgb(color)))
.child(div().flex().items_center().justify_between().child(div().rounded_lg().bg(rgb(theme::CANVAS)).p_2().child(theme::icon(icon).size(px(20.)).text_color(rgb(color)))).when(selected,|v|v.child(theme::icon("check").text_color(rgb(theme::ACCENT)))))
.child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(px(16.)).child(label)).child(note(desc)).child(div().flex_1())
.child(div().text_sm().text_color(rgb(color)).child(provider_name(id)))
.on_click(cx.listener(move|this,_,_,cx|this.profile(id,cx)))
})))
.child(self.current_settings(cx))
.child(self.pref_link(9,t("Cuentas de IA","AI accounts"),"",cx))
    }
    fn pref_link(
        &self,
        idx: usize,
        label: &'static str,
        value: &'static str,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.settings_scroll
            .button(gpui::SharedString::from(format!("pref-link-{label}")), cx)
            .aria_label(label)
            .bg(rgb(theme::SURFACE))
            .border_color(rgb(theme::SURFACE))
            .py_3()
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .child(theme::icon(sections()[idx].1))
            .child(div().flex_1().min_w_0().whitespace_normal().child(label))
            .child(note(value))
            .child(theme::icon("arrow"))
            .on_click(cx.listener(move |this, _, _, cx| this.open_pref(idx, cx)))
    }
    fn current_settings(&self, cx: &Context<Self>) -> Div {
        let active = |k: &str| provider_name(self.models[k]["active"].as_str().unwrap_or(""));
        card("target", t("En uso ahora", "In use now"))
            .gap_1()
            .child(self.pref_link(
                if self.prefs.tab == 1 { 8 } else { 1 },
                t("Análisis de reuniones", "Meeting analysis"),
                active("brain"),
                cx,
            ))
            .child(self.pref_link(
                3,
                t("Transcripción", "Transcription"),
                active("transcriptionMode"),
                cx,
            ))
            .child(self.pref_link(
                2,
                t("Voz del asistente", "Assistant voice"),
                if self.voice_realtime {
                    "Realtime"
                } else {
                    "Kokoro"
                },
                cx,
            ))
    }
    fn overview(&self, cx: &Context<Self>) -> Div {
        stack()
            .child(
                theme::card()
                    .bg(rgb(theme::SELECTED))
                    .border_color(rgb(0x295752))
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(t(
                                        "Prepara tu primera reunión",
                                        "Set up your first meeting",
                                    )),
                            )
                            .child(theme::signal()),
                    )
                    .child(note(t(
                        "Configura el asistente y prueba una reunión con datos de ejemplo.",
                        "Set up your assistant and try a meeting with sample data.",
                    )))
                    .child(
                        div().flex().flex_wrap().gap_2().child(
                            button("guide")
                                .debug_selector(|| "guide".into())
                                .bg(rgb(theme::ACCENT))
                                .text_color(rgb(theme::CANVAS))
                                .hover(|v| v.bg(rgb(theme::ACCENT_HOVER)))
                                .child(if self.prefs.guide {
                                    t("Cerrar guía", "Close guide")
                                } else {
                                    t("Guía de inicio", "Setup guide")
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.prefs.guide = !this.prefs.guide;
                                    cx.notify()
                                })),
                        ),
                    ),
            )
            .when(self.prefs.guide, |v| {
                v.child(
                    card("check", t("Primeros pasos", "First steps"))
                        .child(self.pref_link(
                            1,
                            t("1. Elige el asistente", "1. Choose an assistant"),
                            "",
                            cx,
                        ))
                        .child(self.pref_link(
                            2,
                            t("2. Revisa el audio", "2. Check your audio"),
                            "",
                            cx,
                        ))
                        .child(self.pref_link(
                            4,
                            t("3. Añade tu calendario", "3. Add your calendar"),
                            "",
                            cx,
                        )),
                )
                .child(self.readiness_panel(cx))
            })
            .child(self.tray_settings(cx))
            .child(self.current_settings(cx))
            .child(
                card("\u{e774}", t("Idioma de la aplicación", "App language")).child(
                    div().flex().gap_2().children(
                        [(false, "Español"), (true, "English")]
                            .into_iter()
                            .map(|(en, label)| {
                                choice(button(label), label, en == i18n::english())
                                    .child(label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if i18n::select(en).is_err() {
                                            this.settings_message = t(
                                                "No se pudo guardar el idioma.",
                                                "Could not save language.",
                                            )
                                            .into()
                                        }
                                        cx.refresh_windows();
                                        cx.notify()
                                    }))
                            }),
                    ),
                ),
            )
    }
    fn pref_body(&self, narrow: bool, cx: &Context<Self>) -> Div {
        match self.prefs.tab{
0=>self.overview(cx),
9=>self.accounts_view(cx),
1=>self.analysis_profiles(narrow,cx),
2=>self.sound_preferences(cx),
3=>self.transcription_preferences(cx),
4=>self.web_settings(cx),
5=>stack().child(card("lock",t("Datos de reuniones","Meeting data"))
.child(note(t("Pide permiso antes de grabar. El audio y la transcripción local se guardan en este equipo. El audio de una app puede incluir otras ventanas de esa aplicación.","Ask before recording. Recordings and local transcripts stay on this device. App audio may include other windows.")))
.child(self.pref_link(2,t("Revisar entradas de audio","Review audio inputs"),"",cx)))
.child(card("link",t("Servicios externos","External services")).child(note(t("El análisis en la nube puede compartir pautas y transcripciones. Realtime envía audio o texto a OpenAI. Los avisos tienen su propio proveedor.","Cloud analysis may share agendas and transcripts. Realtime sends audio or text to OpenAI. Notifications use a separate provider.")))
.child(self.pref_link(1,t("Análisis de reuniones","Meeting analysis"),"",cx)).child(self.pref_link(8,t("Proveedor de avisos","Notification provider"),"",cx)))
.child(card("lock",t("Acceso al calendario","Calendar access")).child(note(t("La sincronización web solo lee eventos. Desconecta una cuenta para quitarla del equipo.","Web sync only reads events. Disconnect an account to remove it from this device."))).child(self.pref_link(4,t("Gestionar cuentas","Manage accounts"),"",cx))),
6=>card("keys",t("Navegación","Navigation")).children([(t("Buscar","Search"),if cfg!(target_os="macos"){"⌘ K"}else{"Ctrl K"}),(t("Avanzar","Next control"),"Tab"),(t("Retroceder","Previous control"),"Shift Tab"),(t("Cerrar selector de captura","Close capture picker"),"Esc")].into_iter().map(|(label,key)|div().flex().items_center().justify_between().py_2().child(label).child(div().bg(rgb(theme::CONTROL)).rounded_md().px_2().py_1().child(key)))),
7=>{
let v=card("disk",t("Grabaciones locales","Local recordings")).child(note(t("Comprueba el espacio disponible y el permiso de escritura antes de grabar.","Check free space and write access before recording.")));
#[cfg(target_os="macos")]
let v=v.child(self.storage_button(cx));
v.child(div().flex().child(button("recordings-folder").child(t("Mostrar carpeta","Show folder")).on_click(cx.listener(|_,_,_,cx|cx.reveal_path(&pilot_profile().join("recordings"))))))
},
_=>self.advanced(cx)
}
    }
    pub(crate) fn preferences_view(&self, w: &Window, cx: &Context<Self>) -> Div {
        let small = w.viewport_size().width < px(990.);
        let narrow = w.viewport_size().width < px(1120.);
        let (_, icon, label) = sections()[self.prefs.tab];
        let restart = self.models.as_object().is_some_and(|m| {
            m.values()
                .any(|v| v["saved"].is_string() && v["saved"] != v["active"])
        });
        let menu = div()
            .id("pref-navigation")
            .overflow_y_scroll()
            .min_h_0()
            .when(small, |v| v.max_h(px(205.)))
            .when(!small, |v| v.w(px(203.)).flex_shrink_0().h_full())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_xl()
                    .bg(rgb(theme::RAIL))
                    .children(sections().into_iter().enumerate().map(
                        |(idx, (name, icon, title))| {
                            let selected = self.prefs.tab == idx;
                            button(("pref", idx))
                                .debug_selector(move || format!("pref-{name}"))
                                .aria_selected(selected)
                                .aria_label(title)
                                .flex_shrink_0()
                                .py_2()
                                .px_2()
                                .flex()
                                .items_center()
                                .gap_2()
                                .bg(rgb(if selected {
                                    theme::SELECTED
                                } else {
                                    theme::RAIL
                                }))
                                .border_color(rgb(if selected { 0x295752 } else { theme::RAIL }))
                                .text_color(rgb(if selected { theme::HINT } else { theme::TEXT }))
                                .child(theme::icon(icon).text_color(rgb(if selected {
                                    theme::HINT
                                } else {
                                    theme::MUTED
                                })))
                                .child(title)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.open_pref(idx, cx)),
                                )
                        },
                    )),
            );
        div().min_h_0().flex_1().flex().flex_col().gap_3()
.child(div().text_2xl().font_weight(gpui::FontWeight::BOLD).child(t("Configuración","Settings")))
.child(div().flex_1().min_h_0().flex().gap_3().when(small,|v|v.flex_col().child(button("pref-menu").debug_selector(||"pref-menu".into()).flex().items_center().gap_2().child(theme::icon(icon)).child(label).child(div().flex_1()).child(theme::icon("down")).on_click(cx.listener(|this,_,_,cx|{this.prefs.menu=!this.prefs.menu;cx.notify()}))))
.when(!small||self.prefs.menu,|v|v.child(menu))
.child(div().flex_1().min_w_0().min_h_0().flex().gap_1().max_w(px(980.))
.child(div().id("settings-panel").flex_1().min_w_0().h_full().overflow_y_scroll().track_scroll(&self.settings_scroll.scroll)
.child(stack().p_1().pb_6().when(!small,|v|v.child(div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD).child(label)))
.when(restart,|v|v.child(note(t("Hay cambios pendientes. Reinicia la aplicación para aplicarlos.","Restart the app to apply pending changes.")).text_color(rgb(theme::WARNING))))
.when(!self.model_status.is_empty(),|v|v.child(note(self.model_status.clone())))
.when(!self.settings_message.is_empty(),|v|v.child(note(i18n::status(&self.settings_message)).text_color(rgb(theme::HINT))))
.child(self.pref_body(narrow,cx))))
.child(self.settings_scroll.scrollbar(t("Desplazar configuración","Scroll settings")))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_requires_its_own_connection() {
        let v =
            json!({"options":[{"id":"codex","available":true},{"id":"openai","available":false}]});
        assert!(available(&v, "codex"));
        assert!(!available(&v, "openai"));
        assert!(!available(&Value::Null, "codex"));
    }
    #[test]
    fn settings_navigation_and_conditional_fields() {
        let mut app = gpui::TestAppContext::single();
        let (view, cx) = app.add_window_view(|_, cx| {
            let mut d = crate::gpui_interaction_tests::fixture_demo(cx);
            d.page = Page::Settings;
            d.models = json!({"brain":{"active":"codex"},"transcriptionMode":{"active":"whisper"}});
            d
        });
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.update(|w, a| w.draw(a).clear(a));
        for (idx, id) in [
            "pref-home",
            "pref-ai",
            "pref-sound",
            "pref-text",
            "pref-apps",
            "pref-privacy",
            "pref-keys",
            "pref-storage",
            "pref-more",
            "pref-accounts",
        ]
        .into_iter()
        .enumerate()
        {
            let r = cx.debug_bounds(id).unwrap();
            cx.simulate_click(r.center(), gpui::Modifiers::none());
            cx.update(|w, a| {
                w.draw(a).clear(a);
                assert_eq!(view.read(a).prefs.tab, idx)
            });
            match idx {
                0 => assert!(cx.debug_bounds("guide").is_some()),
                1 => {
                    for id in ["profile-ollama", "profile-codex", "profile-openai"] {
                        let b = cx.debug_bounds(id).unwrap();
                        assert!(b.right() <= px(1440.) && b.size.width > px(150.))
                    }
                }
                3 => {
                    assert!(cx.debug_bounds("realtime-languages").is_none());
                    cx.update(|w, a| {
                        view.update(a, |d, cx| {
                            d.models["transcriptionMode"]["saved"] = json!("realtime");
                            cx.notify()
                        });
                        w.draw(a).clear(a)
                    });
                    assert!(cx.debug_bounds("realtime-languages").is_some())
                }
                4 => assert!(cx.debug_bounds("import-events").is_some()),
                _ => (),
            }
        }
        cx.simulate_resize(size(px(420.), px(600.)));
        cx.update(|w, a| w.draw(a).clear(a));
        let menu = cx.debug_bounds("pref-menu").unwrap();
        assert!(menu.right() <= px(420.));
        cx.simulate_click(menu.center(), gpui::Modifiers::none());
        cx.update(|w, a| w.draw(a).clear(a));
        let r = cx.debug_bounds("pref-ai").unwrap();
        cx.simulate_click(r.center(), gpui::Modifiers::none());
        cx.update(|w, a| {
            w.draw(a).clear(a);
            assert_eq!(view.read(a).prefs.tab, 1)
        });
        assert!(cx.debug_bounds("profile-ollama").unwrap().right() <= px(420.));
    }
}

#[cfg(target_os = "macos")]
impl Demo {
    fn input_meter(&self, cx: &Context<Self>) -> Div {
        let value = self.prefs.level;
        let bars = level_bars(value.unwrap_or(0));
        let status = match value {
            Some(-1) => t(
                "Revisa el permiso de micrófono y la entrada de sonido.",
                "Check microphone permission and sound input.",
            ),
            Some(0..=103) => t(
                "Señal muy baja. Acércate al micrófono.",
                "Very low signal. Move closer to the microphone.",
            ),
            Some(32000..) => t(
                "Nivel muy alto. Baja el volumen de entrada.",
                "Very loud. Lower input volume.",
            ),
            Some(_) => t("Se detectó sonido.", "Sound detected."),
            None if self.prefs.measuring => {
                t("Habla durante tres segundos…", "Speak for three seconds…")
            }
            None => t(
                "Mide el nivel durante tres segundos sin guardar ni enviar audio.",
                "Measure input for three seconds without saving or sending audio.",
            ),
        };
        div().flex().flex_col().gap_2().child(note(status)).child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().flex().gap_1().children((0..16).map(|i| {
                    div().flex_1().h(px(12.)).rounded_sm().bg(rgb(if i >= bars {
                        theme::EDGE
                    } else if i >= 15 {
                        theme::WARNING
                    } else {
                        theme::ACCENT
                    }))
                })))
                .when(
                    !self.prefs.measuring
                        && !self.capture_ui.busy()
                        && !self.live_transcription.busy(),
                    |v| {
                        v.child(
                            button("measure-input")
                                .child(t("Probar micrófono", "Test microphone"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.prefs.measuring
                                        || this.capture_ui.busy()
                                        || this.live_transcription.busy()
                                    {
                                        return;
                                    }
                                    this.prefs.level = None;
                                    this.prefs.measuring = true;
                                    cx.notify();
                                    let task = cx.background_executor().spawn(async {
                                        let out = std::process::Command::new(
                                            crate::package_dir()?.join("meeting-capture-macos"),
                                        )
                                        .arg("--input-level")
                                        .output()
                                        .ok()?;
                                        if !out.status.success() {
                                            return None;
                                        }
                                        serde_json::from_slice::<Value>(&out.stdout).ok()?["peak"]
                                            .as_i64()
                                            .filter(|p| (0..=32768).contains(p))
                                            .map(|p| p as i32)
                                    });
                                    cx.spawn(async move |this, cx| {
                                        let peak = task.await;
                                        let _ = this.update(cx, |this, cx| {
                                            this.prefs.measuring = false;
                                            this.prefs.level = Some(peak.unwrap_or(-1));
                                            cx.notify()
                                        });
                                    })
                                    .detach()
                                })),
                        )
                    },
                ),
        )
    }
}
fn level_bars(peak: i32) -> usize {
    if peak <= 0 {
        return 0;
    }
    (16. + (peak as f32 / 32768.).log10() * 5.)
        .ceil()
        .clamp(0., 16.) as usize
}
#[test]
fn synthetic_levels() {
    assert_eq!(level_bars(-1), 0);
    assert_eq!(level_bars(0), 0);
    assert!(level_bars(200) < level_bars(15000));
    assert_eq!(level_bars(32768), 16);
}
