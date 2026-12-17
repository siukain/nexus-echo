//! Exercise real AppKit windows with a synthetic meeting and in-process clicks.
use super::*;
use crate::tray::Action;
pub(super) fn run() {
    application().run(|cx| {
        let opening = cx.open_window(WindowOptions::default(), |_, cx| cx.new(fixture_demo));
        cx.activate(true);
        cx.spawn(async move |cx| {
            let main = opening.await.unwrap();
            main.update(cx, |demo, _, _| demo.tray.check_icon())
                .unwrap();
            let mut previous = None;
            for i in 0..6 {
                main.update(cx, |demo, _, cx| {
                    assert!(demo.compact_windows.is_empty());
                    if i != 3 {
                        demo.tray_action(Action::IconDown, cx);
                        demo.tray_action(Action::IconUp, cx);
                    } else {
                        demo.open_compact(cx)
                    }
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(650))
                    .await;
                let panel = main
                    .update(cx, |demo, _, cx| {
                        cx.windows()
                            .into_iter()
                            .find(|h| demo.compact_windows.contains(&h.window_id()))
                            .expect("panel missing")
                    })
                    .unwrap();
                if let Some(last) = previous {
                    assert_eq!(last, panel);
                }
                previous = Some(panel);
                panel
                    .update(cx, |_, window, _| {
                        assert!(compact_ui::native_panel(window).unwrap().isVisible());
                    })
                    .unwrap();
                main.update(cx, |demo, _, cx| {
                    assert_eq!(demo.compact_pinned, i >= 3);
                    demo.tray_action(Action::IconDown, cx);
                    demo.tray_action(Action::IconUp, cx);
                    demo.finish_panel_blur(cx);
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                panel
                    .update(cx, |_, window, _| {
                        assert!(!compact_ui::native_panel(window).unwrap().isVisible());
                    })
                    .unwrap();
                main.update(cx, |demo, window, cx| {
                    assert!(compact_ui::native_panel(window).unwrap().isVisible());
                    assert_eq!(cx.windows().len(), 2);
                    assert!(
                        demo.compact_windows.is_empty(),
                        "tray toggle failed on cycle {i}"
                    )
                })
                .unwrap();
                println!("CLOSED {i}");
            }
            println!("NEXUS_PANEL_READY");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
