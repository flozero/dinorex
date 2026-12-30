//! Floating layers: what the client shows at once must be what the server then says.

use std::time::Duration;

use rex_client::*;

use crate::client::*;
use crate::panes::{beside, block_at, check};
use crate::server::Server;

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

/// The floating layers of the first window, back to front.
fn floating(view: &Session, at: usize) -> LayerId {
    view.windows[0].floating().nth(at).unwrap().id.clone()
}

#[test]
#[ignore = "needs the rex command"]
fn floating_panes_show_what_the_server_does() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let cat = BlockSpec::command(&["cat"]);
    let (id, first) = client.session("work", &cat);
    let undo = Duration::from_secs(30);

    client.rex.split(&id, &beside(&first)).unwrap();
    client.wait("two panes", |state| {
        let view = state.session(&id).unwrap();
        view.blocks().count() == 2 && !view.blocks().any(|block| block.id.is_pending())
    });
    check(&client, &id, "zoom", |rex, _| {
        rex.zoom(&id, &first, true).unwrap();
    });
    check(&client, &id, "float a zoomed pane", |rex, _| {
        rex.float_block(&id, &first, rect(0.1, 0.1, 0.5, 0.5))
            .unwrap();
    });
    check(&client, &id, "new floating", |rex, view| {
        let window = &view.windows[0].id;
        rex.new_floating(&id, window, &cat, rect(0.8, 0.8, 0.5, 0.5), true)
            .unwrap();
    });
    check(
        &client,
        &id,
        "new floating behind the focus",
        |rex, view| {
            let window = &view.windows[0].id;
            rex.new_floating(&id, window, &cat, rect(0.3, 0.3, 0.2, 0.2), false)
                .unwrap();
        },
    );
    check(&client, &id, "move and resize", |rex, view| {
        for step in 0..10 {
            let at = f64::from(step) / 10.0;
            rex.resize_layer(&id, &floating(view, 0), rect(at, 0.7, 0.4, 0.3))
                .unwrap();
        }
        // The bounds are not in order with the focus that `check` waits for.
        std::thread::sleep(Duration::from_millis(100));
    });
    check(&client, &id, "raise", |rex, view| {
        rex.raise_layer(&id, &floating(view, 0)).unwrap();
    });
    check(&client, &id, "split inside", |rex, view| {
        rex.split(&id, &beside(&block_at(view, 0, 1))).unwrap();
    });
    check(&client, &id, "zoom inside", |rex, view| {
        rex.zoom(&id, &block_at(view, 0, 1), true).unwrap();
    });
    check(&client, &id, "minimize the focused one", |rex, view| {
        rex.minimize_layer(&id, &floating(view, 0)).unwrap();
    });
    check(&client, &id, "restore", |rex, view| {
        rex.restore_layer(&id, &floating(view, 0)).unwrap();
    });
    check(&client, &id, "minimize another one", |rex, view| {
        rex.minimize_layer(&id, &floating(view, 1)).unwrap();
    });
    check(&client, &id, "step over a minimized one", |rex, view| {
        let focused = view.windows[0].focused_block.as_ref().unwrap();
        assert!(rex.focus_step(&id, focused, true, true).unwrap());
    });
    check(&client, &id, "focus in a minimized one", |rex, view| {
        let hidden = view.windows[0].floating().nth(1).unwrap();
        rex.focus_block(&id, &hidden.blocks[0].id).unwrap();
    });
    for toward in [Toward::Left, Toward::Right, Toward::Down, Toward::Up] {
        check(&client, &id, &format!("focus {toward:?}"), |rex, view| {
            let focused = view.windows[0].focused_block.as_ref().unwrap();
            // Any change of the view will do.
            rex.focus_block(&id, &block_at(view, 0, 0)).unwrap();
            rex.focus_block(&id, focused).unwrap();
            rex.focus_toward(&id, focused, toward, false).unwrap();
        });
    }
    check(&client, &id, "dock", |rex, view| {
        let tiled = &view.windows[0].tiled().unwrap().blocks[0].id;
        rex.move_block(&id, &first, tiled, Direction::Vertical, Side::Before)
            .unwrap();
    });
    check(&client, &id, "float into another layer", |rex, view| {
        let other = &view.windows[0].floating().next().unwrap().blocks[0].id;
        rex.move_block(&id, &first, other, Direction::Vertical, Side::Before)
            .unwrap();
    });
    check(&client, &id, "close the last tiled one", |rex, view| {
        let tiled = &view.windows[0].tiled().unwrap().blocks[0].id;
        rex.close_block(&id, tiled, undo).unwrap();
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_new_layer_can_be_used_before_the_server_answers() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let other = Client::connect(&server.socket());
    let (id, first) = client.session("work", &BlockSpec::command(&["cat"]));
    client.rex.split(&id, &beside(&first)).unwrap();
    let layer = client
        .rex
        .float_block(&id, &first, rect(0.1, 0.1, 0.4, 0.4))
        .unwrap();
    assert!(layer.is_pending());
    client
        .rex
        .resize_layer(&id, &layer, rect(0.5, 0.5, 0.4, 0.4))
        .unwrap();
    let bounds = |client: &Client| {
        // The other client may not have the session yet.
        let state = client.rex.state();
        let view = state.session(&id)?;
        view.windows[0].floating().next().map(|layer| layer.bounds)
    };
    assert_eq!(bounds(&client), Some(rect(0.5, 0.5, 0.4, 0.4)));
    // The other client sees it live, and moves it.
    other.wait("the move", |_| {
        bounds(&other) == Some(rect(0.5, 0.5, 0.4, 0.4))
    });
    let layer = floating(&other.view(&id), 0);
    other
        .rex
        .resize_layer(&id, &layer, rect(0.0, 0.2, 0.3, 0.3))
        .unwrap();
    client.wait("the move of the other", |_| {
        bounds(&client) == Some(rect(0.0, 0.2, 0.3, 0.3))
    });
}

#[test]
#[ignore = "needs the rex command"]
fn the_last_visible_panes_are_not_minimized() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (id, first) = client.session("work", &BlockSpec::command(&["cat"]));
    client
        .rex
        .float_block(&id, &first, rect(0.1, 0.1, 0.4, 0.4))
        .unwrap();
    let layer = floating(&client.view(&id), 0);
    client.rex.minimize_layer(&id, &layer).unwrap();
    let view = client.view(&id);
    assert!(!view.windows[0].floating().any(Layer::is_minimized));
    let refused = client.update("the refusal", |update| match update {
        Update::Failed { action, .. } => Some(action),
        _ => None,
    });
    assert_eq!(refused, "session.set_layer_state");
}

#[test]
#[ignore = "needs the rex command"]
fn a_floating_layer_fills_the_layout() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let cat = BlockSpec::command(&["cat"]);
    let (id, last) = client.session("work", &cat);
    let settled = || {
        client.wait("the end", |state| state.session(&id).unwrap().settled);
        client.view(&id)
    };
    rex.new_window(&id, &cat, false).unwrap();
    let tab = settled().windows[0].id.clone();
    rex.label_window(&id, &tab, "mine").unwrap();
    for at in [0.1, 0.2, 0.3] {
        let bounds = rect(at, at, 0.5, 0.5);
        rex.new_floating(&id, &tab, &cat, bounds, true).unwrap();
    }
    rex.split(&id, &beside(&block_at(&settled(), 0, 3)))
        .unwrap();
    rex.minimize_layer(&id, &floating(&settled(), 0)).unwrap();
    rex.close_block(&id, &last, Duration::ZERO).unwrap();
    let old = settled().windows[0].clone();
    assert!(old.tiled().is_none_or(|layer| layer.layout.is_none()));

    rex.fill_layout(&id, &tab).unwrap();
    let view = settled();
    assert_eq!(view.windows.len(), 2);
    let new = &view.windows[0];
    assert_eq!(new.label, "mine");
    assert_eq!(new.focused_block, old.focused_block);
    let blocks = |layer: &Layer| {
        let layout = layer.layout.as_ref().unwrap();
        layout.blocks().into_iter().cloned().collect::<Vec<_>>()
    };
    let shape = |layer: &Layer| (blocks(layer), layer.bounds, layer.is_minimized());
    let mut floats: Vec<_> = old.floating().map(shape).collect();
    assert_eq!(
        floats.iter().filter(|(.., minimized)| *minimized).count(),
        1
    );
    let front = floats.iter().rposition(|(.., minimized)| !minimized);
    let (front, ..) = floats.remove(front.unwrap());
    assert_eq!(front.len(), 2, "with its split");
    assert_eq!(blocks(new.tiled().unwrap()), front);
    assert_eq!(new.floating().map(shape).collect::<Vec<_>>(), floats);
}
