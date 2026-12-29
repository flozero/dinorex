//! Carrying panes and windows: what the client shows, what the server has, and what stays when
//! the server refuses.

use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::*;
use crate::panes::beside;
use crate::server::{Proxy, Server};

/// Sessions `a`, with a window of three panes and a window of one, and `b`, with one of two.
struct Scene {
    client: Client,
    a: SessionId,
    b: SessionId,
    proxy: Proxy,
    _server: Server,
}

impl Scene {
    fn new() -> Self {
        let server = Server::start();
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
        let scene = Self {
            client,
            a,
            b,
            proxy,
            _server: server,
        };
        scene.settle();
        scene
    }

    /// Waits until the server has answered everything.
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(300));
        self.client.wait("the real ids", |state| {
            let mut blocks = state.sessions.iter().flat_map(|session| session.blocks());
            !blocks.any(|block| block.id.is_pending())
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

    fn failures(&self) -> Vec<String> {
        let updates = std::iter::from_fn(|| self.client.waiting_update());
        let failed = updates.filter_map(|update| match update {
            Update::Failed { action, .. } => Some(action),
            _ => None,
        });
        failed.collect()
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
    assert_eq!(shown.active().unwrap().id, window);
    assert_eq!(shown.blocks().count(), 4, "the stand-in does not show");
    scene.check(scene.shown());

    assert!(matches!(rex.made_window(&window), Made::As(_)));
    let after = rex.processes(a, &moved).wait().unwrap();
    assert_eq!(after.child.unwrap().pid, programs.child.unwrap().pid);
    // The same stream still shows what is typed.
    rex.input(a, &moved, &Input::Text("alive".into())).unwrap();
    assert!(!matches!(next(&mut terminal), TerminalOutput::Ended(_)));
    assert!(rex.undo_close().wait().is_err(), "the stand-in is gone");
    assert!(scene.failures().is_empty());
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
    assert!(scene.failures().is_empty());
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
    assert!(scene.failures().is_empty());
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
    for to in [b, &nowhere] {
        moves.push((
            "windows beside a pane that is gone",
            Box::new(|| rex.carry_windows_into(a, &windows, to, &gone).unwrap()),
        ));
    }
    moves.push((
        "windows to a session that is gone",
        Box::new(|| {
            rex.carry_windows(a, &windows, &nowhere, None, true)
                .unwrap()
        }),
    ));
    let places = |shown: &[String; 2]| {
        let lines = shown.iter().flat_map(|text| text.lines());
        let panes = lines.filter(|line| line.starts_with("  "));
        panes.map(str::to_owned).collect::<Vec<_>>()
    };
    for (name, carry) in moves {
        carry();
        scene.settle();
        assert_eq!(places(&scene.shown()), places(&before), "{name}");
        let server = [a, b].map(|id| shape(&scene.client.server_view(id)));
        assert_eq!(places(&server), places(&before), "{name}");
        assert_eq!(scene.failures().len(), 1, "{name}: told one time");
        let now: Vec<_> = scene.client.view(a).windows.len().to_string().into_bytes();
        assert_eq!(now, b"2", "{name}");
    }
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
    let end = Instant::now() + Duration::from_secs(5);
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
