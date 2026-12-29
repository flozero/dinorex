//! Carrying tabs and panes with the mouse, in a window and from one window to another.
//!
//! There is one drag for the whole app: [`Drag`]. Something is pressed or lifted, then follows the
//! pointer as a small [`Chip`]. At each move the bar, the sidebar or the panes under the pointer
//! say what a release would do, with [`Drag::aim`], and draw that [`Target`]. The window where the
//! button is released does it: `Workspace::land`.
//!
//! Out of the window, the compositor carries the chip: see `Window::start_window_drag`. A release
//! where no window of ours is makes a new window.
//!
//! Tabs that only change places in their own row do not come here: see `reorder.rs`.

mod chip;
mod follow;
mod marks;
mod zone;
mod zones;

pub use follow::layer;
pub use marks::{LINE, drop_area, drop_line};
pub use zone::{Zone, zone};
pub use zones::{PaneSpot, Spot, before_gap, edge_push, pane_spot, preview, spot};

use crate::hosts::HostId;
use crate::reorder;
use crate::workspace::Workspace;
use dinorex_ui::Tile;
use gpui::{
    App, AppContext, Bounds, Context, Entity, Global, Modifiers, Pixels, Point, SharedString, Task,
    WeakEntity, Window,
};
use rex_client::{BlockId, Rect, SessionId, WindowId};
use std::time::Duration;

/// How far out of its row something goes before it is lifted.
pub const PULL: Pixels = gpui::px(16.);
/// How visible something is in its place while a chip stands for it.
pub const LIFTED_OPACITY: f32 = 0.4;
/// How long the pointer stays on a tab to open it.
const OPEN_AFTER: Duration = Duration::from_millis(600);

#[derive(Clone, Debug, PartialEq)]
pub enum Carried {
    /// In the order of the screen.
    Tabs(SessionId, Vec<WindowId>),
    Pane(SessionId, BlockId),
}

impl Carried {
    pub fn has_tab(&self, tab: &WindowId) -> bool {
        matches!(self, Self::Tabs(_, tabs) if tabs.contains(tab))
    }

    pub fn is_pane(&self, pane: &BlockId) -> bool {
        matches!(self, Self::Pane(_, carried) if carried == pane)
    }
}

/// What a release would do.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Tabs of a session, before this one or at the end.
    Gap(SessionId, Option<WindowId>),
    /// The same at the end, from the name of the session.
    Session(SessionId),
    /// The panes of a tab, wherever there is room.
    Tab(SessionId, WindowId),
    /// A place among the panes of the tab on screen.
    Panes(PaneSpot),
    /// Over them, in shares of the tab.
    Float(Rect),
    /// It is there already: a floating pane follows the pointer itself.
    Here,
}

/// What follows the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub tiles: Vec<Tile>,
    pub title: SharedString,
}

/// What the mouse holds and where it was.
pub struct Load {
    pub carried: Carried,
    pub chip: Chip,
    pub pressed_at: Point<Pixels>,
    pub workspace: WeakEntity<Workspace>,
    /// Its ids are the ones of this host: they can be other things on another one.
    pub host: HostId,
    /// The tab to show if this was only a click.
    pub click: Option<(SessionId, WindowId)>,
}

enum Phase {
    /// Not moved yet: it can still be a click.
    Pressed,
    Carried,
    /// Going back to its place, from there.
    Returning(Point<Pixels>),
}

struct Held {
    load: Load,
    /// The window it comes from.
    from: gpui::WindowId,
    phase: Phase,
    /// `None` out of our windows.
    pointer: Option<(gpui::WindowId, Point<Pixels>)>,
    target: Option<Target>,
    /// Held since the last move.
    modifiers: Modifiers,
    /// What is carried follows the pointer in its place: no chip stands for it.
    in_place: bool,
    /// The tab under the pointer, and the one that opens soon.
    over: Option<WindowId>,
    opening: Option<(WindowId, Task<()>)>,
    /// Where the chip is in the last frame.
    drawn: Option<Bounds<Pixels>>,
    /// The compositor carries it.
    out: bool,
}

#[derive(Default)]
pub struct Drag {
    held: Option<Held>,
    count: usize,
}

struct Handle(Entity<Drag>);

impl Global for Handle {}

pub fn init(cx: &mut App) {
    let drag = cx.new(|_| Drag::default());
    cx.set_global(Handle(drag));
}

pub fn drag(cx: &App) -> Entity<Drag> {
    cx.global::<Handle>().0.clone()
}

impl Drag {
    /// The mouse went down on this. It is lifted after a small move.
    pub fn press(&mut self, load: Load, window: &Window, cx: &mut Context<Self>) {
        self.hold(load, Phase::Pressed, window, cx);
    }

    /// Lifts this at once, from a press that has already moved.
    pub fn lift(
        &mut self,
        load: Load,
        pointer: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.hold(load, Phase::Carried, window, cx);
        if let Some(held) = &mut self.held {
            held.pointer = Some((held.from, pointer));
        }
    }

    fn hold(&mut self, load: Load, phase: Phase, window: &Window, cx: &mut Context<Self>) {
        self.count += 1;
        self.held = Some(Held {
            load,
            from: window.window_handle().window_id(),
            phase,
            pointer: None,
            target: None,
            modifiers: Modifiers::default(),
            in_place: false,
            over: None,
            opening: None,
            drawn: None,
            out: false,
        });
        cx.notify();
    }

    /// What is carried now, in any window.
    pub fn carried(&self) -> Option<&Carried> {
        let held = self.held.as_ref()?;
        matches!(held.phase, Phase::Carried).then_some(&held.load.carried)
    }

    /// Whether what is held comes from this host.
    pub fn is_from(&self, host: &HostId) -> bool {
        let held = self.held.as_ref();
        held.is_some_and(|held| held.load.host == *host)
    }

    /// The same, when a chip stands for it.
    pub fn lifted(&self) -> Option<&Carried> {
        let in_place = self.held.as_ref().is_some_and(|held| held.in_place);
        self.carried().filter(|_| !in_place)
    }

    /// How far the pointer has gone since the press, in the window of the press.
    pub fn moved(&self) -> Option<Point<Pixels>> {
        let held = self.held.as_ref()?;
        let (window, at) = held.pointer?;
        (window == held.from).then_some(at - held.load.pressed_at)
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// Nothing was released: what was carried goes back.
    pub fn is_returning(&self) -> bool {
        let held = self.held.as_ref();
        held.is_some_and(|held| matches!(held.phase, Phase::Returning(_)))
    }

    /// The keys held at the last move.
    pub fn modifiers(&self) -> Modifiers {
        self.held
            .as_ref()
            .map(|held| held.modifiers)
            .unwrap_or_default()
    }

    /// Until the next move, no chip stands for what is carried.
    pub fn stay_in_place(&mut self) {
        if let Some(held) = &mut self.held {
            held.in_place = true;
        }
    }

    /// The pointer, if it carries something over this window.
    pub fn pointer_in(&self, window: gpui::WindowId) -> Option<Point<Pixels>> {
        self.carried()?;
        let (over, at) = self.held.as_ref()?.pointer?;
        (over == window).then_some(at)
    }

    /// What a release in this window would do.
    pub fn target_in(&self, window: gpui::WindowId) -> Option<&Target> {
        self.pointer_in(window)?;
        self.held.as_ref()?.target.as_ref()
    }

    /// Follows the pointer. The target is not known any more: what is under the pointer says it.
    fn move_to(
        &mut self,
        window: gpui::WindowId,
        at: Point<Pixels>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = &mut self.held else { return };
        match held.phase {
            Phase::Pressed if !reorder::is_drag(at - held.load.pressed_at) => return,
            Phase::Pressed => held.phase = Phase::Carried,
            Phase::Carried => {}
            Phase::Returning(_) => return,
        }
        held.pointer = Some((window, at));
        held.modifiers = modifiers;
        held.in_place = false;
        held.target = None;
        held.over = None;
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = &mut self.held {
            held.pointer = None;
            held.target = None;
            held.over = None;
            cx.notify();
        }
    }

    /// Tells the animations of this drag from those of the ones before.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn is_aimed(&self) -> bool {
        let held = self.held.as_ref();
        held.is_some_and(|held| held.target.is_some() || held.over.is_some())
    }

    /// Says what a release would do here, and the tab under the pointer, that opens after a
    /// moment. See `Workspace::aim`.
    pub fn aim(
        &mut self,
        target: Option<Target>,
        over: Option<(SessionId, WindowId)>,
        workspace: &Entity<Workspace>,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = &mut self.held else { return };
        held.target = target;
        let tab = over.as_ref().map(|(_, tab)| tab.clone());
        let is_opening = held.opening.as_ref().map(|(tab, _)| tab) == tab.as_ref();
        held.over = tab;
        cx.notify();
        if is_opening {
            return;
        }
        held.opening = over.map(|(session, tab)| {
            let (workspace, id) = (workspace.downgrade(), tab.clone());
            let open = cx.spawn(async move |drag, cx| {
                cx.background_executor().timer(OPEN_AFTER).await;
                // They fail only when the window has closed.
                let stayed = drag.update(cx, |drag, _| {
                    let held = drag.held.as_mut();
                    held.is_some_and(|held| {
                        held.opening = None;
                        held.over.as_ref() == Some(&id)
                    })
                });
                if stayed.unwrap_or(false) {
                    let _ = workspace.update(cx, |workspace, cx| {
                        if workspace.tab_id() != Some(&id) {
                            workspace.go_to(&session, &id, cx);
                        }
                    });
                }
            });
            (tab, open)
        });
    }

    /// The press ends without a drag.
    fn take_click(&mut self, cx: &mut Context<Self>) -> Option<(SessionId, WindowId)> {
        let held = self
            .held
            .take_if(|held| matches!(held.phase, Phase::Pressed))?;
        cx.notify();
        held.load.click
    }

    /// Lets go of everything, and gives what was carried and where it goes.
    fn release(&mut self, cx: &mut Context<Self>) -> Option<(Load, Option<Target>)> {
        cx.notify();
        let held = self.held.take()?;
        matches!(held.phase, Phase::Carried).then_some((held.load, held.target))
    }

    /// The end of a drag is told to the window it comes from: without it, it ends now.
    pub fn window_closed(&mut self, id: gpui::WindowId, cx: &mut Context<Self>) {
        if self.held.take_if(|held| held.from == id).is_some() {
            cx.notify();
        }
    }

    /// Sends the chip back to its place. False when nothing was carried.
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(held) = self
            .held
            .take_if(|held| !matches!(held.phase, Phase::Returning(_)))
        else {
            return false;
        };
        let was_carried = matches!(held.phase, Phase::Carried);
        // In another window it has no place to go back to.
        let here = held.pointer.filter(|(window, _)| *window == held.from);
        if let (true, Some((_, at))) = (was_carried, here) {
            self.held = Some(Held {
                phase: Phase::Returning(at),
                target: None,
                over: None,
                opening: None,
                ..held
            });
        }
        was_carried
    }
}
