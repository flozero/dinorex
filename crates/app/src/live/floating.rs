//! Floating windows: what the actions do, and what another client changes.

use super::*;
use crate::core::Badge;
use crate::window_frame::content_bounds;
use dinorex_ui::Metrics;
use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, PlatformInput, point,
    px,
};

const PLACE: Rect = Rect {
    x: 0.2,
    y: 0.2,
    w: 0.5,
    h: 0.5,
};

/// The tab as the server has it, for a session with one tab.
fn view(rex: &Rex, session: &SessionId) -> rex_client::Window {
    let session = serde_json::json!({ "session_id": session });
    let view = rex.call("session.view", session).wait().unwrap();
    let view: Session = serde_json::from_value(view).unwrap();
    view.windows.into_iter().next().expect("a tab")
}

fn tiled(tab: &rex_client::Window) -> Vec<BlockId> {
    let layout = tab.tiled().and_then(|layer| layer.layout.as_ref());
    let blocks = layout.map(Node::blocks).unwrap_or_default();
    blocks.into_iter().cloned().collect()
}

/// The pane in front last.
fn floating(tab: &rex_client::Window) -> Vec<BlockId> {
    let blocks = tab.floating().flat_map(|layer| &layer.blocks);
    blocks.map(|block| block.id.clone()).collect()
}

fn minimized(tab: &rex_client::Window) -> usize {
    let floating = tab.floating();
    floating.filter(|layer| layer.is_minimized()).count()
}

struct Lab {
    server: Server,
    rex: Rex,
    session: SessionId,
}

/// A session with one tab of two panes. The right one has the focus.
fn lab() -> Lab {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, _) = session(&rex, 1);
    let first = tiled(&view(&rex, &session)).remove(0);
    let split = NewSplit {
        anchor: Anchor::Block(first),
        direction: Direction::Horizontal,
        side: Side::After,
        ratio: 0.5,
        block: cat(),
        focus: true,
    };
    rex.split(&session, &split).unwrap();
    Lab {
        server,
        rex,
        session,
    }
}

impl Lab {
    fn open<'a>(&self, cx: &'a mut TestAppContext) -> TestApp<'a> {
        let mut app = TestApp::open(&self.server.socket(), vec![showing(&self.session)], cx);
        app.rest();
        app
    }

    fn view(&self) -> rex_client::Window {
        view(&self.rex, &self.session)
    }

    /// Closes the pane without the question about its program.
    fn close(&self, app: &mut TestApp, pane: &BlockId) {
        let closing = Closing::Panes(self.session.clone(), vec![pane.clone()]);
        app.workspace(0, |workspace, _, cx| workspace.close(closing, cx));
        app.rest();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_floats_and_comes_back_to_its_place(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    let before = lab.view();
    let panes = tiled(&before);

    app.run(0, "pane.float");
    app.rest();
    let tab = lab.view();
    assert_eq!(tiled(&tab), panes[..1]);
    assert_eq!(floating(&tab), panes[1..]);
    assert_eq!(tab.focused_block.as_ref(), Some(&panes[1]));

    // The last pane of the layout stays there.
    lab.rex.focus_block(&lab.session, &panes[0]).unwrap();
    app.rest();
    app.run(0, "pane.float");
    app.rest();
    assert_eq!(tiled(&lab.view()), panes[..1]);

    lab.rex.focus_block(&lab.session, &panes[1]).unwrap();
    app.rest();
    app.run(0, "pane.float");
    app.rest();
    assert_eq!(tiled(&lab.view()), panes, "on the same side as before");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_floating_pane_takes_the_place_of_the_last_one(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.float");
    app.rest();
    let tab = lab.view();
    let (last, float) = (tiled(&tab).remove(0), floating(&tab).remove(0));

    lab.close(&mut app, &last);
    let tab = lab.view();
    assert_eq!(tiled(&tab), [float]);
    assert_eq!(floating(&tab), []);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_takes_the_place_of_the_last_one_that_ends_by_itself(cx: &mut TestAppContext) {
    let lab = lab();
    let only = WindowMemory {
        tab: Some(lab.view().id.to_string()),
        only_tab: true,
        ..showing(&lab.session)
    };
    let windows = vec![showing(&lab.session), only];
    let mut app = TestApp::open(&lab.server.socket(), windows, cx);
    app.rest();
    app.run(1, "pane.new_floating");
    app.rest();
    app.run(1, "pane.new_floating");
    app.rest();
    app.run(1, "pane.new_floating");
    app.rest();
    app.run(1, "pane.minimize_floating");
    app.rest();
    let before = lab.view();
    assert_eq!(minimized(&before), 1);
    let mut left = floating(&before);
    let mut shown = before.floating().filter(|layer| !layer.is_minimized());
    let front = shown.next_back().unwrap().blocks[0].id.clone();
    left.retain(|pane| *pane != front);
    lab.rex
        .label_window(&lab.session, &before.id, "mine")
        .unwrap();

    app.core.update(app.cx, |core, cx| {
        core.mark(cx, |marks| marks.set_muted(&before.id, true))
    });

    // As when its program ends.
    for pane in tiled(&before) {
        lab.rex
            .close_block(&lab.session, &pane, Duration::ZERO)
            .unwrap();
    }
    app.rest_for(Duration::from_secs(1));
    let tab = lab.view();
    assert_eq!(tiled(&tab), [front], "the front one that is on screen");
    assert_eq!(floating(&tab), left);
    assert_eq!(minimized(&tab), 1);
    assert_eq!(tab.label, "mine");
    let is_muted = |core: &Core, _: &gpui::App| core.marks().is_muted(&tab.id);
    assert!(app.core.read_with(app.cx, is_muted));
    assert_eq!(
        TestApp::server_tabs(&lab.rex, &lab.session).unwrap().len(),
        1
    );
    assert_eq!(app.window_count(), 2);
    for window in 0..2 {
        assert_eq!(app.tab(window).as_ref(), Some(&tab.id));
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_layout_that_someone_has_emptied_stays_empty(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.float");
    app.rest();
    let tab = lab.view();
    let (last, float) = (tiled(&tab).remove(0), floating(&tab).remove(0));
    lab.rex.float_block(&lab.session, &last, PLACE).unwrap();
    app.rest();
    assert_eq!(tiled(&lab.view()), []);

    // Docked, a pane is a tab of its own.
    lab.rex
        .close_block(&lab.session, &last, Duration::ZERO)
        .unwrap();
    app.rest();
    app.run(0, "pane.float");
    app.rest();
    let tab = lab.view();
    assert_eq!(tiled(&tab), [float]);
    assert_eq!(app.tab(0), Some(tab.id));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn undo_close_brings_floating_windows_back(cx: &mut TestAppContext) {
    let lab = lab();
    lab.rex.new_window(&lab.session, &cat(), false).unwrap();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    let before = lab.view();
    let float = floating(&before).remove(0);

    lab.close(&mut app, &float);
    assert_eq!(floating(&lab.view()), []);
    app.run(0, "session.undo_close");
    app.rest();
    assert_eq!(floating(&lab.view()), std::slice::from_ref(&float));
    assert_eq!(lab.view().focused_block, Some(float));

    let closing = Closing::Tabs(lab.session.clone(), vec![before.id.clone()]);
    app.workspace(0, |workspace, _, cx| workspace.close(closing, cx));
    app.rest();
    assert_ne!(lab.view().id, before.id);
    app.run(0, "session.undo_close");
    app.rest();
    let back = lab.view();
    assert_eq!(back.id, before.id);
    assert_eq!(tiled(&back), tiled(&before));
    assert_eq!(floating(&back), floating(&before));
    assert_eq!(app.tab(0), Some(before.id));

    // The floating pane has taken the place of the last one of the layout: both are there.
    let float = floating(&back).remove(0);
    for pane in tiled(&back) {
        lab.close(&mut app, &pane);
    }
    assert_eq!(tiled(&lab.view()), std::slice::from_ref(&float));
    app.run(0, "session.undo_close");
    app.rest();
    let tab = lab.view();
    assert_eq!(tab.blocks().count(), 2);
    assert_eq!(app.tab(0), Some(tab.id));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_same_key_minimizes_and_brings_back(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    app.run(0, "pane.new_floating");
    app.rest();
    let tab = lab.view();
    let floats = floating(&tab);
    assert_eq!(floats.len(), 2);
    let places: Vec<_> = tab.floating().map(|layer| layer.bounds.x).collect();
    assert!(places[0] < places[1], "one does not hide the other");

    app.run(0, "pane.minimize_floating");
    app.rest();
    let tab = lab.view();
    assert_eq!(minimized(&tab), 1);
    assert_ne!(tab.focused_block.as_ref(), Some(&floats[1]));
    app.run(0, "pane.minimize_floating");
    app.rest();
    let tab = lab.view();
    assert_eq!(minimized(&tab), 0);
    assert_eq!(tab.focused_block.as_ref(), Some(&floats[1]));

    app.run(0, "pane.minimize_all_floating");
    app.rest();
    assert_eq!(minimized(&lab.view()), 2);
    app.run(0, "pane.minimize_all_floating");
    app.rest();
    let tab = lab.view();
    assert_eq!(minimized(&tab), 0);
    assert_eq!(floating(&tab), floats, "in the same order");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn another_client_moves_and_raises_a_window(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    app.run(0, "pane.new_floating");
    app.rest();
    let layers: Vec<_> = lab
        .view()
        .floating()
        .map(|layer| layer.id.clone())
        .collect();

    lab.rex
        .resize_layer(&lab.session, &layers[0], PLACE)
        .unwrap();
    lab.rex.raise_layer(&lab.session, &layers[0]).unwrap();
    app.rest();
    let session = app.state().session(&lab.session).unwrap().clone();
    let seen: Vec<_> = session.windows[0].floating().collect();
    assert_eq!(seen[1].id, layers[0]);
    assert!((seen[1].bounds.w - PLACE.w).abs() < 1e-6);

    lab.rex.minimize_layer(&lab.session, &layers[0]).unwrap();
    app.rest();
    let session = app.state().session(&lab.session).unwrap().clone();
    assert_eq!(minimized(&session.windows[0]), 1);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_zoom_stays_under_a_floating_window(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.zoom");
    app.rest();
    let zoomed = lab.view().tiled_zoomed_block;
    assert!(zoomed.is_some());
    app.run(0, "pane.new_floating");
    app.rest();
    let tab = lab.view();
    assert_eq!(tab.tiled_zoomed_block, zoomed);
    let float = floating(&tab).remove(0);
    assert_eq!(tab.focused_block.as_ref(), Some(&float));

    app.run(0, "pane.zoom");
    app.rest();
    let tab = lab.view();
    assert!(tab.is_zoomed(&float));
    assert!(!tab.is_visible(&zoomed.clone().unwrap()));
    app.run(0, "pane.zoom");
    app.rest();
    let tab = lab.view();
    assert!(!tab.is_zoomed(&float));
    assert_eq!(tab.tiled_zoomed_block, zoomed);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_window_of_the_focused_pane_comes_to_the_front(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    app.run(0, "pane.new_floating");
    app.rest();
    let floats = floating(&lab.view());
    for _ in 0..4 {
        app.run(0, "pane.focus_previous");
        app.rest();
        let tab = lab.view();
        let focused = tab.focused_block.clone().unwrap();
        if floats.contains(&focused) {
            assert_eq!(floating(&tab).last(), Some(&focused));
        }
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_arrows_move_and_resize_a_window(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    let place = |lab: &Lab| lab.view().floating().next().unwrap().bounds;
    let before = place(&lab);
    app.run(0, "pane.move.left");
    app.rest();
    let after = place(&lab);
    assert!(after.x < before.x && (after.w - before.w).abs() < 1e-6);
    // Inside the window, a split has a divider to move.
    app.run(0, "pane.split.right");
    app.rest();
    let tab = lab.view();
    assert_eq!(floating(&tab).len(), 2);
    assert_eq!(tab.floating().count(), 1);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_minimized_pane_keeps_its_news_until_it_comes_back(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    let pane = tiled(&lab.view()).remove(1);
    app.run(0, "pane.float");
    app.rest();
    app.run(0, "pane.minimize_floating");
    app.rest();
    assert_eq!(minimized(&lab.view()), 1);

    // `cat` gives it back.
    let text = serde_json::json!({ "data": "\x1b]7501;state=done\x1b\\\n" });
    let written = lab.rex.call_block(&lab.session, &pane, "write", text);
    written.wait().unwrap();
    app.rest();
    let badge = |app: &mut TestApp| app.core.read_with(app.cx, |core, _| core.badge(&pane));
    assert_eq!(badge(&mut app), Some(Badge::Done));

    app.workspace(0, |_, window, _| window.activate_window());
    app.rest();
    assert_eq!(badge(&mut app), Some(Badge::Done), "it is not on screen");
    app.run(0, "client.navigate.back");
    app.rest();
    let tab = lab.view();
    assert_eq!(minimized(&tab), 0);
    assert_eq!(tab.focused_block.as_ref(), Some(&pane));
    assert_eq!(badge(&mut app), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn escape_puts_a_window_back_wherever_the_pointer_is(cx: &mut TestAppContext) {
    let lab = lab();
    let mut app = lab.open(cx);
    app.run(0, "pane.new_floating");
    app.rest();
    let place = |lab: &Lab| lab.view().floating().next().unwrap().bounds;
    let before = place(&lab);
    // The middle of its header.
    let header = app.workspace(0, |workspace, window, cx| {
        let metrics = Metrics::get(cx);
        let area = workspace.pane_area;
        let panes = content_bounds(window).origin + point(metrics.pane_margin, metrics.bar_height);
        let middle = (before.x + before.w / 2.) as f32;
        let top = area.height * before.y as f32 + metrics.pane_header / 2.;
        panes + point(area.width * middle, top)
    });
    let send = |app: &mut TestApp, input: PlatformInput| {
        let send = |_, window: &mut Window, cx: &mut gpui::App| {
            window.dispatch_event(input, cx);
        };
        app.windows[0].update(app.cx, send).unwrap();
        app.rest();
    };
    let to = |x: f32, y: f32| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: header + point(px(x), px(y)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        })
    };
    let press = MouseDownEvent {
        button: MouseButton::Left,
        position: header,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    send(&mut app, PlatformInput::MouseDown(press));
    send(&mut app, to(-10., 10.));
    send(&mut app, to(-60., 40.));
    assert!(place(&lab).x < before.x, "it follows the pointer");

    let exit = MouseExitEvent {
        position: point(px(-5.), px(5.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    };
    send(&mut app, PlatformInput::MouseExited(exit));
    app.key(0, "escape");
    app.rest();
    // To the pixel.
    let after = place(&lab);
    assert!((after.x - before.x).abs() < 0.002, "{after:?} {before:?}");
    assert!((after.y - before.y).abs() < 0.002, "{after:?} {before:?}");
}
