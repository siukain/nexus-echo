use super::*;

#[derive(Default)]
pub(super) struct FollowUp {
    tab: usize,
    pub(super) edits: drafts::Edits,
    pub(super) store: drafts::Drafts,
    discard: bool,
    cursor: usize,
    generation: u64,
    busy: bool,
    provider: &'static str,
    companies: Vec<Value>,
    selected: Option<Value>,
    status: String,
}
impl FollowUp {
    pub(super) fn reset(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            ..Default::default()
        };
    }
    fn cancel(&mut self) {
        self.discard = false;
        self.selected = None;
        self.companies.clear();
        self.status.clear();
    }
}
fn tasks(report: &Value) -> String {
    let rows = entries(&report["commitments"]);
    if rows.is_empty() {
        return tr("Sin compromisos registrados.", "No recorded commitments.").into();
    }
    rows.iter()
        .map(|r| {
            let ids = entries(&r["evidence"]).iter()
                .filter_map(|e| e["segmentId"].as_str())
                .filter(|id| !id.trim().is_empty())
                .collect::<Vec<_>>().join(", ");
            let source = if ids.is_empty() {
                tr("Sin referencia", "No reference").to_owned()
            } else {
                format!("{} {ids}", tr("Segmentos", "Segments"))
            };
            format!(
                "- {} · {} · {} · {} · {}",
                tr("Por validar", "To verify"),
                source,
                text(&r["action"], ""),
                text(&r["owner"], tr("Responsable pendiente", "Owner pending")),
                text(&r["date"], tr("Fecha pendiente", "Date pending"))
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn next_agenda(report: &Value, client: &str) -> Value {
    let mut goals = Vec::new();
    let questions = entries(&report["objectiveResults"])
        .iter()
        .filter(|r| r["status"] != "cumplido")
        .map(|r| &r["nextQuestion"]);
    let actions = entries(&report["commitments"]).iter().map(|r| &r["action"]);
    for value in questions.chain(entries(&report["unknowns"])).chain(actions) {
        let line = text(value, "")
            .trim()
            .chars()
            .take(1500)
            .collect::<String>();
        if !line.is_empty() && !goals.contains(&line) {
            goals.push(line)
        }
        if goals.len() == 8 {
            break;
        }
    }
    if goals.is_empty() {
        goals.push(
            tr(
                "Definir el próximo paso y su responsable",
                "Agree on the next step and owner",
            )
            .into(),
        )
    }
    let objectives = goals
        .into_iter()
        .enumerate()
        .map(|(i, line)| json!({"id":format!("O{}",i+1),"text":line,"priority":if i<2{1}else{2}}))
        .collect::<Vec<_>>();
    json!({"client":client,"purpose":"seguimiento","context":text(&report["summary"],"").chars().take(2000).collect::<String>(),"objectives":objectives})
}
pub(super) fn generate(tab: usize, r: &Value, agenda: &Value) -> String {
    let client = text(&agenda["client"], "");
    let open = entries(&r["unknowns"])
        .iter()
        .filter_map(Value::as_str)
        .map(|s| format!("• {s}"))
        .collect::<Vec<_>>()
        .join("\n");
    let pending = if open.is_empty() {
        String::new()
    } else {
        format!("\n\n{}\n{open}", tr("Por aclarar", "Open questions"))
    };
    match tab {
        1 => connections::follow_up(r),
        2 => {
            let goals = entries(&agenda["objectives"])
                .iter()
                .map(|o| format!("• {}", text(&o["text"], "")))
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "{} · {client}\n\n{}\n{}\n\n{}\n{}\n\n{}{}",
                tr("Propuesta preliminar", "Preliminary proposal"),
                tr("Objetivos por validar", "Objectives to validate"),
                if goals.is_empty() {
                    text(&r["summary"], "")
                } else {
                    &goals
                },
                tr("Próximos pasos propuestos", "Proposed next steps"),
                tasks(r),
                tr(
                    "Alcance final, inversión y plazos sujetos a confirmación.",
                    "Final scope, pricing and timeline subject to confirmation."
                ),
                pending
            )
        }
        3 => serde_json::to_string_pretty(&next_agenda(r, client)).unwrap_or_default(),
        _ => format!(
            "# {} · {client}\n\n{}\n\n## {}\n\n{}{}",
            tr("Minuta ejecutiva", "Executive summary"),
            text(&r["summary"], ""),
            tr("Tareas por confirmar", "Tasks to confirm"),
            tasks(r),
            pending
        ),
    }
}
const FILES: [&str; 4] = [
    "minuta.md",
    "correo.txt",
    "propuesta.txt",
    "proxima-pauta.json",
];
impl Demo {
    fn crm_action(
        &mut self,
        provider: &'static str,
        approved: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(report) = current_report(&self.meeting_review) else {
            return;
        };
        let f = &mut self.meeting_ui.followup;
        if let Some(body) = &approved {
            let actual = f.edits[0]
                .clone()
                .unwrap_or_else(|| generate(0, report, &self.meeting_review["agenda"]));
            if &actual != body {
                f.cancel();
                cx.notify();
                return;
            }
        }
        if f.busy || f.tab != 0 {
            return;
        }
        let write = if let Some(body) = approved {
            let Some(target) = f.selected.take() else {
                return;
            };
            if provider != f.provider
                || body.trim().is_empty()
                || body.encode_utf16().count() > 16000
            {
                return;
            }
            Some((target, body))
        } else {
            None
        };
        let posting = write.is_some();
        f.cancel();
        f.provider = provider;
        f.busy = true;
        f.generation += 1;
        let generation = f.generation;
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            match write {
                Some((target, body)) => {
                    crate::client_memory::create_approved_note(provider, target, body)
                }
                None => crate::client_memory::integration(provider, None),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let f = &mut this.meeting_ui.followup;
                if f.generation != generation {
                    return;
                }
                f.busy = false;
                if posting {
                    f.status = match result["id"].as_str() {
                        Some(id) => {
                            format!("{} · {provider} · {id}", tr("Nota creada", "Note created"))
                        }
                        None if result["error"].is_string() => format!(
                            "{} · {}",
                            connections::failure(text(&result["error"], "")),
                            tr(
                                "Comprueba el CRM antes de reintentar.",
                                "Check CRM before retrying."
                            )
                        ),
                        None => tr(
                            "Sin confirmación. Comprueba el CRM antes de reintentar.",
                            "Unconfirmed. Check CRM before retrying.",
                        )
                        .into(),
                    };
                } else {
                    f.companies = entries(&result["rows"])
                        .iter()
                        .filter(|r| r["proof"].is_string())
                        .cloned()
                        .collect();
                    if let Some(code) = result["error"].as_str() {
                        f.status = connections::failure(code).into()
                    } else if f.companies.is_empty() {
                        f.status = tr(
                            "Sin empresas disponibles. Revisa la conexión y los permisos.",
                            "No companies available. Check connection and permissions.",
                        )
                        .into()
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn followup_panel(&self, focused: bool, r: &Value, cx: &Context<Self>) -> gpui::Div {
        let f = &self.meeting_ui.followup;
        let tab = f.tab;
        let body = f.edits[tab]
            .clone()
            .unwrap_or_else(|| generate(tab, r, &self.meeting_review["agenda"]));
        let mut card = panel()
            .child(heading(tr("Seguimiento", "Follow-up")))
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        tr("Minuta", "Minutes"),
                        tr("Correo", "Email"),
                        tr("Propuesta", "Proposal"),
                        tr("Próxima pauta", "Next agenda"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        button(("follow-tab", i))
                            .child(label)
                            .when(i == tab, |v| {
                                v.bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let f = &mut this.meeting_ui.followup;
                                if !f.busy && f.tab != i {
                                    f.tab = i;
                                    f.cursor = 0;
                                    f.cancel();
                                    cx.notify()
                                }
                            }))
                    }),
                ),
            );
        let focus = &self.meeting_ui.draft_focus;
        let mut shown = body.clone();
        if tab != 3 && !f.busy && f.selected.is_none() {
            if focused {
                shown.insert(f.cursor.min(shown.len()), '│')
            }
            let initial = body.clone();
            card = card
                .child(secondary(tr(
                    "Borrador editable · Guardado local automático.",
                    "Editable draft · Autosaved locally.",
                )))
                .child(
                    div()
                        .id("follow-editor")
                        .role(Role::TextInput)
                        .track_focus(focus)
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(theme::CONTROL))
                        .whitespace_normal()
                        .cursor_text()
                        .child(shown)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.meeting_ui.draft_focus.focus(window, cx)
                        }))
                        .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                            let f = &mut this.meeting_ui.followup;
                            if f.tab != tab || f.busy || f.selected.is_some() {
                                return;
                            }
                            let s = f.edits[tab].get_or_insert_with(|| initial.clone());
                            let c = &mut f.cursor;
                            let k = &e.keystroke;
                            let prev = s[..*c].char_indices().next_back().map_or(0, |(i, _)| i);
                            let next = *c + s[*c..].chars().next().map_or(0, char::len_utf8);
                            let cmd = k.modifiers.platform || k.modifiers.control;
                            match k.key.as_str() {
                                "left" => *c = prev,
                                "right" => *c = next,
                                "home" => *c = 0,
                                "end" => *c = s.len(),
                                "backspace" => {
                                    s.drain(prev..*c);
                                    *c = prev
                                }
                                "delete" => {
                                    s.drain(*c..next);
                                }
                                _ => {
                                    let input = match k.key.as_str() {
                                        "v" if cmd => {
                                            cx.read_from_clipboard().and_then(|i| i.text())
                                        }
                                        "enter" => Some("\n".into()),
                                        "space" => Some(" ".into()),
                                        _ if !cmd => k.key_char.clone(),
                                        _ => None,
                                    };
                                    let Some(input) = input else { return };
                                    if s.len() + input.len() <= 64000 {
                                        s.insert_str(*c, &input);
                                        *c += input.len()
                                    }
                                }
                            }
                            if !matches!(k.key.as_str(), "left" | "right" | "home" | "end") {
                                f.cancel();
                                f.store.save(&f.edits);
                            }
                            cx.stop_propagation();
                            cx.notify()
                        })),
                );
        } else {
            card = card.child(div().whitespace_normal().child(shown))
        }
        if f.store.failed {
            card = card.child(
                secondary(tr(
                    "Error de almacenamiento. Exporta una copia.",
                    "Storage error. Export a copy.",
                ))
                .text_color(rgb(theme::WARNING)),
            )
        }
        if !f.busy && f.selected.is_none() {
            if f.edits[tab].is_some() {
                card = card.child(
                    button("discard-edit")
                        .child(if f.discard {
                            tr("Confirmar descarte", "Confirm discard")
                        } else {
                            tr("Descartar cambios", "Discard changes")
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let f = &mut this.meeting_ui.followup;
                            if f.tab != tab || f.busy || f.selected.is_some() {
                                return;
                            }
                            if f.discard {
                                f.edits[tab] = None;
                                f.cursor = 0;
                                f.cancel();
                                f.store.save(&f.edits)
                            } else {
                                f.discard = true
                            }
                            cx.notify()
                        })),
                );
            }
            for (i, path) in f.store.previous.iter().enumerate() {
                let old = path.clone();
                let delete = path.clone();
                card = card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            button(("old-draft", i))
                                .child(format!(
                                    "{} {}",
                                    tr(
                                        "Exportar versión desactualizada",
                                        "Export outdated version"
                                    ),
                                    i + 1
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(data) = this.meeting_ui.followup.store.export(&old)
                                    {
                                        this.export_document(data, "anterior.txt", cx)
                                    } else {
                                        this.meeting_ui.followup.store.failed = true;
                                        cx.notify()
                                    }
                                })),
                        )
                        .child(
                            button(("discard-old", i))
                                .child(if f.store.confirm.as_ref() == Some(path) {
                                    tr("Confirmar descarte", "Confirm discard")
                                } else {
                                    tr("Descartar", "Discard")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.meeting_ui.followup.store.discard(&delete);
                                    cx.notify()
                                })),
                        ),
                );
            }
        }
        let copy = body.clone();
        let save = body.clone();
        card = card.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    button("follow-copy")
                        .child(tr("Copiar", "Copy"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                        })),
                )
                .child(
                    button("follow-save")
                        .child(tr("Exportar", "Export"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.export_document(save.clone(), FILES[tab], cx)
                        })),
                ),
        );
        if tab == 0 && !entries(&r["commitments"]).is_empty() {
            card = card.child(secondary(tr(
                "Tareas del informe · Verifica las fuentes antes de exportar el CSV original.",
                "Report tasks · Check sources before exporting the original CSV.",
            )));
            for row in entries(&r["commitments"]) {
                let sources = entries(&row["evidence"])
                    .iter()
                    .map(|e| format!("{} «{}»", text(&e["segmentId"], ""), text(&e["quote"], "")))
                    .collect::<Vec<_>>()
                    .join(" · ");
                card = card.child(secondary(format!(
                    "{} · {} · {}
{}",
                    text(&row["action"], ""),
                    text(&row["owner"], "—"),
                    text(&row["date"], "—"),
                    sources
                )));
            }
        }
        // Copiloto v2 keeps minutes local.
        const CRM_PUBLISH_ENABLED: bool = false;
        if tab != 0 || !CRM_PUBLISH_ENABLED {
            return card;
        }
        if f.busy {
            return card.child(secondary(tr("Consultando CRM…", "Contacting CRM…")));
        }
        card = card.child(secondary(f.status.clone()));
        if f.selected.is_some() || !f.companies.is_empty() {
            card = card.child(
                button("cancel-note")
                    .child(tr("Cancelar", "Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.meeting_ui.followup.cancel();
                        cx.notify()
                    })),
            );
        }
        if let Some(target) = &f.selected {
            let provider = f.provider;
            let warning = format!(
                "{} · {provider} · {} · {}",
                tr(
                    "Se enviará la minuta completa como nota nueva",
                    "Send the full minutes as a new note"
                ),
                text(&target["name"], ""),
                text(&target["id"], "")
            );
            return card
                .child(secondary(warning).text_color(rgb(theme::WARNING)))
                .child(
                    button("confirm-note")
                        .child(tr("Confirmar y crear nota", "Confirm and create note"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.crm_action(provider, Some(body.clone()), cx)
                        })),
                );
        }
        if !f.companies.is_empty() {
            return card.children(f.companies.iter().enumerate().map(|(i, item)| {
                button(("crm-company", i))
                    .child(format!(
                        "{} · {}",
                        text(&item["name"], ""),
                        text(&item["id"], "")
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let f = &mut this.meeting_ui.followup;
                        f.selected = f.companies.get(i).cloned();
                        cx.notify()
                    }))
            }));
        }
        if body.trim().is_empty() || body.encode_utf16().count() > 16000 {
            return card.child(secondary(tr(
                "CRM requiere entre 1 y 16 000 caracteres.",
                "CRM requires 1 to 16,000 characters.",
            )));
        }
        card.child(secondary(tr(
            "Consultar empresas sin compartir la minuta",
            "Look up companies without sharing the minutes",
        )))
        .child(
            div().flex().gap_2().children(
                [("hubspot", "HubSpot"), ("salesforce", "Salesforce")]
                    .into_iter()
                    .map(|(key, label)| {
                        button(key).child(label).on_click(
                            cx.listener(move |this, _, _, cx| this.crm_action(key, None, cx)),
                        )
                    }),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minutes_preserve_sources_without_exposing_quotes() {
        let r = json!({"commitments":[{"action":"Revisar enero","evidence":[{"segmentId":"S17","quote":"private"},{"segmentId":"S21"}]}]});
        let draft = generate(0, &r, &json!({}));
        assert!(draft.contains("S17, S21"));
        assert!(draft.contains(tr("Por validar", "To verify")));
        assert!(!draft.contains("private"));
    }
    #[test]
    fn drafts_keep_private_feedback_out_and_carry_open_items() {
        let r = json!({"summary":"Piloto","commitments":[{"action":"Enviar demo","owner":"Ana","date":null,"evidence":[{"quote":"Confidencial"}]}],"improvements":[{"observation":"Confidencial"}],"unknowns":["¿Cuándo?"],"objectiveResults":[{"status":"parcial","nextQuestion":"¿Cuándo?"},{"status":"cumplido","nextQuestion":"Resuelto"}]});
        let a = json!({"client":"Demo","objectives":[{"text":"Probar piloto"}]});
        for tab in 0..4 {
            let draft = generate(tab, &r, &a);
            assert!(!draft.contains("Confidencial"));
            assert!(draft.contains("Enviar demo"));
            if tab != 3 {
                assert!(draft.contains("Ana"))
            }
        }
        let agenda = next_agenda(&r, "Demo");
        assert_eq!(agenda["purpose"], "seguimiento");
        assert_eq!(entries(&agenda["objectives"]).len(), 2);
        assert_eq!(agenda["objectives"][0]["text"], "¿Cuándo?");
    }
    #[test]
    fn discard_confirmation_when_meeting_changes() {
        let mut app = gpui::TestAppContext::single();
        let (_,cx)=app.add_window_view(|_,cx|{
            let mut d=crate::gpui_interaction_tests::fixture_demo(cx);
            let mut s=json!({"callId":"A","segments":[],"reviews":[{"status":"completed","stale":false,"report":{"summary":"Demo"}}]});
            d.accept_meeting_snapshot(s.clone());
            d.meeting_ui.followup.edits[0]=Some("Demo".into());
            d.meeting_ui.followup.selected=Some(json!({"id":"1"}));
            d.accept_meeting_snapshot(s.clone());
            assert!(d.meeting_ui.followup.selected.is_some());
            s["callId"]=json!("B");
            d.accept_meeting_snapshot(s);
            assert!(d.meeting_ui.followup.selected.is_none());
            assert!(d.meeting_ui.followup.edits[0].is_none());
            d.show_meeting_stage(Stage::Review);
            d
        });
        cx.update(|window, app| window.draw(app).clear(app));
    }
}
