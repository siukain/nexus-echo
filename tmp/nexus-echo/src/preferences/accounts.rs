use super::*;
use std::process::{ChildStdin, Command, Stdio};

#[derive(Default)]
pub(super) struct Accounts {
    status: Value,
    busy: bool,
    login: Option<ChildStdin>,
    confirmation: Option<&'static str>,
    editing: Option<&'static str>,
    message: String,
    models: Vec<String>,
    provider: Option<&'static str>,
    offset: usize,
}
impl Accounts {
    pub(super) fn reset(&mut self) {
        self.editing = None;
        self.confirmation = None;
        if !self.busy {
            self.message.clear()
        }
    }
}
fn error(code: &str) -> &'static str {
    match code {
        "denied" => t(
            "Autorización rechazada. Verifica tu cuenta o clave.",
            "Authorization denied. Check your account or key.",
        ),
        "cancelled" => t("Inicio de sesión cancelado.", "Sign-in cancelled."),
        "browser" => t(
            "No se pudo abrir el navegador predeterminado.",
            "Could not open the default browser.",
        ),
        "timeout" => t(
            "La solicitud venció. Inténtalo de nuevo.",
            "Request expired. Try again.",
        ),
        "storage" => t(
            "Desbloquea el almacén de credenciales del sistema e inténtalo de nuevo.",
            "Unlock the system credential store and retry.",
        ),
        "conflict" => t(
            "Las claves son distintas. Conservamos ambas para que puedas revisarlas.",
            "Keys differ. Both have been preserved for review.",
        ),
        "legacy" => t(
            "Revisa el archivo de claves anterior. No se ha eliminado.",
            "Check the previous key file. It was preserved.",
        ),
        "codex_missing" => t(
            "Instala Codex para iniciar sesión con ChatGPT.",
            "Install Codex to sign in with ChatGPT.",
        ),
        "codex" => t(
            "Codex no pudo completar la operación. Revisa tu sesión y el llavero.",
            "Codex could not finish. Check sign-in and keychain access.",
        ),
        "invalid" => t(
            "Copia una clave válida de tu proveedor.",
            "Copy a valid key from your provider.",
        ),
        "limit" => t(
            "El proveedor limitó las solicitudes. Inténtalo más tarde.",
            "Provider rate limit reached. Try again later.",
        ),
        "build" => t(
            "Abre la aplicación instalada para gestionar las cuentas.",
            "Open the installed application to manage accounts.",
        ),
        _ => t(
            "No se pudo comprobar la conexión. Inténtalo de nuevo.",
            "Connection check failed. Try again.",
        ),
    }
}
fn helper(
    action: &str,
    id: &str,
    key: Option<String>,
) -> Result<(std::process::Child, ChildStdin), &'static str> {
    if cfg!(test) || std::env::var_os("GPUI_EVAL_PROFILE").is_some() {
        return Err("build");
    }
    let dir = package_dir().ok_or("build")?;
    let exe = if cfg!(windows) {
        dir.join("server-bin/pilot.exe")
    } else {
        dir.join("pilot")
    };
    let mut cmd = Command::new(exe);
    cmd.env_clear();
    desktop_environment(&mut cmd, &pilot_profile());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .arg("--desktop-account")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "build")?;
    let mut pipe = child.stdin.take().unwrap();
    if writeln!(pipe, "{}", json!({"action":action,"provider":id,"key":key})).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("network");
    }
    Ok((child, pipe))
}
fn reply(child: std::process::Child) -> Value {
    child
        .wait_with_output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| serde_json::from_slice(&out.stdout).ok())
        .unwrap_or_else(|| json!({"error":"network"}))
}
fn catalog(port: u16, id: &str) -> Result<Vec<String>, String> {
    let value = request(
        port,
        "GET",
        &format!("/settings/catalog?provider={id}"),
        None,
    )?;
    Ok(value["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(String::from))
        .collect())
}
fn model_change(provider: &str, model: &str) -> Value {
    let mut changes = json!({"brain":provider});
    if provider != "codex" {
        changes[provider] = json!(model);
        changes[format!("{provider}Deep")] = json!(model);
    }
    json!({"changes":changes})
}
impl Demo {
    pub(crate) fn clear_account_input(&mut self) {
        self.credential_key.clear();
        self.prefs.accounts.reset()
    }
    pub(super) fn account_action(
        &mut self,
        action: &'static str,
        id: &'static str,
        cx: &mut Context<Self>,
    ) {
        let a = &mut self.prefs.accounts;
        if a.busy {
            return;
        }
        if matches!(action, "logout" | "disconnect") && a.confirmation != Some(id) {
            return;
        }
        let key = (action == "save").then(|| std::mem::take(&mut self.credential_key));
        a.reset();
        let (child, pipe) = match helper(action, id, key) {
            Ok(p) => p,
            Err(e) => {
                a.message = error(e).into();
                cx.notify();
                return;
            }
        };
        a.busy = true;
        a.models.clear();
        a.provider = None;
        a.message = if action == "login" {
            a.login = Some(pipe);
            t(
                "Completa el inicio de sesión en tu navegador y vuelve a Nexus Echo.",
                "Finish sign-in in your browser and return to Nexus Echo.",
            )
        } else {
            t("Comprobando cuentas…", "Checking accounts…")
        }
        .into();
        cx.notify();
        let port = self.port;
        let task = cx.background_executor().spawn(async move {
            let result = reply(child);
            let mut status = if action == "status" {
                result.clone()
            } else {
                helper("status", "", None)
                    .map(|(c, _)| reply(c))
                    .unwrap_or_default()
            };
            if let Ok(models) = catalog(port, "ollama") {
                status["ollama"] = json!(models.len())
            }
            (result, status)
        });
        cx.spawn(async move|this,cx|{
let(result,status)=task.await;
let _=this.update(cx,|this,cx|{
let a=&mut this.prefs.accounts;
a.busy=false;a.login=None;
a.message=if let Some(e)=result["error"].as_str().or_else(||status["error"].as_str()){error(e)}
else if status["legacyError"]==true{error("legacy")}
else{match action{
"status"=>"",
"verify"=>t("El proveedor aceptó la clave.","Provider accepted the key."),
"disconnect"|"logout"=>t("Cuenta desconectada de Nexus Echo.","Account disconnected from Nexus Echo."),
"migrate"=>t("Clave verificada en el almacén del sistema y retirada del archivo anterior.","Key verified in system storage and removed from the old file."),
_=>t("Cuenta conectada. Elige el modelo para tus reuniones.","Connected. Choose a model for your meetings.")
}}.into();
a.status=status;cx.notify()
});}).detach();
    }
    fn choose_model(&mut self, id: &'static str, model: String, cx: &mut Context<Self>) {
        let a = &mut self.prefs.accounts;
        if a.busy || id != "codex" && (a.provider != Some(id) || !a.models.contains(&model)) {
            return;
        }
        a.busy = true;
        a.message = t("Guardando…", "Saving…").into();
        cx.notify();
        let port = self.port;
        let changes = model_change(id, &model);
        let task = cx.background_executor().spawn(async move {
            request(port, "POST", "/settings/models", Some(changes))?;
            request(port, "GET", "/settings/models", None)
        });
        cx.spawn(async move|this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{
let a=&mut this.prefs.accounts;a.busy=false;
a.message=match result{Ok(settings)=>{this.models=settings;t("Selección guardada para análisis y revisión. Reinicia Nexus Echo para aplicarla.","Analysis and review settings saved. Restart Nexus Echo to apply.")},Err(_)=>t("No se pudo guardar la selección.","Could not save selection.")}.into();cx.notify()
});}).detach()
    }
    fn account_models(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let a = &mut self.prefs.accounts;
        if a.busy {
            return;
        }
        a.busy = true;
        a.message = t("Buscando modelos…", "Looking up models…").into();
        a.models.clear();
        a.provider = None;
        cx.notify();
        let port = self.port;
        let task = cx
            .background_executor()
            .spawn(async move { catalog(port, id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let a = &mut this.prefs.accounts;
                a.busy = false;
                match result {
                    Ok(list) if !list.is_empty() => {
                        a.provider = Some(id);
                        a.offset = 0;
                        a.models = list;
                        a.message.clear()
                    }
                    Ok(_) => {
                        a.message = t("No hay modelos disponibles.", "No models available.").into()
                    }
                    Err(_) => a.message = t(
                        "No se pudieron consultar los modelos. Comprueba tu conexión o tu clave.",
                        "Could not load models. Check the connection or key.",
                    )
                    .into(),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn account_button(
        &self,
        id: &'static str,
        action: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.settings_scroll
            .button(
                gpui::SharedString::from(format!("account-{id}-{action}")),
                cx,
            )
            .debug_selector(move || format!("account-{id}-{action}"))
            .aria_label(label)
            .child(label)
            .when(matches!(action, "save" | "login"), |v| {
                v.bg(rgb(theme::ACCENT))
                    .text_color(rgb(theme::CANVAS))
                    .hover(|s| s.bg(rgb(theme::ACCENT_HOVER)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                match action {
                    "cancel" => {
                        this.prefs.accounts.login = None;
                        this.prefs.accounts.message = t("Cancelando…", "Cancelling…").into()
                    }
                    "forget" => {
                        this.clear_account_input();
                        this.prefs.accounts.confirmation = Some(id)
                    }
                    "back" => this.clear_account_input(),
                    "edit" => {
                        this.clear_account_input();
                        this.prefs.accounts.editing = Some(id)
                    }
                    "paste" => {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|v| v.text())
                            .unwrap_or_default();
                        let key = text.trim();
                        this.credential_key.clear();
                        if key.is_empty()
                            || key.len() > 2048
                            || !key.bytes().all(|b| (33..=126).contains(&b))
                        {
                            this.prefs.accounts.message = error("invalid").into()
                        } else {
                            this.credential_key = key.into();
                            this.prefs.accounts.message.clear()
                        }
                    }
                    "models" => this.account_models(id, cx),
                    "use" => this.choose_model(id, String::new(), cx),
                    _ => this.account_action(action, id, cx),
                }
                cx.notify()
            }))
    }
    fn account_card(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        description: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let a = &self.prefs.accounts;
        let stored = match id {
            "codex" => a.status[id] == true,
            "ollama" => a.status[id].is_number(),
            _ => a.status[id]["stored"] == true,
        };
        let legacy = a.status[id]["legacy"] == true;
        let status = if id == "ollama" {
            a.status[id]
                .as_u64()
                .map(|n| format!("{} · {n}", t("Modelos instalados", "Installed models")))
                .unwrap_or_else(|| t("Sin detectar", "Not detected").into())
        } else if stored {
            if id == "codex" {
                t("Conectado", "Connected")
            } else {
                t("Clave guardada", "Key saved")
            }
            .into()
        } else if a.status["error"].is_string() || a.status.is_null() {
            t("Sin comprobar", "Unchecked").into()
        } else {
            t("Sin conectar", "Not connected").into()
        };
        let mut body = theme::card()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(theme::section(icon, label))
                    .child(
                        div()
                            .text_sm()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(if stored {
                                theme::SELECTED
                            } else {
                                theme::CONTROL
                            }))
                            .text_color(rgb(if stored { theme::HINT } else { theme::MUTED }))
                            .child(status),
                    ),
            )
            .child(note(description));
        if a.busy {
            return body;
        }
        let b = |action, label| self.account_button(id, action, label, cx);
        let row = div().flex().flex_wrap().gap_2();
        if a.confirmation == Some(id) {
            return body.child(note(t("Se quitará el acceso local. Las solicitudes en curso pueden finalizar. Para revocar una clave, elimínala también en el proveedor.","Local access will be removed. In-flight requests may finish. Revoke keys with the provider as well."))).child(row.child(b(if id=="codex"{"logout"}else{"disconnect"},t("Confirmar desconexión","Confirm disconnect"))).child(b("back",t("Cancelar","Cancel"))));
        }
        if a.editing == Some(id) {
            return body.child(note(if self.credential_key.is_empty(){t("Copia la clave. Al guardarla se validará con el proveedor y se protegerá en el sistema.","Copy a key. Saving validates it with the provider and stores it in system credentials.")}else{t("Clave preparada ••••••••","Key ready ••••••••")}))
.child(row.child(b("paste",t("Pegar clave","Paste key"))).when(!self.credential_key.is_empty(),|v|v.child(b("save",t("Validar y guardar","Verify and save")))).child(b("back",t("Cancelar","Cancel"))));
        }
        if legacy {
            body = body
                .child(note(t(
                    "Hay una clave en el archivo anterior. Puedes moverla al almacén del sistema.",
                    "A previous key can be moved to system storage.",
                )))
                .child(
                    div()
                        .flex()
                        .child(b("migrate", t("Migrar clave", "Migrate key"))),
                )
        }
        body = body.child(
            row.when(id == "codex" && !stored, |v| {
                v.child(b(
                    "login",
                    t("Iniciar sesión con ChatGPT", "Sign in with ChatGPT"),
                ))
            })
            .when(id == "openrouter", |v| {
                v.child(b(
                    "login",
                    if stored {
                        t("Reconectar", "Reconnect")
                    } else {
                        t("Conectar OpenRouter", "Connect OpenRouter")
                    },
                ))
            })
            .when(id == "openai" || id == "openrouter", |v| {
                v.child(b(
                    "edit",
                    if stored {
                        t("Cambiar clave", "Replace key")
                    } else {
                        t("Usar clave", "Use key")
                    },
                ))
                .when(stored, |v| v.child(b("verify", t("Verificar", "Verify"))))
            })
            .when(id == "ollama" || stored && id != "codex", |v| {
                v.child(b("models", t("Elegir modelo", "Choose model")))
            })
            .when(id == "codex" && stored, |v| {
                v.child(b("use", t("Usar en reuniones", "Use for meetings")))
            })
            .when(stored && id != "ollama", |v| {
                v.child(b("forget", t("Desconectar", "Disconnect")))
            }),
        );
        if a.provider == Some(id) {
            body = body
                .child(note(t(
                    "Elige un modelo de texto compatible para las reuniones y sus revisiones.",
                    "Choose a compatible text model for meetings and reviews.",
                )))
                .children(
                    a.models
                        .iter()
                        .enumerate()
                        .skip(a.offset)
                        .take(6)
                        .map(|(i, m)| {
                            let name = m.clone();
                            self.settings_scroll
                                .button(("ai-catalog", i), cx)
                                .aria_label(name.clone())
                                .child(div().truncate().child(name.clone()))
                                .when(self.pref(id) == name, |v| v.bg(rgb(theme::SELECTED)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.choose_model(id, name.clone(), cx)
                                }))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(a.offset > 0, |v| {
                            v.child(button("prev-ai").child(t("Anterior", "Previous")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.prefs.accounts.offset =
                                        this.prefs.accounts.offset.saturating_sub(6);
                                    cx.notify()
                                }),
                            ))
                        })
                        .child(format!(
                            "{} / {}",
                            a.offset / 6 + 1,
                            a.models.len().div_ceil(6)
                        ))
                        .when(a.offset + 6 < a.models.len(), |v| {
                            v.child(button("next-ai").child(t("Siguiente", "Next")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.prefs.accounts.offset += 6;
                                    cx.notify()
                                }),
                            ))
                        }),
                )
        }
        body
    }
    pub(super) fn accounts_view(&self, cx: &Context<Self>) -> Div {
        let a = &self.prefs.accounts;
        stack().child(note(t("Conecta tus servicios para analizar reuniones. Tú eliges cuándo cambiar de proveedor.","Connect services for meeting analysis. You decide when to switch providers.")))
.when(!a.message.is_empty(),|v|v.child(note(a.message.clone()).text_color(rgb(theme::HINT))))
.child(div().flex().when(!a.busy,|v|v.child(self.account_button("all","status",t("Actualizar cuentas","Refresh accounts"),cx))).when(a.login.is_some(),|v|v.child(self.account_button("all","cancel",t("Cancelar inicio de sesión","Cancel sign-in"),cx))))
.child(self.account_card("codex","ChatGPT · Codex","spark",t("Requiere Codex instalado. La sesión es exclusiva de Nexus Echo y usa los límites de tu plan.","Requires Codex. This separate Nexus Echo session uses your plan limits."),cx))
.child(self.account_card("openrouter","OpenRouter","link",t("Autoriza una clave desde el navegador. El uso consume créditos de OpenRouter.","Authorize a key in your browser. Usage consumes OpenRouter credits."),cx))
.child(self.account_card("openai","OpenAI API","target",t("Para análisis y Realtime. La API tiene facturación independiente de ChatGPT.","For analysis and Realtime. API usage is billed separately from ChatGPT."),cx))
.child(self.account_card("ollama","Ollama","disk",t("Detecta los modelos instalados cuando Ollama está en ejecución.","Detect installed models while Ollama is running."),cx))
    }
}
#[test]
fn selected_model_covers_both_tasks() {
    let data = model_change("openrouter", "org/example");
    assert_eq!(data["changes"]["openrouterDeep"], "org/example");
    assert_eq!(data["changes"]["brain"], "openrouter");
    assert!(data["changes"].get("transcriptionMode").is_none());
}

#[test]
fn stored_key_disconnect_requires_confirmation_and_never_sends_on_cancel() {
    let mut app = gpui::TestAppContext::single();
    let (view,cx)=app.add_window_view(|_,cx|{
let mut d=crate::gpui_interaction_tests::fixture_demo(cx);
d.page=Page::Settings;
d.prefs.tab=9;
d.prefs.accounts.status=json!({"codex":false,"openrouter":{"stored":true},"openai":{"legacy":true,"stored":false},"ollama":2});
d
});
    cx.simulate_resize(size(px(1320.), px(1050.)));
    cx.update(|w, a| w.draw(a).clear(a));
    for id in [
        "account-codex-login",
        "account-openai-migrate",
        "account-ollama-models",
        "account-openrouter-verify",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    assert!(cx.debug_bounds("account-openrouter-disconnect").is_none());
    for id in [
        "account-openrouter-forget",
        "account-openrouter-back",
        "account-openai-edit",
        "account-openai-back",
    ] {
        let r = cx.debug_bounds(id).unwrap();
        cx.simulate_click(r.center(), gpui::Modifiers::none());
        cx.update(|w, a| {
            w.draw(a).clear(a);
            let state = &view.read(a).prefs.accounts;
            assert!(!state.busy);
            assert_eq!(state.confirmation.is_some(), id.ends_with("forget"));
            assert_eq!(state.editing.is_some(), id.ends_with("edit"));
            assert!(state.status["openrouter"]["stored"] == true)
        })
    }
}
