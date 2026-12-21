use super::*;
mod calendar;

fn tr(es: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::english() { en } else { es }
}

pub(super) fn failure(code:&str)->&'static str {
    match code {
        "HTTP 401"=>tr("La sesión venció. Vuelve a conectar tu cuenta.","Session expired. Reconnect your account."),
        "HTTP 403"=>tr("Permisos insuficientes. Revisa el acceso de la cuenta.","Insufficient permissions. Check account access."),
        "HTTP 429"=>tr("Límite de solicitudes. Espera antes de reintentar.","Rate limit reached. Wait before retrying."),
        "Timeout"=>tr("Tiempo de espera agotado. Revisa la conexión.","Request timed out. Check your connection."),
        "Configuration"|"Account changed"=>tr("Esta conexión aún no está configurada. Solicita ayuda a tu administrador.","This connection is not set up yet. Contact your administrator."),
        _=>tr("Servicio no disponible. Revisa la conexión.","Service unavailable. Check the connection."),
    }
}

#[derive(Default)]
pub(super) struct Sources {
    rows: Vec<Value>,
    pub(super) calendar:calendar::Selector,
    busy: bool,
    pub(super) status: String,
}

fn csv_cell(input: &str) -> String {
    let clean = input.replace(['\r', '\n', '\t'], " ");
    let prefix = if clean.trim_start().starts_with(['=', '+', '-', '@']) { "'" } else { "" };
    format!("\"{prefix}{}\"", clean.replace('"', "\"\""))
}

pub(super) fn crm_csv(report: &Value, client: &str) -> String {
    let mut csv = String::from("\u{feff}Client,Action,Owner,Date,Status,Source IDs\r\n");
    for item in entries(&report["commitments"]) {
        let sources = entries(&item["evidence"]).iter()
            .filter_map(|v| v["segmentId"].as_str()).collect::<Vec<_>>().join(" | ");
        let row = [client, text(&item["action"], ""), text(&item["owner"], ""),
            text(&item["date"], ""), "Pending verification", &sources];
        csv.push_str(&row.map(csv_cell).join(","));
        csv.push_str("\r\n");
    }
    csv
}

pub(super) fn follow_up(report: &Value) -> String {
    let mut out = tr("Hola,\n\nGracias por la reunión. ¿Podrían revisar estos puntos y confirmar si reflejan lo conversado?\n",
                     "Hello,\n\nThanks for meeting. Could you check whether these points reflect our discussion?\n").to_owned();
    for row in entries(&report["commitments"]) {
        let action = text(&row["action"], "");
        let owner = text(&row["owner"], tr("responsable por definir","owner pending"));
        let date = text(&row["date"], tr("fecha por definir","date pending"));
        out.push_str(&format!("\n• {action} — {owner} · {date}"));
    }
    for question in entries(&report["unknowns"]).iter().filter_map(Value::as_str) {
        out.push_str(&format!("\n• {} · {question}", tr("Por aclarar","Open question")));
    }
    out.push_str(tr("\n\nMuchas gracias.","\n\nThank you."));
    out
}

impl Demo {
    pub(crate) fn load_source(&mut self, provider: &'static str, cx: &mut Context<Self>) {
        if self.meeting_ui.sources.busy { return; }
        if cfg!(target_os="macos") && matches!(provider,"google"|"outlook"){
            self.meeting_ui.sources=Sources::default();
            self.meeting_ui.sources.calendar.provider=Some(provider);
            self.meeting_ui.sources.calendar.direct=!cfg!(test) && crate::pilot_profile().join(".env.integrations").is_file();
            cx.notify();
            return
        }
        self.query_source(provider,cx);
    }
    fn query_source(&mut self,provider:&'static str,cx:&mut Context<Self>){
        if self.meeting_ui.sources.busy{return}
        let call = self.meeting_ui.call.clone();
        let picker = (provider == "ics").then(|| cx.prompt_for_paths(gpui::PathPromptOptions {
            files:true, directories:false, multiple:false,
            prompt:Some(tr("Elegir calendario .ics","Choose .ics calendar").into()),
        }));
        self.meeting_ui.sources = Sources { busy:true, status:tr("Consultando…","Loading…").into(), ..Default::default() };
        cx.notify();
        cx.spawn(async move |this,cx| {
            let path = match picker {
                Some(p) => p.await.ok().and_then(Result::ok).flatten().and_then(|mut paths| paths.pop()),
                None => None,
            };
            let result = if provider=="ics" && path.is_none() {
                Err(tr("Selección cancelada","Selection cancelled").to_owned())
            } else {
                cx.background_executor().spawn(async move { crate::client_memory::integration(provider,path) }).await
            };
            let _ = this.update(cx, |this,cx| {
                if this.meeting_ui.call != call { return; }
                let state = &mut this.meeting_ui.sources;
                state.busy = false;
                state.status = match result {
                    Ok(value) if value["error"].is_string() => format!("{provider} · {}", failure(text(&value["error"],""))),
                    Ok(value) => {
                        state.rows = entries(&value["rows"]).to_vec();
                        if matches!(provider,"ics"|"google"|"outlook") {
                            this.meeting_ui.workspace.events=state.rows.clone();
                            this.meeting_ui.workspace.events.sort_by_key(|row|row["time"].as_u64().unwrap_or(u64::MAX));
                        }
                        if state.rows.is_empty() { tr("Sin resultados","No results").into() }
                        else { tr("Elige un resultado para preparar un borrador.","Select a result to prepare a draft.").into() }
                    }
                    Err(e) if provider=="ics" && e==tr("Selección cancelada","Selection cancelled") => e,
                    Err(_) if provider=="ics"=>tr("No se pudo leer el archivo ICS. Comprueba el formato y tamaño.","Unable to read ICS. Check format and size.").into(),
                    Err(_)=>failure("Configuration").into(),
                };
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn event_draft(&mut self,name:String,start:String) {
        self.agenda_draft=Some(json!({"client":name,"context":start,"purpose":"descubrimiento",
            "objectives":[{"id":"goal","text":tr("Acordar el objetivo de la reunión","Agree on the meeting goal"),"priority":1},
                          {"id":"next","text":tr("Definir responsables y próximas fechas","Set owners and next dates"),"priority":2}]}));
        self.agenda_message=tr("Revisa la pauta antes de guardarla.","Review the agenda before saving.").into();
    }

    pub(super) fn source_panel(&self, cx: &Context<Self>) -> gpui::Div {
        let state = &self.meeting_ui.sources;
        let controls = &self.capture_ui.buttons;
        panel().child(theme::section("link",tr("Calendario y CRM","Calendar & CRM")))
            .child(secondary(tr("Importa un evento o una empresa sin modificar la cuenta de origen.",
                                "Import an event or company without changing the source account.")))
            .children([
                [("google","Google Calendar"),("outlook","Outlook"),("ics",tr("Abrir ICS","Open ICS"))].as_slice(),
                [("hubspot","HubSpot"),("salesforce","Salesforce")].as_slice()
            ].into_iter().map(|group| div().flex().flex_wrap().gap_2().children(group.iter().map(|&(id,label)| {
                let color=match id {
                    "google"=>0x8db8ff, "outlook"=>0x61cbfb, "hubspot"=>0xff9879,
                    "salesforce"=>0x66c9ff, _=>theme::HINT,
                };
                controls.button(id,cx).aria_label(label).flex().items_center().gap_2().px_2()
                    .hover(|s|s.bg(rgb(theme::HOVER)))
                    .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                    .child(label).on_click(cx.listener(move |this,_,_,cx| this.load_source(id,cx)))
            }))))
            .child(self.web_status(cx))
            .children(self.meeting_ui.web.events.iter().enumerate().filter(|(_,row)|row["time"].as_u64().unwrap_or_default()>=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64).map(|(i,row)|{
                let name=text(&row["name"],tr("Reunión","Meeting")).to_owned();
                let start=text(&row["start"],"").to_owned();
                button(("web-event",i)).child(format!("{start} · {name}")).child(secondary(self.meeting_ui.web.label(row).unwrap_or_default()))
                    .on_click(cx.listener(move|this,_,_,cx|{this.event_draft(name.clone(),start.clone());cx.notify()}))
            }))
            .child(self.calendar_setup(cx))
            .when(!state.status.is_empty(), |v| v.child(secondary(state.status.clone())))
            .children(state.rows.iter().enumerate().map(|(index,row)| {
                let name = text(&row["name"],"").to_owned();
                let start = text(&row["start"],"").to_owned();
                let company = row["kind"]=="company";
                let label = if company { name.clone() } else { format!("{start} · {name}") };
                controls.button(("source-item",index),cx).aria_label(label.clone()).child(label)
                    .on_click(cx.listener(move |this,_,_,cx| {
                        if company {
                            this.meeting_ui.memory_name_draft=Some(name.clone());this.meeting_ui.memory_message.clear();
                            this.meeting_ui.sources.status=tr("Confirma el nombre en Contexto del cliente.","Confirm the name under Client context.").into();
                        } else {
                            this.event_draft(name.clone(),start.clone());
                        }
                        this.capture_ui.buttons.scroll.set_offset(Default::default());
                        cx.notify();
                    }))
            }))
            .when(!state.rows.is_empty(), |v| v.child(controls.button("clear-source",cx)
                .on_click(cx.listener(|this,_,_,cx| { this.meeting_ui.sources=Sources::default(); cx.notify(); }))
                .child(tr("Cerrar resultados","Close results"))))
    }

    pub(super) fn delivery_buttons(&self, report: &Value, cx: &Context<Self>) -> gpui::Div {
        let controls=&self.capture_ui.buttons;
        let tasks = !entries(&report["commitments"]).is_empty();
        div().flex().flex_wrap().gap_2()
            .when(tasks, |v| v.child(controls.button("crm-csv",cx).child(tr("Exportar CSV para CRM","Export CRM CSV"))
                .on_click(cx.listener(|this,_,_,cx| {
                    if let Some(report)=current_report(&this.meeting_review) {
                        let csv=crm_csv(report,text(&this.meeting_review["agenda"]["client"],""));
                        this.export_document(csv,"seguimiento.csv",cx);
                    }
                }))))
            .when(tasks || !entries(&report["unknowns"]).is_empty(), |v| v.child(controls.button("follow-up",cx)
                .child(tr("Copiar borrador de correo","Copy follow-up draft"))
                .on_click(cx.listener(|this,_,_,cx| {
                    if let Some(report)=current_report(&this.meeting_review) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(this.meeting_ui.followup.edits[1].clone().unwrap_or_else(||follow_up(report))));
                        this.meeting_ui.review_message=tr("Borrador copiado. Revisa los puntos antes de enviarlo.",
                                                           "Draft copied. Review it before sending.").into();
                        cx.notify();
                    }
                }))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_escapes_formulas_and_omits_quotes_from_transcript() {
        let r=json!({"commitments":[{"action":" =SUM(1,2)","owner":"A \"B\"","date":null,
            "evidence":[{"segmentId":"s1","quote":"private verbatim"}]}]});
        let csv=crm_csv(&r,"@client");
        assert!(csv.contains("'@client") && csv.contains("' =SUM") && csv.contains("A \"\"B\"\""));
        assert!(csv.contains("Pending verification") && csv.contains("s1") && !csv.contains("private verbatim"));
        assert!(!follow_up(&r).contains("private verbatim"));
    }
}
