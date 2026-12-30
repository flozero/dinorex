//! Carrying panes and windows: what the client shows, what the server has, and what stays when
//! the server refuses.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::*;
use crate::panes::beside;
use crate::server::{Lost, Proxy, Server};

/// Sessions `a`, with a window of three panes and a window of one, and `b`, with one of two.
struct Scene {
    client: Client,
    a: SessionId,
    b: SessionId,
    /// The panes of each session at the start.
    first_ids: HashMap<SessionId, Vec<BlockId>>,
    proxy: Proxy,
    _server: Server,
}

impl Scene {
    fn new() -> Self {
        Self::with(&[])
    }

    fn with(options: &'static [&'static str]) -> Self {
        let server = Server::with(options);
        let proxy = Proxy::start(&server);
        let client = Client::connect(&proxy.socket);
        let cat = BlockSpec::command(&["cat"]);
        let (a, first) = client.session("a", &cat);
        let second = client.rex.split(&a, &beside(&first)).unwrap();
        let below = NewSplit {
            direction: Direction::Vertical,
            ratio: 0.3,
            ..beside(&second)
        };
        client.rex.split(&a, &below).unwrap();
        client.rex.new_window(&a, &cat, false).unwrap();
        let (b, only) = client.session("b", &cat);
        client.rex.split(&b, &beside(&only)).unwrap();
        let mut scene = Self {
            client,
            a,
            b,
            first_ids: HashMap::new(),
            proxy,
            _server: server,
        };
        scene.settle();
        for id in [scene.a.clone(), scene.b.clone()] {
            let blocks = scene.blocks(&id).concat();
            scene.first_ids.insert(id, blocks);
        }
        scene
    }

    /// Waits until the server has answered everything, on a connection that works.
    fn settle(&self) {
        self.client.wait("the end", |state| {
            state.is_connected() && state.sessions.iter().all(|session| session.settled)
        });
    }

    fn rex(&self) -> &Rex {
        &self.client.rex
    }

    fn blocks(&self, session: &SessionId) -> Vec<Vec<BlockId>> {
        blocks(&self.client.view(session))
    }

    /// Both sessions as the client shows them, then as the server has them.
    fn shown(&self) -> [String; 2] {
        [&self.a, &self.b].map(|id| shape(&self.client.view(id)))
    }

    #[track_caller]
    fn check(&self, shown_at_once: [String; 2]) {
        self.settle();
        let server = [&self.a, &self.b].map(|id| shape(&self.client.server_view(id)));
        assert_eq!(shown_at_once, server, "shown at once");
        assert_eq!(self.shown(), server, "in the end");
    }

    /// What the client shows once all is settled is what the server has.
    #[track_caller]
    fn check_end(&self) {
        self.settle();
        self.check(self.shown());
    }

    /// The actions that failed: this many at least. They come through another thread, a moment
    /// after the state.
    #[track_caller]
    fn failures(&self, expected: usize) -> Vec<String> {
        let failed = |update| match update {
            Update::Failed { action, .. } => Some(action),
            _ => None,
        };
        let mut actions = Vec::new();
        while actions.len() < expected {
            actions.push(self.client.update("a failure", failed));
        }
        let more = std::iter::from_fn(|| self.client.waiting_update());
        actions.extend(more.filter_map(failed));
        actions
    }
}

fn blocks(view: &Session) -> Vec<Vec<BlockId>> {
    let ids = |window: &Window| window.blocks().map(|block| block.id.clone()).collect();
    view.windows.iter().map(ids).collect()
}

/// The panes at their places. The ids of new windows are not the same before the answer.
fn shape(view: &Session) -> String {
    let mut text = String::new();
    for window in &view.windows {
        let active = view.active_window.as_ref() == Some(&window.id);
        let layout = window.tiled().unwrap().layout.as_ref().unwrap();
        text += &format!("active={active} focus={:?}\n", window.focused_block);
        for block in layout.blocks() {
            let Rect { x, y, w, h } = layout.rect_of(block).unwrap();
            text += &format!("  {block} {x:.3} {y:.3} {w:.3} {h:.3}\n");
        }
    }
    text
}

fn place(anchor: Anchor, side: Side) -> Place {
    Place {
        anchor,
        direction: Direction::Horizontal,
        side,
        ratio: 0.5,
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_pane_goes_to_a_new_window_with_its_program() {
    let scene = Scene::new();
    let (rex, a) = (scene.rex(), &scene.a);
    let moved = scene.blocks(a)[0][1].clone();
    let programs = rex.processes(a, &moved).wait().unwrap();
    let mut terminal = rex.open_terminal(a, &moved).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));

    let window = rex.carry_block_out(a, &moved, a, None, true).unwrap();
    let shown = scene.client.view(a);
    // The answer can be there already.
    let active = shown.active().unwrap().id.clone();
    assert!(active == window || rex.made_window(&window) == Made::As(active));
    assert_eq!(shown.blocks().count(), 4, "the stand-in does not show");
    scene.check(scene.shown());

    assert!(matches!(rex.made_window(&window), Made::As(_)));
    let after = rex.processes(a, &moved).wait().unwrap();
    assert_eq!(after.child.unwrap().pid, programs.child.unwrap().pid);
    // The same stream still shows what is typed.
    rex.input(a, &moved, &Input::Text("alive".into())).unwrap();
    assert!(!matches!(next(&mut terminal), TerminalOutput::Ended(_)));
    assert!(rex.undo_close().wait().is_err(), "the stand-in is gone");
    assert!(scene.failures(0).is_empty());
}

#[test]
#[ignore = "needs the rex command"]
fn a_pane_goes_to_another_session() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let first = scene.client.view(b).windows[0].id.clone();
    let moved = scene.blocks(a)[0][0].clone();
    rex.carry_block_out(a, &moved, b, Some(&first), true)
        .unwrap();
    scene.check(scene.shown());
    assert_eq!(scene.blocks(b)[0], [moved]);

    // Beside all the panes of the other window, and beside one of them.
    let [one, two] = [0, 1].map(|at| scene.blocks(a)[0][at].clone());
    let view = scene.client.view(b);
    let layout = view.windows[1].tiled().unwrap().layout.as_ref().unwrap();
    let Content::Split(all) = &layout.content else {
        panic!("not split");
    };
    let edge = place(Anchor::Split(all.id.clone()), Side::Before);
    rex.carry_block(a, &one, b, &edge).unwrap();
    scene.check(scene.shown());
    assert_eq!(scene.blocks(b)[1][0], one);
    // The last pane of its window takes the window with it.
    rex.carry_block(a, &two, b, &place(Anchor::Block(one.clone()), Side::After))
        .unwrap();
    scene.check(scene.shown());
    assert_eq!(scene.blocks(b)[1][..2], [one, two]);
    assert_eq!(scene.blocks(a).len(), 1);
    assert!(scene.failures(0).is_empty());
}

#[test]
#[ignore = "needs the rex command"]
fn windows_merge_into_another_and_keep_their_layouts() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let before = scene.blocks(a);
    let windows: Vec<_> = scene.client.view(a).windows.iter().map(id_of).collect();
    let anchor = scene.blocks(b)[0][0].clone();
    // A session of its own keeps `a` alive.
    rex.new_window(a, &BlockSpec::command(&["cat"]), false)
        .unwrap();
    scene.settle();
    let after = place(Anchor::Block(anchor.clone()), Side::After);
    rex.carry_windows_into(a, &windows, b, &after).unwrap();
    scene.check(scene.shown());
    let merged = scene.blocks(b)[0].clone();
    let expected = [&[anchor][..], &before[0], &before[1], &merged[5..]].concat();
    assert_eq!(merged, expected, "in the order of the tabs");
    assert!(scene.failures(0).is_empty());
}

fn id_of(window: &Window) -> WindowId {
    window.id.clone()
}

#[test]
#[ignore = "needs the rex command"]
fn windows_move_together() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let cat = BlockSpec::command(&["cat"]);
    rex.new_window(a, &cat, false).unwrap();
    scene.settle();
    let ids = |session| -> Vec<_> {
        let view = scene.client.view(session);
        view.windows.iter().map(id_of).collect()
    };
    let old = ids(a);
    rex.carry_windows(a, &old[1..], a, Some(&old[0]), true)
        .unwrap();
    scene.check(scene.shown());
    assert_eq!(ids(a), [&old[1], &old[2], &old[0]].map(Clone::clone));
    let first = ids(b)[0].clone();
    rex.carry_windows(a, &old[1..], b, Some(&first), true)
        .unwrap();
    scene.check(scene.shown());
    assert_eq!(ids(b), [&old[1], &old[2], &first].map(Clone::clone));
}

#[test]
#[ignore = "needs the rex command"]
fn a_refused_move_leaves_everything_as_it_was() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let before = scene.shown();
    let nowhere = SessionId::new("session:nowhere");
    let gone = place(Anchor::Block(BlockId::new("block:gone")), Side::After);
    let windows: Vec<_> = scene.client.view(a).windows.iter().map(id_of).collect();
    let all = scene.blocks(a);
    type Move<'a> = (&'a str, Box<dyn Fn() + 'a>);
    let mut moves: Vec<Move> = Vec::new();
    // Beside a pane, beside a split, and alone in its window.
    for block in [&all[0][0], &all[0][1], &all[0][2], &all[1][0]] {
        moves.push((
            "a pane to a session that is gone",
            Box::new(|| {
                rex.carry_block_out(a, block, &nowhere, None, true)
                    .map(drop)
                    .unwrap()
            }),
        ));
        for to in [a, b, &nowhere] {
            moves.push((
                "a pane beside one that is gone",
                Box::new(|| rex.carry_block(a, block, to, &gone).unwrap()),
            ));
        }
    }
    moves.push((
        "windows beside a pane that is gone",
        Box::new(|| rex.carry_windows_into(a, &windows, b, &gone).unwrap()),
    ));
    moves.push((
        "windows to a session that is gone",
        Box::new(|| {
            rex.carry_windows(a, &windows, &nowhere, None, true)
                .unwrap()
        }),
    ));
    for (name, carry) in moves {
        carry();
        scene.settle();
        assert_eq!(scene.shown(), before, "{name}");
        scene.check(before.clone());
        assert_eq!(scene.failures(1).len(), 1, "{name}: told one time");
    }
    let lost = rex.carry_windows_into(a, &windows, &nowhere, &gone);
    assert_eq!(lost, Err(Error::Unknown("session")));
    scene.check(before);
}

#[test]
#[ignore = "needs the rex command"]
fn a_merge_refused_halfway_puts_every_pane_back() {
    // The target has two panes, and room for some of the four that come.
    let scene = Scene::with(&["--max-panes", "5"]);
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    // The same in the session of the tabs.
    let cat = BlockSpec::command(&["cat"]);
    let (_, near) = rex.new_window(a, &cat, false).unwrap();
    rex.split(a, &beside(&near)).unwrap();
    scene.settle();
    let near = scene.blocks(a)[2][0].clone();
    let far = scene.blocks(b)[0][1].clone();
    let before = scene.shown();
    let ids = || -> Vec<_> { scene.client.view(a).windows.iter().map(id_of).collect() };
    let windows = ids();
    for (to, anchor) in [(a, near), (b, far)] {
        for side in [Side::Before, Side::After] {
            let into = place(Anchor::Block(anchor.clone()), side);
            rex.carry_windows_into(a, &windows[..2], to, &into).unwrap();
            scene.check(before.clone());
            assert_eq!(ids(), windows, "the same tabs");
            assert_eq!(scene.failures(1), ["session.move_block"]);
        }
    }
}

#[test]
#[ignore = "needs the rex command"]
fn some_tabs_that_a_full_session_refuses_all_stay() {
    let scene = Scene::with(&["--max-windows", "2"]);
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let windows: Vec<_> = scene.client.view(a).windows.iter().map(id_of).collect();
    let before = scene.shown();
    // There is room for one.
    rex.carry_windows(a, &windows, b, None, true).unwrap();
    scene.check(before);
    assert_eq!(scene.failures(1).len(), 1);
}

/// The kinds, the bounds and the panes of the layers of each window.
fn layers(view: &Session) -> Vec<Vec<(String, Rect, Vec<BlockId>)>> {
    let panes = |layer: &Layer| layer.blocks.iter().map(|block| block.id.clone()).collect();
    let layer = |layer: &Layer| (layer.kind.clone(), layer.bounds, panes(layer));
    let window = |window: &Window| window.layers.iter().map(layer).collect();
    view.windows.iter().map(window).collect()
}

#[test]
#[ignore = "needs the rex command"]
fn a_floating_pane_is_not_its_whole_window() {
    let scene = Scene::with(&["--max-panes", "5"]);
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let tab = scene.client.view(a).windows[1].clone();
    let layer = serde_json::json!({
        "session_id": a, "window_id": tab.id, "bounds": [0.1, 0.2, 0.5, 0.4],
        "layout": {"block": {"flavor": SHELL_FLAVOR, "options": {"command": ["cat"]}}},
    });
    rex.call("session.new_layer", layer).wait().unwrap();
    scene.client.wait("the floating pane", |state| {
        state.session(a).unwrap().windows[1].layers.len() == 2
    });
    scene.settle();
    let view = scene.client.view(a);
    let floating = view.windows[1].layers[1].blocks[0].id.clone();
    let before = [a, b].map(|id| layers(&scene.client.view(id)));

    // Refused, it floats again at its place.
    let gone = place(Anchor::Block(BlockId::new("block:gone")), Side::After);
    rex.carry_block(a, &floating, b, &gone).unwrap();
    scene.settle();
    let now = [a, b].map(|id| layers(&scene.client.server_view(id)));
    assert_eq!(now, before);
    // With its tab too: the last of the six panes has no room.
    let windows: Vec<_> = view.windows.iter().map(id_of).collect();
    let into = place(Anchor::Block(scene.blocks(b)[0][0].clone()), Side::After);
    rex.carry_windows_into(a, &windows, b, &into).unwrap();
    scene.settle();
    let now = [a, b].map(|id| layers(&scene.client.server_view(id)));
    assert_eq!(now, before);
    assert_eq!(scene.failures(2).len(), 2);

    rex.carry_block_out(a, &floating, a, None, true).unwrap();
    scene.settle();
    let own = tab.focused_block.unwrap();
    assert_eq!(scene.blocks(a)[1..], [vec![own], vec![floating]]);
    assert!(scene.failures(0).is_empty());
}

#[test]
#[ignore = "needs the rex command"]
fn the_first_ids_still_work_after_the_answer() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let cat = BlockSpec::command(&["cat"]);
    let (window, near) = rex.new_window(a, &cat, false).unwrap();
    let far = rex.split(a, &beside(&near)).unwrap();
    scene.settle();
    rex.transfer_window(a, &window, b, None, true).unwrap();
    scene.check(scene.shown());
    assert_eq!(scene.blocks(b).len(), 2);
    assert!(rex.focus_toward(b, &far, Toward::Left, false).unwrap());
    rex.swap_blocks(b, &near, &far).unwrap();
    rex.carry_windows(b, std::slice::from_ref(&window), a, None, true)
        .unwrap();
    scene.check(scene.shown());
    let into = place(Anchor::Block(scene.first_ids[b][0].clone()), Side::After);
    rex.carry_windows_into(a, &[window], b, &into).unwrap();
    scene.check(scene.shown());
    assert_eq!(scene.blocks(b)[0].len(), 4);
    assert!(scene.failures(0).is_empty());
}

/// Cuts the connection at each request of a carry, before the server gets it or before its
/// answer. Everything must then be as before, or at its new place.
#[track_caller]
fn check_cuts(carry: impl Fn(&Scene) -> Result<(), Error>) {
    let panes = |scene: &Scene| {
        [&scene.a, &scene.b].map(|id| {
            let shape = shape(&scene.client.server_view(id));
            let panes = shape.lines().map(|line| match line.starts_with("active") {
                true => "tab",
                false => line,
            });
            panes.collect::<Vec<_>>().join("\n")
        })
    };
    for lost in [Lost::Request, Lost::Answer] {
        let mut scene = Scene::new();
        let mut cuts = 0;
        for message in 0.. {
            let before = panes(&scene);
            let connections = scene.proxy.connections();
            scene.proxy.cut_after(message, lost);
            match carry(&scene) {
                // Another message of the client came first, and took the cut.
                Err(Error::NotConnected) if scene.proxy.was_cut() => {}
                sent => sent.unwrap(),
            }
            scene.client.wait("the end or the cut", |state| {
                scene.proxy.was_cut() || state.sessions.iter().all(|session| session.settled)
            });
            // Not for what follows, if the carry has fewer messages than that.
            let is_cut = scene.proxy.cut_no_more();
            if is_cut {
                // The client only knows it a moment later.
                scene.client.wait("the next connection", |_| {
                    scene.proxy.connections() > connections
                });
            }
            scene.check_end();
            let now = panes(&scene);
            let count = now.concat().matches("block:").count();
            assert_eq!(count, 6, "{lost:?} {message}: {now:#?}");
            if now == before {
                assert!(is_cut, "{lost:?} {message}");
                cuts += 1;
                continue;
            }
            // Only the focus or the end of a stand-in can still be missing.
            let whole = Scene::new();
            let numbers = |scene: &Scene, panes: [String; 2]| {
                let mut panes = panes;
                let ids = [&scene.a, &scene.b].map(|id| scene.first_ids[id].clone());
                for (number, id) in ids.concat().iter().enumerate() {
                    panes = panes.map(|text| text.replace(id.as_str(), &number.to_string()));
                }
                panes
            };
            carry(&whole).unwrap();
            whole.settle();
            let expected = numbers(&whole, panes(&whole));
            assert_eq!(numbers(&scene, now), expected, "{lost:?} {message}");
            if !is_cut {
                break;
            }
            scene = Scene::new();
        }
        assert!(cuts > 0);
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_cut_does_not_leave_a_pane_halfway_to_a_window() {
    check_cuts(|scene| {
        let pane = &scene.first_ids[&scene.a][1];
        let sent = scene
            .rex()
            .carry_block_out(&scene.a, pane, &scene.b, None, true);
        sent.map(drop)
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_cut_does_not_leave_a_pane_halfway_to_a_split() {
    check_cuts(|scene| {
        let pane = &scene.first_ids[&scene.a][0];
        let view = scene.client.view(&scene.b);
        let layout = view.windows[0].tiled().unwrap().layout.as_ref().unwrap();
        let Content::Split(all) = &layout.content else {
            panic!("not split");
        };
        let edge = place(Anchor::Split(all.id.clone()), Side::Before);
        scene.rex().carry_block(&scene.a, pane, &scene.b, &edge)
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_cut_does_not_leave_a_merge_halfway() {
    check_cuts(|scene| {
        let windows: Vec<_> = scene
            .client
            .view(&scene.a)
            .windows
            .iter()
            .map(id_of)
            .collect();
        let anchor = Anchor::Block(scene.first_ids[&scene.b][0].clone());
        let into = place(anchor, Side::After);
        let sent = scene
            .rex()
            .carry_windows_into(&scene.a, &windows, &scene.b, &into);
        sent.map(drop)
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_session_is_not_settled_while_its_tabs_can_come_back() {
    let scene = Scene::new();
    let (rex, a, b) = (scene.rex(), &scene.a, &scene.b);
    let windows: Vec<_> = scene.client.view(a).windows.iter().map(id_of).collect();
    let gone = place(Anchor::Block(BlockId::new("block:gone")), Side::After);
    // So that each step can be seen.
    scene.proxy.slow_down(Duration::from_millis(10));
    rex.carry_windows_into(a, &windows, b, &gone).unwrap();
    let mut was_empty = false;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let view = scene.client.view(a);
        match (view.windows.is_empty(), view.settled) {
            (is_empty, false) => was_empty |= is_empty,
            (true, true) => panic!("the app would close it"),
            (false, true) => break,
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(was_empty);
    assert_eq!(scene.blocks(a).len(), 2);
}

#[test]
#[ignore = "needs the rex command"]
fn a_late_answer_does_not_leave_a_session_unsettled() {
    let scene = Scene::new();
    let windows: Vec<_> = scene
        .client
        .view(&scene.a)
        .windows
        .iter()
        .map(id_of)
        .collect();
    let into = place(
        Anchor::Block(scene.first_ids[&scene.b][0].clone()),
        Side::After,
    );
    scene.proxy.hold();
    let sent = scene
        .rex()
        .carry_windows_into(&scene.a, &windows, &scene.b, &into);
    sent.unwrap();
    // The first request has had its time.
    scene.failures(1);
    let is_settled = |id| scene.client.view(id).settled;
    assert!(!is_settled(&scene.a) && !is_settled(&scene.b));
    scene.proxy.release();
    scene.check_end();
}
