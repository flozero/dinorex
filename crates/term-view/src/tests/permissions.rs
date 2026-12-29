//! Links that open apps, and programs that read the clipboard.

use super::*;
use dinorex_ui::{Access, Settings, update_settings};
use gpui::App;

const SSH: &str = "ssh://a.example";

fn click_link(side: &Side, cx: &mut VisualTestContext) {
    let ctrl = Modifiers::control();
    let (at, away) = (side.cell(3.5, 0.5, cx), side.cell(3.5, 9.5, cx));
    cx.simulate_mouse_move(away, None, ctrl);
    cx.simulate_mouse_move(at, None, ctrl);
    side.wait(cx, |view| view.links.is_shown());
    cx.simulate_mouse_down(at, LEFT, ctrl);
    cx.simulate_mouse_up(at, LEFT, ctrl);
    rest(cx);
}

#[gpui::test]
fn a_link_to_an_app_asks_until_it_is_trusted(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([SSH, ""], cx);
    click_link(&side, cx);
    assert!(is_asked(&side, cx));
    cx.simulate_keystrokes("escape");
    assert_eq!(side.opened(), []);

    click_link(&side, cx);
    side.view.update(cx, |view, cx| view.always_accept(cx));
    assert_eq!(side.opened(), [Target::App(SSH.into())]);
    let trusted = cx.update(|_, cx| Settings::get(cx).trusted_links.clone());
    assert_eq!(trusted, "ssh");

    click_link(&side, cx);
    assert!(!is_asked(&side, cx));
    assert_eq!(side.opened(), [Target::App(SSH.into())]);
}

#[gpui::test]
fn the_settings_can_refuse_links_to_apps(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([SSH, ""], cx);
    cx.update(|_, cx| update_settings(cx, |settings| settings.app_links = Access::Never));
    click_link(&side, cx);
    assert!(!is_asked(&side, cx));
    let events: Vec<_> = side.events.try_iter().collect();
    let refused = |event: &TerminalEvent| matches!(event, TerminalEvent::LinkRefused(_));
    assert!(events.iter().any(refused));
    let opened = |event: &TerminalEvent| matches!(event, TerminalEvent::Open(_));
    assert!(!events.iter().any(opened));
}

#[gpui::test]
fn the_settings_answer_for_the_clipboard(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    cx.update(|window, _| window.activate_window());
    for (access, is_read) in [(Access::Never, false), (Access::Always, true)] {
        cx.update(|_, cx| {
            update_settings(cx, |settings| settings.clipboard_access = access);
        });
        side.write(ASK_CLIPBOARD);
        rest(cx);
        assert!(!is_asked(&side, cx));
        // Without a server nobody knows which program asks: it was read, and then kept.
        let kept = |event| matches!(event, TerminalEvent::ClipboardKept);
        assert_eq!(side.events.try_iter().any(kept), is_read, "{access:?}");
    }
}

#[gpui::test]
fn another_computer_is_named_and_always_asks_for_the_clipboard(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([SSH, ""], cx);
    cx.update(|window, _| window.activate_window());
    side.view
        .update(cx, |view, _| view.set_host(Some("Studio".into())));
    let shown = |cx: &mut VisualTestContext| {
        let lines = |view: &TerminalView, window: &Window, cx: &App| view.prompt_lines(window, cx);
        cx.update(|window, cx| lines(side.view.read(cx), window, cx).unwrap())
    };
    click_link(&side, cx);
    assert_eq!(shown(cx), [SSH, "On Studio"]);
    cx.simulate_keystrokes("escape");

    cx.update(|_, cx| update_settings(cx, |settings| settings.clipboard_access = Access::Always));
    side.write(ASK_CLIPBOARD);
    rest(cx);
    assert!(is_asked(&side, cx));
    assert_eq!(shown(cx).last().unwrap(), "On Studio");
}
