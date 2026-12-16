use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{Element, Event, HtmlElement, MediaQueryList, Window};

const KEY: &str = "nexus-echo-theme";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::System => "Sistema",
            Self::Light => "Claro",
            Self::Dark => "Oscuro",
        }
    }

    fn value(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

struct Controls {
    window: Window,
    system: MediaQueryList,
    root: Element,
    button: Option<HtmlElement>,
    preference: Cell<Theme>,
    timer: Cell<Option<i32>>,
    animation_end: Closure<dyn FnMut()>,
}

impl Controls {
    fn apply(&self, animate: bool) {
        if animate {
            let _ = self.root.class_list().add_1("theme-changing");
            if let Some(timer) = self.timer.take() {
                self.window.clear_timeout_with_handle(timer);
            }
            self.timer.set(
                self.window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                        self.animation_end.as_ref().unchecked_ref(),
                        240,
                    )
                    .ok(),
            );
        }

        let preference = self.preference.get();
        let theme = match preference {
            Theme::System if self.system.matches() => Theme::Dark,
            Theme::System => Theme::Light,
            explicit => explicit,
        };
        let _ = self.root.set_attribute("data-theme", theme.value());
        if let Some(button) = &self.button {
            let label = format!("Tema: {}", preference.label());
            button.set_text_content(Some(&label));
            let _ = button.set_attribute(
                "aria-label",
                &format!("{label}. Cambiar a {}", preference.next().label()),
            );
        }
    }
}

pub fn install(window: &Window) -> Result<(), JsValue> {
    let Some(document) = window.document() else {
        return Ok(());
    };
    let Some(root) = document.document_element() else {
        return Ok(());
    };
    let Some(system) = window.match_media("(prefers-color-scheme: dark)")? else {
        return Ok(());
    };
    let button = document
        .query_selector("[data-theme-toggle]")?
        .and_then(|element| element.dyn_into::<HtmlElement>().ok());
    let preference = match window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|store| store.get_item(KEY).ok().flatten())
        .as_deref()
    {
        Some("dark") => Theme::Dark,
        Some("light") => Theme::Light,
        _ => Theme::System,
    };
    let animation_end = Closure::<dyn FnMut()>::new({
        let root = root.clone();
        move || {
            let _ = root.class_list().remove_1("theme-changing");
        }
    });
    let controls = Rc::new(Controls {
        window: window.clone(),
        system: system.clone(),
        root,
        button: button.clone(),
        preference: Cell::new(preference),
        timer: Cell::default(),
        animation_end,
    });
    if let Some(button) = button {
        button.set_hidden(false);
        let controls = controls.clone();
        let click = Closure::<dyn FnMut(Event)>::new(move |_| {
            let next = controls.preference.get().next();
            controls.preference.set(next);
            if let Some(store) = controls.window.local_storage().ok().flatten() {
                let _ = store.set_item(KEY, next.value());
            }
            controls.apply(true);
        });
        button.add_event_listener_with_callback("click", click.as_ref().unchecked_ref())?;
        click.forget();
    }
    let change = Closure::<dyn FnMut(Event)>::new({
        let controls = controls.clone();
        move |_| {
            if controls.preference.get() == Theme::System {
                controls.apply(true);
            }
        }
    });
    system.add_event_listener_with_callback("change", change.as_ref().unchecked_ref())?;
    change.forget();
    controls.apply(false);
    Ok(())
}
