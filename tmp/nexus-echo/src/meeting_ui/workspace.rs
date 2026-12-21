use super::*;

pub(super) fn tr(es: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::english() { en } else { es }
}

pub(super) struct Workspace {
    pub(super) events: Vec<Value>,
    pub(super) focus_live: bool,
    calls: Vec<Value>,
    clients: Vec<Value>,
    pub(super) selected: Option<String>,
    query: String,
    submitted: String,
    input: FocusHandle,
    generation: u64,
    loading: bool,
    error: String,
}
impl Workspace {
    pub(super) fn new(cx: &Context<Demo>) -> Self {
        Self {
            events: vec![],
            focus_live: false,
            calls: vec![],
            clients: vec![],
            selected: None,
            query: String::new(),
            submitted: String::new(),
            input: cx.focus_handle().tab_stop(true),
            generation: 0,
            loading: false,
            error: String::new(),
        }
    }
}

pub(super) fn owner_date(task: &Value) -> String {
    format!(
        "{}  ·  {}",
        text(&task["owner"], tr("Sin responsable", "Owner pending")),
        text(&task["date"], tr("Sin fecha", "Date pending"))
    )
}

fn call_date(call: &Value) -> String {
    let date = text(&call["date"], tr("Sin fecha", "Undated"));
    if call["updated"] == true {
        format!("{} · {date}", tr("Actualización", "Updated"))
    } else {
        date.to_owned()
    }
}

fn title(call: &Value, clients: &[Value]) -> String {
    clients
        .iter()
        .find(|c| entries(&c["sessions"]).contains(&call["id"]))
        .and_then(|c| c["name"].as_str())
        .unwrap_or_else(|| text(&call["client"], tr("Reunión", "Meeting")))
        .to_owned()
}

fn task_row(task: &Value) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .border_t_1()
        .border_color(rgb(theme::EDGE))
        .pt_2()
        .child(
            div()
                .whitespace_normal()
                .child(text(&task["action"], "").to_owned()),
        )
        .child(secondary(owner_date(task)))
}

fn record(call: &Value, clients: &[Value]) -> gpui::Div {
    let tasks = entries(&call["commitments"]);
    panel()
        .child(heading(&title(call, clients)))
        .child(secondary(call_date(call)))
        .when_some(call["summary"].as_str(), |v, s| {
            v.child(div().whitespace_normal().child(s.to_owned()))
        })
        .when(!tasks.is_empty(), |v| {
            v.child(secondary(tr(
                "Acuerdos por validar",
                "Agreements to verify",
            )))
            .children(tasks.iter().map(task_row))
        })
        .children(entries(&call["matches"]).iter().map(|line| {
            div()
                .border_l_2()
                .border_color(rgb(theme::ACCENT))
                .pl_3()
                .whitespace_normal()
                .child(format!(
                    "{} · {}",
                    text(&line["speaker"], tr("Transcripción", "Transcript")),
                    text(&line["text"], "")
                ))
        }))
}

impl Demo {
    pub(crate) fn next_calendar_event(&self,now:u64)->Option<Value>{
        self.meeting_ui.workspace.events.iter().chain(self.meeting_ui.web.events.iter())
            .filter(|e|e["time"].as_u64().is_some_and(|ms|ms>now))
            .min_by_key(|e|e["time"].as_u64()).cloned()
    }
    pub(crate) fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page!=page {
            if self.page==Page::Settings {self.clear_account_input()}
            self.meeting_ui.memory_name_draft=None;
            self.meeting_ui.memory_message.clear();
        }
        self.page = page;
        self.notice_detail_open = false;
        if page == Page::Search {
            self.meeting_ui.workspace.input.focus(window, cx);
        }
        self.refresh_workspace(cx);
        cx.notify();
    }

    pub(crate) fn refresh_workspace(&mut self, cx: &mut Context<Self>) {
        let page = self.page;
        let w = &mut self.meeting_ui.workspace;
        w.generation += 1;
        w.loading = false;
        w.calls.clear();
        w.clients.clear();
        w.error.clear();
        if !matches!(page, Page::Home | Page::Search | Page::Clients) {
            return;
        }
        let query = if page == Page::Search {
            w.query.trim().to_owned()
        } else {
            String::new()
        };
        w.submitted = query.clone();
        if page == Page::Search && query.is_empty() {
            cx.notify();
            return;
        }
        let generation = w.generation;
        w.loading = true;
        let port = self.port;
        let task = cx.background_executor().spawn(async move {
            let calls = if port == 0 {
                Ok(json!([]))
            } else {
                request(
                    port,
                    "POST",
                    "/meeting-review/workspace",
                    Some(json!({"query":query})),
                )
            };
            let clients = crate::client_memory::run("workspace", None, None);
            (calls, clients)
        });
        cx.spawn(async move |this, cx| {
            let (calls, clients) = task.await;
            let _ = this.update(cx, |this, cx| {
                let w = &mut this.meeting_ui.workspace;
                if generation != w.generation || this.page != page {
                    return;
                }
                w.loading = false;
                match calls {
                    Ok(rows) => w.calls = entries(&rows).to_vec(),
                    Err(_) => {
                        w.error = tr("Historial no disponible.", "History unavailable.").into()
                    }
                }
                match clients {
                    Ok(rows) => w.clients = entries(&rows).to_vec(),
                    Err(_) => w.error.push_str(tr(
                        " Memoria local no disponible.",
                        " Local memory unavailable.",
                    )),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn home(&self, wide: bool, cx: &Context<Self>) -> gpui::Div {
        let w = &self.meeting_ui.workspace;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut events = w
            .events
            .iter().chain(self.meeting_ui.web.events.iter())
            .filter(|e| e["time"].as_u64().is_some_and(|t| t >= now))
            .collect::<Vec<_>>();
        let tasks = w
            .calls
            .iter()
            .flat_map(|c| entries(&c["commitments"]).iter().map(move |t| (c, t)))
            .collect::<Vec<_>>();
        events.sort_by_key(|e|e["time"].as_u64());
        let in_call = self.capture_ui.busy() || self.live_transcription.busy();
        let prepare = if in_call {
            tr("Volver a la reunión", "Return to meeting")
        } else {
            tr("Preparar reunión", "Prepare meeting")
        };
        let hero = panel()
            .bg(rgb(theme::SELECTED))
            .border_color(rgb(0x285650))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_color(rgb(theme::HINT))
                                    .child(if in_call{tr("EN REUNIÓN", "IN MEETING")}else{tr("PREPARACIÓN","PREPARATION")}),
                            )
                            .child(heading(
                                self.meeting_ui.client_name.as_deref().unwrap_or_else(|| {
                                    text(
                                        &self.meeting_review["agenda"]["client"],
                                        tr(
                                            "¿Qué quieres lograr hoy?",
                                            "What do you want to achieve today?",
                                        ),
                                    )
                                }),
                            ))
                            .child(secondary(tr(
                                "Prepara la pauta y revisa el contexto del cliente.",
                                "Set the agenda and review client context.",
                            ))),
                    )
                    .when(wide, |v| v.child(theme::signal())),
            )
            .child(
                div().flex().mt_2().child(
                    button("start-prep")
                        .debug_selector(|| "start-prep".into())
                        .aria_label(prepare)
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(rgb(theme::ACCENT))
                        .text_color(rgb(theme::CANVAS))
                        .py_2()
                        .hover(|v| v.bg(rgb(theme::ACCENT_HOVER)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(Page::Meetings, window, cx);
                            this.show_meeting_stage(if in_call {
                                Stage::Live
                            } else {
                                Stage::Prepare
                            });
                        }))
                        .child(prepare)
                        .child(theme::icon("arrow").text_color(rgb(theme::CANVAS))),
                ),
            );
        let upcoming = panel()
            .child(theme::section(
                "\u{e787}",
                tr("Próximas reuniones", "Upcoming meetings"),
            ))
            .when(events.is_empty(), |v| {
                v.child(secondary(tr(
                    "Elige un calendario o importa una invitación para preparar tu próxima reunión.",
                    "Choose a calendar or import an invitation to prepare your next meeting.",
                )))
            })
            .children(events.iter().enumerate().map(|(i, e)| {
                let name = text(&e["name"], "").to_owned();
                let start = text(&e["start"], "").to_owned();
                button(("upcoming", i))
                    .h_auto()
                    .aria_label(name.clone())
                    .child(div().whitespace_normal().child(name.clone()))
                    .child(secondary(start.clone()))
                    .when_some(self.meeting_ui.web.label(e),|v,email|v.child(secondary(email)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.event_draft(name.clone(), start.clone());
                        this.navigate(Page::Meetings, window, cx);
                        this.show_meeting_stage(Stage::Prepare);
                    }))
            }))
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        ("ics", tr("Abrir ICS", "Open ICS")),
                        ("google", "Google Calendar"),
                        ("outlook", "Outlook"),
                    ]
                    .into_iter()
                    .map(|(id, label)| {
                        button(id)
                            .debug_selector(move||format!("home-{id}"))
                            .aria_label(label)
                            .on_click(cx.listener(move |this, _, _, cx| this.load_source(id, cx)))
                            .child(label)
                    }),
                ),
            )
            .child(self.web_status(cx))
            .child(self.calendar_setup(cx))
            .when(!self.meeting_ui.sources.status.is_empty(), |v| {
                v.child(secondary(self.meeting_ui.sources.status.clone()))
            });
        let pending = panel()
            .child(theme::section(
                "\u{e9d5}",
                tr("Compromisos por validar", "Commitments to verify"),
            ))
            .when(tasks.is_empty(), |v| {
                v.child(secondary(tr(
                    "Aquí aparecerán las acciones propuestas en las revisiones vigentes.",
                    "Actions from current reviews will appear here.",
                )))
            })
            .children(tasks.into_iter().map(|(call, t)| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(task_row(t))
                    .child(secondary(title(call, &w.clients)))
            }));
        let recent = panel()
            .child(theme::section(
                "repeat",
                tr("Actividad reciente", "Recent activity"),
            ))
            .when(w.calls.is_empty(), |v| {
                v.child(secondary(tr(
                    "Aún no hay reuniones guardadas.",
                    "No saved meetings yet.",
                )))
            })
            .children(w.calls.iter().take(5).map(|c| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(theme::EDGE))
                    .child(title(c, &w.clients))
                    .child(secondary(call_date(c)))
                    .when_some(c["summary"].as_str(), |v, s| {
                        v.child(secondary(s).truncate())
                    })
            }));
        div().flex().flex_col().gap_4().child(hero).child(
            self.stage_grid(wide)
                .child(
                    div()
                        .min_w_0()
                        .when(wide, |v| v.flex_1())
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(upcoming)
                        .child(recent),
                )
                .child(pending.when(wide, |v| v.flex_1())),
        )
    }

    fn clients_view(&self, wide: bool, cx: &Context<Self>) -> gpui::Div {
        let w = &self.meeting_ui.workspace;
        let active = w
            .clients
            .iter()
            .find(|c| c["id"].as_str() == w.selected.as_deref())
            .or(w.clients.first());
        let list = panel()
            .when(wide && active.is_some(), |v| v.w(px(260.)))
            .when(active.is_none(), |v| v.w_full())
            .child(theme::section(
                "clients",
                tr("Fichas locales", "Local profiles"),
            ))
            .child(self.client_form(false,cx))
            .children(w.clients.iter().enumerate().map(|(i, c)| {
                let id = text(&c["id"], "").to_owned();
                let name = text(&c["name"], "").to_owned();
                let selected = active.is_some_and(|a| a["id"] == c["id"]);
                button(("profile", i))
                    .aria_label(name.clone())
                    .aria_selected(selected)
                    .when(selected, |v| {
                        v.bg(rgb(theme::SELECTED)).border_color(rgb(theme::HINT))
                    })
                    .child(div().truncate().child(name))
                    .when(w.clients.iter().filter(|other|other["name"]==c["name"]).count()>1,|v|v.child(secondary(id.chars().take(8).collect::<String>())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.meeting_ui.workspace.selected = Some(id.clone());
                        cx.notify();
                    }))
            }))
            .child(
                button("edit-clients")
                    .aria_label(tr("Gestionar en Preparar", "Manage in Prepare"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(Page::Meetings, window, cx);
                        this.show_meeting_stage(Stage::Prepare);
                    }))
                    .child(tr("Gestionar en Preparar", "Manage in Prepare")),
            );
        self.stage_grid(wide)
            .child(list)
            .when_some(active, |view, c| {
                let calls = w
                    .calls
                    .iter()
                    .filter(|r| entries(&c["sessions"]).contains(&r["id"]))
                    .collect::<Vec<_>>();
                let facts = entries(&c["facts"]);
                view.child(
                    div()
                        .min_w_0()
                        .when(wide, |v| v.flex_1())
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(heading(text(&c["name"], "")))
                        .when(!facts.is_empty(),|v|v.child(sales::profile(facts,&calls)))
                        .child(
                            panel()
                                .child(theme::section(
                                    "check",
                                    tr("Notas validadas", "Verified notes"),
                                ))
                                .when(facts.is_empty(), |v| {
                                    v.child(secondary(tr(
                                        "Sin notas vigentes.",
                                        "No current notes.",
                                    )))
                                })
                                .children(facts.iter().map(|f| {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .whitespace_normal()
                                                .child(text(&f["text"], "").to_owned()),
                                        )
                                        .when_some(
                                            calls.iter().find(|r| r["id"] == f["session_id"]),
                                            |v, r| v.child(secondary(call_date(r))),
                                        )
                                })),
                        )
                        .child(heading(tr("Historial de reuniones", "Meeting history")))
                        .when(calls.is_empty(), |v| {
                            v.child(secondary(tr(
                                "Sin reuniones vinculadas en el historial.",
                                "No linked meetings in history.",
                            )))
                        })
                        .children(calls.into_iter().map(|r| record(r, &w.clients))),
                )
            })
    }

    fn search_view(&self, cx: &Context<Self>) -> gpui::Div {
        let w = &self.meeting_ui.workspace;
        let query = w.submitted.to_lowercase();
        let found = |s: &str| !query.is_empty() && s.to_lowercase().contains(&query);
        let calls = w
            .calls
            .iter()
            .filter(|c| {
                !entries(&c["matches"]).is_empty()
                    || found(&title(c, &w.clients))
                    || found(text(&c["summary"], ""))
                    || entries(&c["commitments"])
                        .iter()
                        .any(|t| found(text(&t["action"], "")) || found(text(&t["owner"], "")))
            })
            .collect::<Vec<_>>();
        let clients = w
            .clients
            .iter()
            .filter(|c| {
                found(text(&c["name"], ""))
                    || entries(&c["facts"])
                        .iter()
                        .any(|f| found(text(&f["text"], "")))
            })
            .collect::<Vec<_>>();
        let hint = tr(
            "Buscar en conversaciones, clientes y notas",
            "Search conversations, clients and notes",
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("workspace-query")
                            .role(Role::TextInput)
                            .track_focus(&w.input)
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .gap_2()
                            .items_center()
                            .p_3()
                            .rounded_lg()
                            .bg(rgb(theme::CONTROL))
                            .border_1()
                            .border_color(rgb(theme::EDGE))
                            .focus(|v| v.border_color(rgb(theme::ACCENT)))
                            .cursor_text()
                            .aria_label(hint)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.meeting_ui.workspace.input.focus(window, cx)
                            }))
                            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                let k = &event.keystroke;
                                let q = &mut this.meeting_ui.workspace.query;
                                match k.key.as_str() {
                                    "enter" => {
                                        this.refresh_workspace(cx);
                                        cx.stop_propagation();
                                        return;
                                    }
                                    "escape" => q.clear(),
                                    "backspace" => {
                                        q.pop();
                                    }
                                    "v" if k.modifiers.platform || k.modifiers.control => {
                                        if let Some(t) =
                                            cx.read_from_clipboard().and_then(|item| item.text())
                                        {
                                            q.extend(
                                                t.chars().filter(|c| !c.is_control()).take(
                                                    160usize.saturating_sub(q.chars().count()),
                                                ),
                                            );
                                        }
                                    }
                                    "space" => {
                                        if q.chars().count() < 160 {
                                            q.push(' ');
                                        }
                                    }
                                    _ if !k.modifiers.control
                                        && !k.modifiers.platform
                                        && k.key_char.is_some() =>
                                    {
                                        q.extend(
                                            k.key_char
                                                .as_deref()
                                                .unwrap_or("")
                                                .chars()
                                                .filter(|c| !c.is_control())
                                                .take(160usize.saturating_sub(q.chars().count())),
                                        );
                                    }
                                    _ => return,
                                }
                                if q.is_empty() {
                                    this.refresh_workspace(cx);
                                }
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .child(theme::icon("search"))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .when(w.query.is_empty(), |v| {
                                        v.text_color(rgb(theme::MUTED)).child(hint)
                                    })
                                    .when(!w.query.is_empty(), |v| v.child(w.query.clone())),
                            ),
                    )
                    .child(
                        button("search-now")
                            .aria_label(tr("Buscar", "Search"))
                            .py_2()
                            .bg(rgb(theme::ACCENT))
                            .text_color(rgb(theme::CANVAS))
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_workspace(cx)))
                            .child(tr("Buscar", "Search")),
                    ),
            )
            .when(query.is_empty(), |v| {
                v.child(secondary(tr(
                    "Escribe y pulsa Enter. La búsqueda se realiza en este equipo.",
                    "Type and press Enter. Search runs locally.",
                )))
            })
            .when(!query.is_empty() && !w.loading, |v| {
                v.child(secondary(format!(
                    "{} · {} «{}»",
                    clients.len() + calls.len(),
                    tr("resultados para", "results for"),
                    w.submitted
                )))
            })
            .children(clients.into_iter().enumerate().map(|(i, c)| {
                let id = text(&c["id"], "").to_owned();
                button(("open-client", i))
                    .aria_label(text(&c["name"], "").to_owned())
                    .py_2()
                    .child(text(&c["name"], "").to_owned())
                    .children(
                        entries(&c["facts"])
                            .iter()
                            .filter(|f| found(text(&f["text"], "")))
                            .map(|f| secondary(text(&f["text"], ""))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.meeting_ui.workspace.selected = Some(id.clone());
                        this.navigate(Page::Clients, window, cx);
                    }))
            }))
            .children(calls.into_iter().map(|r| record(r, &w.clients)))
    }

    pub(crate) fn workspace_view(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let w = &self.meeting_ui.workspace;
        let wide = window.viewport_size().width >= px(960.);
        let (title, body) = match self.page {
            Page::Clients => (tr("Clientes", "Clients"), self.clients_view(wide, cx)),
            Page::Search => (tr("Buscar", "Search"), self.search_view(cx)),
            _ => (tr("Inicio", "Home"), self.home(wide, cx)),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_2xl().font_weight(FontWeight::BOLD).child(title))
                    .when(self.page==Page::Home && w.calls.is_empty() && !w.loading,|v|v.child(button("first-run").child(tr("Guía de inicio","Setup guide")).on_click(cx.listener(|this,_,window,cx|{
                        this.navigate(Page::Settings,window,cx);this.show_setup(cx)
                    }))))
                    .when(self.page != Page::Search, |v| {
                        v.child(
                            button("workspace-refresh").flex().items_center().gap_2().child(theme::icon("repeat"))
                                .aria_label(tr("Actualizar", "Refresh"))
                                .on_click(cx.listener(|this, _, _, cx| this.refresh_workspace(cx)))
                                .child(tr("Actualizar", "Refresh")),
                        )
                    }),
            )
            .when(w.loading, |v| {
                v.child(secondary(tr(
                    "Consultando datos locales…",
                    "Loading local data…",
                )))
            })
            .when(!w.error.is_empty(), |v| {
                v.child(secondary(w.error.clone()).text_color(rgb(theme::WARNING)))
            })
            .child(
                div()
                    .id(title)
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .pr_2()
                    .child(body),
            )
    }
}
