//! Dragging things out of a block, such as a file browser.

use gpui::{Context, MouseButton, MouseMoveEvent, Pixels, Point, Task, px};
use rex_client::DragItem;

use crate::view::{TerminalEvent, TerminalView};

/// A press goes on as a drag after this distance.
const FAR: Pixels = px(4.0);

/// A press on a block that gives things.
pub(crate) struct DragOut {
    start: Point<Pixels>,
    is_far: bool,
    /// What the block gives there. `None` until it has answered.
    items: Option<Vec<DragItem>>,
    _asking: Task<()>,
}

impl TerminalView {
    pub(crate) fn press_to_drag(&mut self, start: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag_out = None;
        let state = self.rex.state();
        let session = state.session_of(&self.block);
        let block = session.and_then(|session| session.block(&self.block));
        let kind = block.and_then(|block| state.catalog.block_type(&block.flavor));
        let Some(at) = self.server_cell(start) else {
            return;
        };
        if !kind.is_some_and(|kind| kind.gives) {
            return;
        }
        let items = self.rex.drag(&self.session, &self.block, at);
        let asking = cx.spawn(async move |view, cx| {
            let items = items.await.unwrap_or_default();
            let _ = view.update(cx, |view, cx| {
                if let Some(drag) = &mut view.drag_out {
                    drag.items = Some(items);
                }
                view.start_drag(cx);
            });
        });
        self.drag_out = Some(DragOut {
            start,
            is_far: false,
            items: None,
            _asking: asking,
        });
    }

    /// Whether the move is for the drag, and not for the program.
    pub(crate) fn drag_out(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &mut self.drag_out else {
            return false;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag_out = None;
            return false;
        }
        let moved = event.position - drag.start;
        drag.is_far |= moved.x.abs() > FAR || moved.y.abs() > FAR;
        self.start_drag(cx);
        self.drag_out.is_some()
    }

    fn start_drag(&mut self, cx: &mut Context<Self>) {
        let Some(DragOut {
            is_far: true,
            items: Some(items),
            ..
        }) = &mut self.drag_out
        else {
            return;
        };
        let items = std::mem::take(items);
        self.drag_out = None;
        if !items.is_empty() {
            self.let_go();
            cx.emit(TerminalEvent::DragOut(items));
        }
    }
}
