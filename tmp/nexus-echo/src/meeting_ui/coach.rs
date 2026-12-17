use super::*;

#[derive(Default)]
pub(super) struct Coach {
    preview: Option<Value>,
    pending: bool,
    result: Option<(Value, Value)>,
    message: String,
}

fn clip(v: &Value, max: usize) -> String {
    text(v, "").chars().take(max).collect()
}

fn excerpt(state: &Value, ui: &MeetingUi, notes: bool) -> Value {
    let segments = entries(&state["segments"]);
    let turns = segments
        .iter()
        .skip(segments.len().saturating_sub(12))
        .map(|s| json!({"speaker":s["speaker"],"id":s["id"],"text":clip(&s["text"],800)}))
        .collect::<Vec<_>>();
    let goals = entries(&state["agenda"]["objectives"])
        .iter()
        .filter(|o| state["workflow"]["progress"][text(&o["id"], "")] != "done")
        .take(8)
        .map(|o| clip(&o["text"], 240))
        .collect::<Vec<_>>();
    let notes = ui
        .memory_facts
        .iter()
        .filter(|f| {
            notes
                && ui.memory_linked
                && !ui.memory_busy
                && ui.call.as_ref().is_some_and(|id| sales::usable(f, id))
        })
        .take(3)
        .map(|f| clip(&f["text"], 500))
        .collect::<Vec<_>>();
    json!({"callId":state["callId"],"provider":state["providerId"],"english":crate::i18n::english(),
        "count":segments.len(),"agendaVersion":state["agendaVersion"],"transcriptVersion":state["transcriptVersion"],
        "excerpt":{"turns":turns,"goals":goals,"notes":notes}})
}

fn current(body: &Value, state: &Value, ui: &MeetingUi) -> bool {
    let notes = !entries(&body["excerpt"]["notes"]).is_empty();
    let mut now = excerpt(state, ui, notes);
    if body == &now {
        return true;
    }
    let count = body["count"].as_u64().unwrap_or_default() as usize;
    let rows = entries(&state["segments"]);
    if rows.len() <= count {
        return false;
    }
    let original = &rows[count.saturating_sub(12)..count];
    let turns = entries(&body["excerpt"]["turns"]);
    if original.len() != turns.len()
        || !original.iter().zip(turns).all(|(s, t)| {
            s["id"] == t["id"] && s["speaker"] == t["speaker"] && clip(&s["text"], 800) == t["text"]
        })
    {
        return false;
    }
    now["count"] = body["count"].clone();
    now["transcriptVersion"] = body["transcriptVersion"].clone();
    now["excerpt"]["turns"] = body["excerpt"]["turns"].clone();
    body == &now
}

impl Demo {
    fn preview_coach(&mut self, notes: bool, cx: &mut Context<Self>) {
        if self.meeting_ui.coach.pending {
            return;
        }
        let preview = excerpt(&self.meeting_review, &self.meeting_ui, notes);
        self.meeting_ui.coach = Coach {
            preview: Some(preview),
            ..Default::default()
        };
        cx.notify();
    }
    fn run_coach(&mut self, cx: &mut Context<Self>) {
        let Some(body) = self.meeting_ui.coach.preview.take() else {
            return;
        };
        if !current(&body, &self.meeting_review, &self.meeting_ui) {
            self.meeting_ui.coach.message = tr(
                "Cambió el contexto. Revisa un nuevo extracto.",
                "Context changed. Preview again.",
            )
            .into();
            cx.notify();
            return;
        }
        self.meeting_ui.coach.pending = true;
        let mut payload = body.clone();
        payload["consent"] = json!(true);
        let port = self.port;
        let task = cx.background_executor().spawn(async move {
            request(port, "POST", "/meeting-review/current/coach", Some(payload))
        });
        cx.spawn(async move|this,cx|{
            let response=task.await;
            let _=this.update(cx,|this,cx|{
                if this.meeting_review["callId"]!=body["callId"]{return;}
                let fresh=current(&body,&this.meeting_review,&this.meeting_ui);
                let coach=&mut this.meeting_ui.coach;
                coach.pending=false;
                match response {
                    _ if !fresh=>coach.message=tr("La conversación cambió. Solicita un nuevo análisis.","Conversation changed. Request another analysis.").into(),
                    Ok(value) if value["insufficient"]==true=>coach.message=tr("Aún no hay evidencia suficiente.","Not enough evidence yet.").into(),
                    Ok(value)=>coach.result=Some((body,value)),
                    Err(_)=>coach.message=tr("No se obtuvo un análisis válido. Revisa el proveedor y vuelve a intentarlo.","No valid analysis. Check your provider and try again.").into()
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(crate) fn coach_panel(&self, cx: &Context<Self>) -> gpui::Div {
        let ui = &self.meeting_ui;
        let coach = &ui.coach;
        let state = &self.meeting_review;
        let provider = provider_label(text(&state["providerId"], "")).to_owned();
        let mut block = div().flex().flex_col().gap_2().mb_2().child(theme::section(
            "target",
            tr("Copiloto contextual", "Context coach"),
        ));
        if coach.pending {
            return block.child(secondary(tr(
                "Analizando el extracto…",
                "Analyzing excerpt…",
            )));
        }
        if let Some(body) = &coach.preview {
            if body["transcriptVersion"] != state["transcriptVersion"] {
                block = block.child(secondary(tr(
                    "Hay intervenciones posteriores que no se enviarán.",
                    "Later turns will not be sent.",
                )));
            }
            let e = &body["excerpt"];
            let with_notes = !entries(&e["notes"]).is_empty();
            let fresh = current(body, state, ui);
            let notice = crate::ui_format!(
                "Se enviará este extracto una vez a {provider}. Puede tener costo.",
                "Send this excerpt once to {provider}. Charges may apply."
            );
            block =
                block
                    .child(secondary(notice).text_color(rgb(theme::WARNING)))
                    .children(entries(&e["turns"]).iter().map(|s| {
                        secondary(format!(
                            "{} · {}",
                            text(&s["speaker"], ""),
                            text(&s["text"], "")
                        ))
                    }))
                    .children(entries(&e["goals"]).iter().map(|g| {
                        secondary(format!("{} · {}", tr("Objetivo", "Goal"), text(g, "")))
                    }))
                    .children(entries(&e["notes"]).iter().map(|n| {
                        secondary(format!(
                            "{} · {}",
                            tr("Nota anterior", "Prior note"),
                            text(n, "")
                        ))
                        .text_color(rgb(theme::HINT))
                    }));
            if !fresh {
                block = block
                    .child(secondary(tr("El extracto cambió.", "Excerpt changed.")))
                    .child(
                        button("coach-update")
                            .child(tr("Actualizar extracto", "Refresh excerpt"))
                            .on_click(cx.listener(|this, _, _, cx| this.preview_coach(false, cx))),
                    );
            } else {
                if with_notes
                    || (ui.memory_linked
                        && !ui.memory_busy
                        && ui
                            .memory_facts
                            .iter()
                            .any(|f| ui.call.as_ref().is_some_and(|id| sales::usable(f, id))))
                {
                    block = block.child(
                        button("coach-notes")
                            .child(if with_notes {
                                tr("Quitar notas", "Remove notes")
                            } else {
                                tr(
                                    "Incluir hasta 3 notas validadas",
                                    "Include up to 3 verified notes",
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.preview_coach(!with_notes, cx)
                            })),
                    );
                }
                let send = crate::ui_format!(
                    "Enviar a {provider} y analizar",
                    "Send to {provider} and analyze"
                );
                block = block.child(
                    button("coach-confirm")
                        .aria_label(send.clone())
                        .child(send)
                        .bg(rgb(theme::ACCENT))
                        .text_color(rgb(theme::CANVAS))
                        .on_click(cx.listener(|this, _, _, cx| this.run_coach(cx))),
                );
            }
            return block.child(
                button("coach-cancel")
                    .child(tr("Cancelar", "Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.meeting_ui.coach = Coach::default();
                        cx.notify();
                    })),
            );
        }
        if let Some((body, result)) = &coach.result
            && current(body, state, ui)
        {
            block = block
                .when(
                    body["transcriptVersion"] != state["transcriptVersion"],
                    |v| {
                        v.child(secondary(tr(
                            "Análisis de un extracto anterior",
                            "Analysis of an earlier excerpt",
                        )))
                    },
                )
                .child(heading(text(&result["signal"], "")))
                .child(secondary(format!(
                    "«{}» · {}",
                    text(&result["source"]["text"], ""),
                    text(&result["source"]["speaker"], "")
                )))
                .when_some(result["note"].as_str(), |v, n| {
                    v.child(secondary(format!(
                        "{} · {n}",
                        tr("Nota anterior", "Prior note")
                    )))
                })
                .when_some(
                    result["change"].as_str().filter(|s| !s.is_empty()),
                    |v, s| v.child(secondary(s).text_color(rgb(theme::WARNING))),
                )
                .child(
                    div()
                        .whitespace_normal()
                        .text_color(rgb(theme::HINT))
                        .child(text(&result["question"], "").to_owned()),
                )
                .child(secondary(format!(
                    "{} · {}",
                    tr("Oportunidad", "Opportunity"),
                    text(&result["opportunity"], "")
                )))
                .child(secondary(text(&result["coaching"], "")));
        }
        if !coach.message.is_empty() {
            block = block.child(secondary(coach.message.clone()));
        }
        if provider.is_empty() || entries(&state["segments"]).is_empty() {
            return block.child(secondary(tr(
                "Disponible con una transcripción y un proveedor configurado.",
                "Requires a transcript and a configured provider.",
            )));
        }
        let label = crate::ui_format!(
            "Revisar extracto para {provider}",
            "Preview excerpt for {provider}"
        );
        block.child(
            button("coach-preview")
                .debug_selector(|| "coach-preview".into())
                .aria_label(label.clone())
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| this.preview_coach(false, cx))),
        )
    }
}

#[cfg(test)]
#[test]
fn preview_excludes_notes_by_default_and_never_adds_later_turns() {
    let mut app = gpui::TestAppContext::single();
    app.add_window_view(|_,cx|{
        let mut d=crate::gpui_interaction_tests::fixture_demo(cx);
        let ui=&mut d.meeting_ui;
        let mut state=json!({"callId":"today","providerId":"openai","transcriptVersion":1,"segments":[{"id":"a","speaker":"A","text":"Demo"}]});
        ui.call=Some("today".into());
        ui.memory_linked=true;
        ui.memory_facts=vec![json!({"session_id":"old","text":"Anterior"})];
        let p=excerpt(&state,ui,false);
        assert!(!p.to_string().contains("Anterior"));
        assert!(excerpt(&state,ui,true).to_string().contains("Anterior"));
        state["transcriptVersion"]=json!(2);
        state["segments"].as_array_mut().unwrap().push(json!({"id":"b","text":"Después"}));
        assert!(current(&p,&state,ui));
        assert!(!p.to_string().contains("Después"));
        state["segments"][0]["text"]=json!("Cambio");
        assert!(!current(&p,&state,ui));
        d
    });
}
