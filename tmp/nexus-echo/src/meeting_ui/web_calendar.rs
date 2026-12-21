use super::*;
use std::{
    io::Write,
    process::{ChildStdin, Command, Stdio},
};

#[derive(Default)]
pub(super) struct Web {
    pub(super) events: Vec<Value>,
    accounts: Vec<Value>,
    errors: Value,
    busy: bool,
    login: Option<ChildStdin>,
    confirm: Option<String>,
    message: String,
    checked: bool,
    #[cfg(test)]
    preview_enabled: bool,
}
fn enabled(provider: &str) -> bool {
    static FLAGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let flags = FLAGS.get_or_init(|| {
        crate::package_dir()
            .and_then(|d| std::fs::read(d.join("../Resources/bundle.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    });
    flags["calendarWeb"][provider] == true
}
fn problem(code: &str) -> &'static str {
    match code {
        "setup" => tr(
            "La conexión web aún no está habilitada en esta versión. Usa Calendario del Mac o abre una invitación ICS.",
            "Web sign-in isn't enabled in this build. Use Mac Calendar or open an ICS invitation.",
        ),
        "cancelled" => tr("Conexión cancelada.", "Connection cancelled."),
        "timeout" => tr(
            "La solicitud venció. Inténtalo de nuevo.",
            "Sign-in timed out. Try again.",
        ),
        "browser" => tr(
            "No se pudo abrir el navegador predeterminado.",
            "Could not open the default browser.",
        ),
        "denied" => tr(
            "Acceso denegado. Si es una cuenta de empresa, consulta a tu administrador.",
            "Access denied. For a work account, check with your administrator.",
        ),
        "reconnect" => tr(
            "La sesión venció. Vuelve a conectar la cuenta.",
            "Session expired. Reconnect this account.",
        ),
        "mismatch" => tr(
            "Elegiste otra cuenta. La conexión anterior se conserva.",
            "You chose a different account. The previous connection was kept.",
        ),
        "storage" => tr(
            "No se pudo acceder al llavero del Mac. Desbloquéalo y vuelve a intentarlo.",
            "Unlock your Mac keychain and try again.",
        ),
        "limit" => tr(
            "Hay demasiadas solicitudes. Inténtalo más tarde.",
            "Too many requests. Try again later.",
        ),
        _ => tr(
            "No se pudo actualizar el calendario. Revisa tu conexión.",
            "Could not update the calendar. Check your connection.",
        ),
    }
}
impl Web {
    pub(super) fn label(&self, event: &Value) -> Option<String> {
        self.accounts
            .iter()
            .find(|a| a["id"] == event["account"])?
            .get("email")?
            .as_str()
            .map(str::to_owned)
    }
    fn apply(&mut self, result: Value, action: &str) {
        self.busy = false;
        self.login = None;
        if !result["accounts"].is_array() {
            self.message = problem(text(&result["error"], "network")).into();
            return;
        }
        self.accounts = entries(&result["accounts"]).to_vec();
        self.errors = result["errors"].clone();
        self.events = entries(&result["rows"])
            .iter()
            .filter(|r| r["time"].is_u64() && self.label(r).is_some())
            .cloned()
            .collect();
        self.events.sort_by_key(|r| r["time"].as_u64());
        self.checked = true;
        self.message = if self.errors.as_object().is_some_and(|e| !e.is_empty()) {
            tr(
                "Revisa las cuentas en Configuración → Integraciones.",
                "Check accounts in Settings → Integrations.",
            )
        } else if action == "disconnect" {
            tr(
                "Cuenta desconectada de este Mac.",
                "Account disconnected from this Mac.",
            )
        } else if self.accounts.is_empty() {
            ""
        } else if self.events.is_empty() {
            tr(
                "Sin reuniones en los próximos siete días.",
                "No meetings in the next seven days.",
            )
        } else {
            tr("Calendarios actualizados.", "Calendars updated.")
        }
        .into();
    }
}
impl Demo {
    pub(crate) fn sync_web_if_needed(&mut self, cx: &mut Context<Self>) {
        let web = &self.meeting_ui.web;
        if !web.busy
            && (!web.checked || !web.accounts.is_empty())
            && (enabled("google") || enabled("outlook"))
        {
            self.calendar_action("sync", "", None, cx);
        }
    }
    fn calendar_action(
        &mut self,
        action: &'static str,
        provider: &'static str,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let web = &mut self.meeting_ui.web;
        if web.busy {
            return;
        }
        if action == "connect" && !enabled(provider) {
            web.message = problem("setup").into();
            cx.notify();
            return;
        }
        if action == "disconnect" && (id.is_none() || web.confirm != id) {
            return;
        }
        web.confirm = None;
        let Some(dir) = crate::package_dir() else {
            return;
        };
        let input =
            json!({"profile":crate::pilot_profile(),"action":action,"provider":provider,"id":id});
        let Ok(mut child) = Command::new(dir.join("calendar-login"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            web.message = problem("network").into();
            cx.notify();
            return;
        };
        let mut pipe = child.stdin.take().unwrap();
        if writeln!(pipe, "{input}").is_err() {
            let _ = child.kill();
            let _ = child.wait();
            web.message = problem("network").into();
            cx.notify();
            return;
        }
        if action == "connect" {
            web.login = Some(pipe)
        }
        web.busy = true;
        web.message = if action == "connect" {
            tr(
                "Inicia sesión en el navegador y vuelve a Nexus Echo.",
                "Sign in in your browser, then return to Nexus Echo.",
            )
        } else {
            tr("Actualizando calendarios…", "Updating calendars…")
        }
        .into();
        let worker = cx.background_executor().spawn(async move {
            child
                .wait_with_output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
                .unwrap_or_default()
        });
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |this, cx| {
                this.meeting_ui.web.apply(result, action);
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn web_status(&self, cx: &Context<Self>) -> gpui::Div {
        let web = &self.meeting_ui.web;
        if web.message.is_empty() && web.accounts.is_empty() {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(secondary(web.message.clone()))
            .when(web.login.is_some(), |v| {
                v.child(
                    button("web-cancel")
                        .child(tr("Cancelar inicio de sesión", "Cancel sign-in"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.meeting_ui.web.login = None;
                            this.meeting_ui.web.message =
                                tr("Cerrando la solicitud…", "Closing request…").into();
                            cx.notify()
                        })),
                )
            })
            .when(!web.busy && !web.accounts.is_empty(), |v| {
                v.child(
                    button("sync-calendars")
                        .child(tr("Actualizar calendarios", "Refresh calendars"))
                        .on_click(
                            cx.listener(|this, _, _, cx| {
                                this.calendar_action("sync", "", None, cx)
                            }),
                        ),
                )
            })
    }
    pub(super) fn web_entry(&self, provider: &'static str, cx: &Context<Self>) -> gpui::Div {
        let web = &self.meeting_ui.web;
        let google = provider == "google";
        let name = if google {
            "Google Calendar"
        } else {
            "Outlook · Microsoft 365"
        };
        let ready = enabled(provider);
        #[cfg(test)]
        let ready = ready || web.preview_enabled;
        let connected = web.accounts.iter().any(|a| a["provider"] == provider);
        let label = match (google, connected) {
            (true, false) => tr("Conectar con Google", "Connect with Google"),
            (false, false) => tr("Conectar con Microsoft", "Connect with Microsoft"),
            (true, true) => tr("Añadir otra cuenta de Google", "Add another Google account"),
            (false, true) => tr(
                "Añadir otra cuenta de Microsoft",
                "Add another Microsoft account",
            ),
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(theme::RAIL))
            .rounded_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(9.)).rounded_full().bg(rgb(if google {
                        0x8db8ff
                    } else {
                        0x61cbfb
                    })))
                    .child(name),
            );
        for (index, account) in web
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| a["provider"] == provider)
        {
            let id = text(&account["id"], "").to_owned();
            let reconnect = id.clone();
            let issue = web.errors.get(&id).and_then(Value::as_str);
            let confirm = web.confirm.as_ref() == Some(&id);
            card=card.child(div().flex().flex_col().gap_1()
                .child(div().truncate().text_color(rgb(theme::HINT)).child(text(&account["email"],"").to_owned()))
                .when_some(issue,|v,code|v.child(secondary(problem(code)).text_color(rgb(theme::WARNING))))
                .when(confirm,|v|v.child(secondary(tr("Se olvidará esta cuenta y sus eventos en este Mac. El calendario original se conserva.","Forget this account and its events on this Mac. Your original calendar is unchanged."))))
                .when(!web.busy,|v|v.child(div().flex().flex_wrap().gap_1()
                    .when(ready&&!confirm,|v|v.child(button(("oauth-reconnect",index)).child(tr("Reconectar","Reconnect")).on_click(cx.listener(move|this,_,_,cx|this.calendar_action("connect",provider,Some(reconnect.clone()),cx)))))
                    .child(button(("oauth-remove",index)).debug_selector(move||format!("disconnect-account-{index}")).child(if confirm{tr("Confirmar desconexión","Confirm disconnect")}else{tr("Desconectar","Disconnect")}).on_click(cx.listener(move|this,_,_,cx|{
                        if confirm{this.calendar_action("disconnect",provider,Some(id.clone()),cx)}
                        else{this.meeting_ui.web.confirm=Some(id.clone());cx.notify()}
                    })))
                    .when(confirm,|v|v.child(button(("oauth-keep",index)).debug_selector(move||format!("keep-account-{index}")).child(tr("Cancelar","Cancel")).on_click(cx.listener(|this,_,_,cx|{this.meeting_ui.web.confirm=None;cx.notify()})))))));
        }
        if !ready {
            return card.child(secondary(tr(
                "Próximamente",
                "Coming soon",
            )));
        }
        card.child(secondary(tr(
            "Se abrirá tu navegador. La sesión se guardará en el llavero del Mac.",
            "Your browser will open. The session will be saved in Keychain.",
        )))
        .when(!web.busy, |v| {
            v.child(
                button(if google {
                    "connect-google"
                } else {
                    "connect-ms"
                })
                .debug_selector(move || format!("web-connect-{provider}"))
                .aria_label(label)
                .child(label)
                .bg(rgb(theme::ACCENT))
                .text_color(rgb(theme::CANVAS))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.calendar_action("connect", provider, None, cx)
                })),
            )
        })
    }
    pub(crate) fn web_settings(&self, cx: &Context<Self>) -> gpui::Div {
        div().flex().flex_col().gap_3().flex_shrink_0()
            .child(secondary(tr("Consulta eventos de los próximos siete días. Nexus Echo no modifica tu calendario.","See the next seven days of events. Nexus Echo never edits your calendar.")))
            .child(theme::card()
              .when(cfg!(target_os="macos"),|v|v.child(theme::section("\u{e787}",tr("Calendario del Mac","Mac Calendar")))
                .child(secondary(tr("Usa una cuenta de tu Mac. macOS pedirá acceso completo para consultar los eventos.","Use an account on this Mac. macOS will request full calendar access to read events.")))
                .child(div().flex().child(button("local-calendars").debug_selector(||"local-calendars".into()).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS))
                .hover(|s|s.bg(rgb(theme::ACCENT_HOVER))).child(tr("Elegir calendario","Choose calendar"))
                .on_click(cx.listener(|this,_,window,cx|{this.navigate(Page::Home,window,cx); this.open_mac_calendar(cx)})))))
              .child(theme::section("paste",tr("Archivo de calendario","Calendar file")))
              .child(secondary(tr("Importa una invitación .ics sin conectar una cuenta.","Import an .ics invitation without linking an account.")))
              .child(div().flex().child(button("import-events").debug_selector(||"import-events".into()).child(tr("Importar ICS","Import ICS"))
              .on_click(cx.listener(|this,_,window,cx|{this.navigate(Page::Home,window,cx);this.load_source("ics",cx)})))))
            .when(cfg!(target_os="macos"),|v|v.child(self.web_status(cx))
            .child(self.web_entry("google",cx)).child(self.web_entry("outlook",cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sync_preserves_only_connected_events_in_order() {
        let mut web = Web::default();
        let account = json!({"id":"a","email":"sample@example.org","provider":"google"});
        web.apply(json!({"accounts":[account],"rows":[{"time":3,"account":"a"},{"time":1,"account":"a"},{"time":2,"account":"b"}]}),"sync");
        assert_eq!(web.events.len(), 2);
        assert_eq!(web.events[0]["time"], 1);
        web.apply(json!({"error":"cancelled"}), "connect");
        assert_eq!(web.events.len(), 2);
        web.apply(json!({"accounts":[],"rows":[]}), "disconnect");
        assert!(web.events.is_empty());
    }
    #[test]
    fn account_controls_require_explicit_confirmation() {
        let mut app = gpui::TestAppContext::single();
        let (view,cx)=app.add_window_view(|_,cx|{
            let mut d=crate::gpui_interaction_tests::fixture_demo(cx);
            d.page=Page::Settings;d.prefs.tab=4;
            d.meeting_ui.web.preview_enabled=true;
            d.meeting_ui.web.apply(json!({"accounts":[{"id":"gx","email":"sample@example.org","provider":"google"}],"rows":[]}),"sync");
            d
        });
        cx.simulate_resize(gpui::size(px(1100.), px(850.)));
        cx.update(|w, app| w.draw(app).clear(app));
        for selector in ["web-connect-google", "web-connect-outlook"] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}")
        }
        for selector in ["disconnect-account-0", "keep-account-0"] {
            let rect = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(rect.center(), gpui::Modifiers::none());
            cx.update(|window, app| {
                window.draw(app).clear(app);
                let web = &view.read(app).meeting_ui.web;
                assert_eq!(web.confirm.is_some(), selector == "disconnect-account-0");
                assert_eq!(web.accounts.len(), 1);
                assert!(!web.busy);
            });
        }
    }
}
