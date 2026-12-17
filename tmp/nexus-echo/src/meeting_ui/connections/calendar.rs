use super::super::{Context, Demo, Value, button, div, entries, json, rgb, secondary, text, theme};
use super::{Sources, tr};
use gpui::prelude::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[derive(Default)]
pub(in crate::meeting_ui) struct Selector {
    pub(super) provider: Option<&'static str>,
    choices: Vec<Value>,
    selected: Option<Value>,
    denied: bool,
    pub(super) direct: bool,
}

fn request_calendar(id: Option<&str>) -> Option<Value> {
    let executable = crate::package_dir()?.join("meeting-capture-macos");
    let mut child = Command::new(executable)
        .arg("--calendar")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let request = if let Some(id) = id {
        json!({"id":id})
    } else {
        json!({"action":"list"})
    };
    child
        .stdin
        .take()?
        .write_all(request.to_string().as_bytes())
        .ok()?;
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

impl Sources {
    fn calendar_response(&mut self, data: Value, choice: Option<Value>) -> Option<Vec<Value>> {
        self.busy = false;
        self.calendar.denied = data["error"] == "denied";
        if data["error"].is_string() || data.is_null() {
            self.rows.clear();
            self.calendar.choices.clear();
            self.calendar.selected = None;
        }
        self.status=if self.calendar.denied{
            tr("Permite el acceso a Calendarios en Ajustes del Sistema → Privacidad y seguridad → Calendarios. Luego vuelve a intentarlo.","Allow calendar access in System Settings → Privacy & Security → Calendars, then try again.")
        }else if data["error"]=="missing"{
            self.calendar.selected=None;
            tr("Ese calendario ya no está disponible. Elige otro.","That calendar is no longer available. Choose another.")
        }else if data["calendars"].is_array() && choice.is_none(){
            self.calendar.choices=entries(&data["calendars"]).iter().filter(|v|v["id"].is_string()).cloned().collect();
            if self.calendar.choices.is_empty(){tr("Agrega una cuenta al Mac y activa Calendarios.","Add an account to your Mac and enable Calendars.")}else{tr("Elige el calendario que quieres consultar.","Choose a calendar to read.")}
        }else if data["rows"].is_array() && choice.is_some(){
            self.calendar.selected=choice;
            self.calendar.choices.clear();
            self.rows=entries(&data["rows"]).iter().filter(|r|r["kind"]=="event"&&r["time"].is_u64()&&!text(&r["name"],"").is_empty()).take(25).cloned().collect();
            self.status=if self.rows.is_empty(){tr("Sin reuniones para los próximos 7 días.","No meetings in the next 7 days.")}else{tr("Elige una reunión para preparar su pauta.","Choose a meeting to prepare its agenda.")}.into();
            return Some(self.rows.clone())
        }else{tr("No pudimos consultar Calendario. Vuelve a intentarlo o importa un archivo ICS.","Could not read Calendar. Retry or import an ICS file.")}.into();
        None
    }
}
impl Demo {
    pub(crate) fn open_mac_calendar(&mut self,cx:&mut Context<Self>){
        if self.meeting_ui.sources.busy{return}
        self.meeting_ui.sources=Sources::default();
        self.meeting_ui.sources.calendar.provider=Some("mac");
        self.read_calendar(None,cx);
    }
    fn read_calendar(&mut self, choice: Option<Value>, cx: &mut Context<Self>) {
        let sources = &mut self.meeting_ui.sources;
        if sources.busy {
            return;
        }
        let Some(provider) = sources.calendar.provider else {
            return;
        };
        let call = self.meeting_ui.call.clone();
        sources.busy = true;
        sources.status = tr("Consultando Calendario…", "Reading Calendar…").into();
        let selected = choice.as_ref().map(|c| text(&c["id"], "").to_owned());
        let task = cx
            .background_executor()
            .spawn(async move { request_calendar(selected.as_deref()).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let ui = &mut this.meeting_ui;
                if ui.call != call || ui.sources.calendar.provider != Some(provider) {
                    return;
                }
                if let Some(rows) = ui.sources.calendar_response(result, choice) {
                    ui.workspace.events = rows
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    pub(in crate::meeting_ui) fn calendar_setup(&self, cx: &Context<Self>) -> gpui::Div {
        let sources = &self.meeting_ui.sources;
        let picker = &sources.calendar;
        let Some(provider) = picker.provider else {
            return div();
        };
        let google = provider == "google";
        
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(rgb(theme::CONTROL)).when(provider!="mac",|v|v.child(self.web_entry(provider,cx)));
        if let Some(selected) = &picker.selected {
            panel = panel
                .child(
                    secondary(format!(
                        "{} · {}",
                        text(&selected["account"], ""),
                        text(&selected["name"], "")
                    ))
                    .text_color(rgb(theme::HINT)),
                )
                .when(!sources.busy, |v| {
                    v.child(
                        button("calendar-refresh")
                            .child(tr("Actualizar eventos", "Refresh events"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.read_calendar(
                                    this.meeting_ui.sources.calendar.selected.clone(),
                                    cx,
                                )
                            })),
                    )
                });
        } else {
            let help = if provider=="mac"{tr("Selecciona un calendario de la lista.","Choose a calendar from the list.")}else if google {
                tr(
                    "En Calendario, elige Calendario → Añadir cuenta → Google. Inicia sesión y activa Calendarios.",
                    "In Calendar, choose Calendar → Add Account → Google. Sign in and enable Calendars.",
                )
            } else {
                tr(
                    "En Calendario, elige Calendario → Añadir cuenta → Microsoft Exchange. Usa tu correo de Outlook o Microsoft 365 y activa Calendarios.",
                    "In Calendar, choose Calendar → Add Account → Microsoft Exchange. Use your Outlook or Microsoft 365 email and enable Calendars.",
                )
            };
            panel=panel.child(secondary(tr("Calendario del Mac","Mac Calendar")).text_color(rgb(theme::HINT)))
                .child(secondary(tr("Si tu cuenta ya aparece en Calendario del Mac, elige un calendario. macOS pedirá acceso completo para leer eventos. Nexus Echo solo consulta títulos y horarios de los próximos 7 días y no modifica eventos.","If your account is already in Mac Calendar, choose a calendar. macOS requires full access to read events. Nexus Echo reads only titles and times for the next 7 days and never edits events.")))
                .child(secondary(help));
        }
        if sources.busy {
            return panel;
        }
        panel = panel.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    button("calendar-choose")
                        .debug_selector(|| "calendar-choose".into())
                        .child(tr("Elegir calendario", "Choose calendar"))
                        .bg(rgb(theme::ACCENT))
                        .text_color(rgb(theme::CANVAS))
                        .on_click(cx.listener(|this, _, _, cx| this.read_calendar(None, cx))),
                )
                .child(
                    button("calendar-open")
                        .child(if picker.denied {
                            tr("Abrir Ajustes", "Open Settings")
                        } else {
                            tr("Abrir Calendario", "Open Calendar")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            let bundle = if this.meeting_ui.sources.calendar.denied {
                                "com.apple.systempreferences"
                            } else {
                                "com.apple.iCal"
                            };
                            cx.background_executor()
                                .spawn(async move {
                                    let _ =
                                        Command::new("/usr/bin/open").args(["-b", bundle]).status();
                                })
                                .detach()
                        })),
                )
                .child(
                    button("calendar-cancel")
                        .child(tr("Cerrar", "Close"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.meeting_ui.sources = Sources::default();
                            cx.notify()
                        })),
                ),
        );
        if !picker.choices.is_empty() {
            panel = panel.child(secondary(tr(
                "Calendarios disponibles en este Mac",
                "Available calendars on this Mac",
            )));
            for (index, item) in picker.choices.iter().enumerate() {
                let choice = item.clone();
                let label = format!(
                    "{} · {}",
                    text(&item["account"], ""),
                    text(&item["name"], "")
                );
                panel = panel.child(
                    button(("calendar-choice", index))
                        .aria_label(label.clone())
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.read_calendar(Some(choice.clone()), cx)
                        })),
                );
            }
        }
        if picker.selected.is_some() {
            panel = panel.child(
                button("forget-calendar")
                    .child(tr(
                        "Quitar eventos de Nexus Echo",
                        "Remove events from Nexus Echo",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.meeting_ui.workspace.events.clear();
                        this.meeting_ui.sources = Sources::default();
                        cx.notify()
                    })),
            );
        } else if picker.direct {
            panel = panel.child(
                button("calendar-existing")
                    .child(tr(
                        "Usar conexión directa ya configurada",
                        "Use existing direct connection",
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.query_source(provider, cx))),
            );
        }
        panel
    }
}

#[cfg(test)]
#[test]
fn only_selected_calendar_supplies_events() {
    let mut state = Sources::default();
    assert!(
        state
            .calendar_response(json!({"error":"denied"}), None)
            .is_none()
    );
    assert!(state.calendar.denied);
    let choice = json!({"id":"test","name":"Reuniones","account":"Demo"});
    assert!(
        state
            .calendar_response(json!({"calendars":[choice]}), None)
            .is_none()
    );
    assert_eq!(state.calendar.choices.len(), 1);
    let events = json!({"rows":[{"kind":"event","name":"Demo","time":1234,"start":"lunes"},{"kind":"event","name":"","time":1}]});
    assert!(state.calendar_response(events.clone(), None).is_none());
    assert_eq!(
        state.calendar_response(events, Some(choice)).unwrap().len(),
        1
    );
    assert!(
        state
            .calendar_response(json!({"error":"missing"}), None)
            .is_none()
    );
    assert!(state.calendar.selected.is_none());
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn both_providers_offer_setup_before_permission() {
    let mut app = gpui::TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| {
        let mut d = crate::gpui_interaction_tests::fixture_demo(cx);
        d.page = crate::Page::Home;
        d
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(1024.)));
    for provider in ["google", "outlook"] {
        cx.update(|window, app| window.draw(app).clear(app));
        let b = cx
            .debug_bounds(if provider=="google"{"home-google"}else{"home-outlook"})
            .expect("calendar button");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.update(|window, app| {
            window.draw(app).clear(app);
            let s = &view.read(app).meeting_ui.sources;
            assert_eq!(s.calendar.provider, Some(provider));
            assert!(!s.busy && s.status.is_empty());
        });
        assert!(cx.debug_bounds("calendar-choose").is_some());
    }
}
