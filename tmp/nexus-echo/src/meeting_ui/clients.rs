use super::*;
impl Demo {
    fn create_memory_client(&mut self, link: bool, cx: &mut Context<Self>) {
        let ui = &mut self.meeting_ui;
        if ui.memory_busy {
            return;
        }
        let Some(name) = ui
            .memory_name_draft
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            ui.memory_message =
                tr("Escribe el nombre del cliente.", "Enter the client name.").into();
            cx.notify();
            return;
        };
        if link && (ui.call.is_none() || ui.memory_linked) {
            ui.memory_message = tr(
                "Abre una reunión sin cliente para vincularlo.",
                "Open a meeting without a client first.",
            )
            .into();
            cx.notify();
            return;
        }
        let call = if link { ui.call.clone() } else { None };
        let target = call.clone();
        ui.memory_busy = true;
        ui.memory_message = tr("Guardando…", "Saving…").into();
        let task = cx.background_executor().spawn(async move {
            crate::client_memory::run("newClient", target.as_deref(), Some(&name))
        });
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                let ui=&mut this.meeting_ui;
                if link && ui.call!=call{return}
                ui.memory_busy=false;
                match result{
                    Ok(value)=>{
                        ui.memory_name_draft=None;
                        ui.memory_clients.clear();
                        ui.workspace.selected=value["id"].as_str().map(str::to_owned);
                        if link{
                            ui.memory_linked=true;ui.client_name=value["name"].as_str().map(str::to_owned);
                            ui.memory_facts.clear();ui.memory_unlink_confirmation=false;
                            ui.memory_message=tr("Cliente creado y vinculado a la reunión.","Client created and linked to this meeting.").into();
                        }else{ui.memory_message=tr("Cliente creado.","Client created.").into()}
                        if this.page==Page::Clients{this.refresh_workspace(cx)}
                    }
                    Err(_)=>ui.memory_message=tr("No pudimos guardar el cliente. Revisa si la reunión ya tiene uno e inténtalo nuevamente.","Could not save. Check whether a client is already linked and try again.").into()
                }
                cx.notify()
            });
        }).detach();
        cx.notify()
    }
    pub(super) fn client_form(&self, meeting: bool, cx: &Context<Self>) -> gpui::Div {
        let ui = &self.meeting_ui;
        let link = meeting && !ui.memory_linked;
        let mut form = div().flex().flex_col().gap_2();
        if let Some(name) = &ui.memory_name_draft {
            let label = tr("Nombre del cliente o empresa", "Client or company name");
            let save = if link {
                tr("Crear y vincular", "Create and link")
            } else {
                tr("Crear cliente", "Create client")
            };
            form = form
                .child(secondary(label))
                .child(
                    div()
                        .id("client-name")
                        .debug_selector(|| "client-name".into())
                        .role(Role::TextInput)
                        .aria_label(label)
                        .track_focus(&ui.name_focus)
                        .p_2()
                        .rounded_md()
                        .bg(rgb(theme::CONTROL))
                        .border_1()
                        .border_color(rgb(theme::EDGE))
                        .focus(|v| v.border_color(rgb(theme::ACCENT)))
                        .cursor_text()
                        .when(name.is_empty(), |v| v.text_color(rgb(theme::MUTED)))
                        .child(div().truncate().child(if name.is_empty() {
                            tr("Ej. Estudio Andes", "e.g. Acme Studio").to_string()
                        } else {
                            name.clone()
                        }))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.meeting_ui.name_focus.focus(window, cx)
                        }))
                        .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                            let ui = &mut this.meeting_ui;
                            if ui.memory_busy {
                                return;
                            }
                            let Some(name) = ui.memory_name_draft.as_mut() else {
                                return;
                            };
                            let k = &e.keystroke;
                            let cmd = k.modifiers.platform || k.modifiers.control;
                            match k.key.as_str() {
                                "escape" => ui.memory_name_draft = None,
                                "enter" => {
                                    this.create_memory_client(link, cx);
                                    cx.stop_propagation();
                                    return;
                                }
                                "backspace" => {
                                    if cmd {
                                        name.clear()
                                    } else {
                                        name.pop();
                                    }
                                }
                                _ => {
                                    let input = match k.key.as_str() {
                                        "v" if cmd => {
                                            cx.read_from_clipboard().and_then(|i| i.text())
                                        }
                                        "space" => Some(" ".into()),
                                        _ if !cmd => k.key_char.clone(),
                                        _ => None,
                                    };
                                    let Some(input) = input else { return };
                                    name.extend(
                                        input
                                            .chars()
                                            .filter(|c| !c.is_control())
                                            .take(200usize.saturating_sub(name.chars().count())),
                                    );
                                }
                            }
                            ui.memory_message.clear();
                            cx.stop_propagation();
                            cx.notify()
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            button("memory-create")
                                .debug_selector(|| "memory-create".into())
                                .child(save)
                                .aria_label(save)
                                .bg(rgb(theme::ACCENT))
                                .text_color(rgb(theme::CANVAS))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.create_memory_client(link, cx)
                                })),
                        )
                        .child(
                            button("cancel-client")
                                .child(tr("Cancelar", "Cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.meeting_ui.memory_busy {
                                        this.meeting_ui.memory_name_draft = None;
                                        this.meeting_ui.memory_message.clear();
                                        cx.notify()
                                    }
                                })),
                        ),
                );
        } else {
            form = form.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        button("new-client")
                            .debug_selector(|| "new-client".into())
                            .child(tr("Nuevo cliente", "New client"))
                            .aria_label(tr("Nuevo cliente", "New client"))
                            .bg(rgb(theme::ACCENT))
                            .text_color(rgb(theme::CANVAS))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let ui = &mut this.meeting_ui;
                                ui.memory_name_draft = Some(String::new());
                                ui.memory_clients.clear();
                                ui.memory_message.clear();
                                let focus = ui.name_focus.clone();
                                window.on_next_frame(move |window, cx| focus.focus(window, cx));
                                cx.notify()
                            })),
                    )
                    .when(meeting, |v| {
                        v.child(
                            button("memory-clients")
                                .child(tr("Elegir cliente", "Choose client"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.memory_action(None, cx)),
                                ),
                        )
                    }),
            );
        }
        form.when(!ui.memory_message.is_empty(), |v| {
            v.child(secondary(ui.memory_message.clone()))
        })
    }
}

#[cfg(test)]
#[test]
fn type_client_name_without_clipboard() {
    let mut app = gpui::TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| {
        let mut d = crate::gpui_interaction_tests::fixture_demo(cx);
        d.page = Page::Clients;
        d
    });
    cx.simulate_resize(gpui::size(px(1120.), px(800.)));
    cx.update(|window, app| window.draw(app).clear(app));
    let new = cx.debug_bounds("new-client").unwrap();
    cx.simulate_click(new.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, app| window.draw(app).clear(app));
    let input = cx.debug_bounds("client-name").unwrap();
    cx.simulate_click(input.center(), gpui::Modifiers::none());
    cx.simulate_keystrokes("a n d e s");
    cx.update(|_, app| {
        assert_eq!(
            view.read(app).meeting_ui.memory_name_draft.as_deref(),
            Some("andes")
        )
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, app| assert!(view.read(app).meeting_ui.memory_name_draft.is_none()));
}
