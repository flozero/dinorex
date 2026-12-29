//! The card of a tab, or of a pane, while the pointer rests on it: each pane with its folder and
//! what its program says.

use crate::core::{Kind, Report};
use crate::window_frame::content_bounds;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    Elevation, Settings, TextRole, Theme, Tile, ToolbarPlacement, Typography, fading_text,
    hairline, popup,
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, Pixels, SharedString, Size,
    Stateful, Task, Window, deferred, div, prelude::*, px,
};
use rex_client::{Block, BlockId, SessionId};
use std::time::Duration;

const DELAY: Duration = Duration::from_millis(500);
/// The card of the next tab comes at once: this only lets that tab be drawn.
const NEXT: Duration = Duration::from_millis(30);
/// The time to go from the tab to the card.
const GRACE: Duration = Duration::from_millis(180);
const WIDTH: Pixels = px(280.);
const RADIUS: Pixels = px(10.);
const GAP: Pixels = px(5.);
const ICON: Pixels = px(14.);
const ICON_X: Pixels = px(10.);
const TEXT_X: Pixels = px(28.);
const MARGIN: Pixels = px(8.);

/// The card on screen, or the one that will be.
#[derive(Default)]
pub struct HoverCard {
    about: Option<Named>,
    is_open: bool,
    /// The pointer is on it.
    is_held: bool,
    /// Opens it or closes it in a moment.
    wait: Option<Task<()>>,
}

impl Workspace {
    /// The pointer is on this tab or on this title. It marks its place in `Openers::card`.
    pub fn hover_about(&mut self, about: Named, cx: &mut Context<Self>) {
        if self.is_card_unwelcome()
            || self.hover_card.is_open && self.hover_card.about.as_ref() == Some(&about)
        {
            self.hover_card.wait = None;
            return;
        }
        let delay = if self.hover_card.is_open { NEXT } else { DELAY };
        self.change_card_after(delay, Some(about), cx);
    }

    /// Over a menu or a list, it would hide what the user does.
    fn is_card_unwelcome(&self) -> bool {
        self.popup().is_some() || self.list_mode().is_some()
    }

    /// What the card on screen is about.
    pub fn shown_card(&self) -> Option<Named> {
        let is_shown = self.hover_card.is_open && !self.is_card_unwelcome();
        self.hover_card.about.clone().filter(|_| is_shown)
    }

    /// The pointer comes on the card, or leaves it.
    pub fn hold_card(&mut self, held: bool, cx: &mut Context<Self>) {
        self.hover_card.is_held = held;
        match held {
            true => self.hover_card.wait = None,
            false => self.leave_card(cx),
        }
    }

    /// The pointer has left the tab, and maybe goes to the card.
    pub fn leave_card(&mut self, cx: &mut Context<Self>) {
        // A fast move is on the card before the tab hears that it was left.
        if self.hover_card.is_held {
            return;
        }
        match self.hover_card.is_open {
            true => self.change_card_after(GRACE, None, cx),
            false => self.hover_card = HoverCard::default(),
        }
    }

    pub fn close_card_now(&mut self, cx: &mut Context<Self>) {
        self.hover_card = HoverCard::default();
        cx.notify();
    }

    fn change_card_after(&mut self, delay: Duration, about: Option<Named>, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(delay);
        self.hover_card.wait = Some(cx.spawn(async move |this, cx| {
            timer.await;
            // It fails only when the window has closed.
            let _ = this.update(cx, |this, cx| {
                this.hover_card = HoverCard {
                    is_open: about.is_some(),
                    is_held: false,
                    about,
                    wait: None,
                };
                cx.notify();
            });
        }));
    }
}

/// The card at its place, beside the tab.
pub fn layer(
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let state = workspace.read(cx);
    let about = state.shown_card()?;
    let tab = state.openers.card.bounds()?;
    let all = content_bounds(window);
    let tab = Bounds::new(tab.origin - all.origin, tab.size);
    let is_pane = matches!(about, Named::Pane(..));
    let placement = Settings::get(cx).toolbar_placement;
    let place = Place::new(tab, all.size, placement, is_pane);
    let card = card(workspace, &about, place.room, window, cx)?;
    Some(deferred(place.holding(card)).into_any_element())
}

#[derive(Debug, PartialEq)]
enum Side {
    /// This far from the bottom of the window.
    Above(Pixels),
    /// This far from its top.
    Below(Pixels),
    /// The same, and higher when the card would leave the window.
    Beside(Pixels),
}

/// Where the card is in the window.
#[derive(Debug, PartialEq)]
struct Place {
    left: Pixels,
    side: Side,
    /// The most it can take of the height.
    room: Pixels,
}

impl Place {
    /// `tab`: what the card is about. `all`: the window without its shadow.
    fn new(
        tab: Bounds<Pixels>,
        all: Size<Pixels>,
        placement: ToolbarPlacement,
        is_pane: bool,
    ) -> Self {
        let (above, below) = (tab.top() - GAP, tab.bottom() + GAP);
        let above = (Side::Above(all.height - above), above - MARGIN);
        let below = (Side::Below(below), all.height - below - MARGIN);
        let beside = (Side::Beside(tab.top()), all.height - MARGIN * 2.);
        let (left, (side, room)) = match placement {
            // A capsule is most often at the bottom of the window.
            _ if is_pane && tab.top() > all.height * 0.75 => (tab.left(), above),
            _ if is_pane => (tab.left(), below),
            ToolbarPlacement::Left => (tab.right() + GAP, beside),
            ToolbarPlacement::Right => (tab.left() - WIDTH - GAP, beside),
            ToolbarPlacement::Below => (tab.left(), above),
            ToolbarPlacement::Above => (tab.left(), below),
        };
        Self {
            left: left.min(all.width - WIDTH - MARGIN).max(MARGIN),
            side,
            room,
        }
    }

    fn holding(self, card: Stateful<Div>) -> Div {
        let place = div().absolute().left(self.left);
        match self.side {
            Side::Above(bottom) => place.bottom(bottom).child(card),
            Side::Below(top) => place.top(top).child(card),
            Side::Beside(top) => {
                // The space over the card gives way when the card needs it.
                let space = div().h(top - MARGIN).min_h_0();
                let column = place.top(MARGIN).bottom(MARGIN).flex().flex_col();
                column.child(space).child(card.flex_none())
            }
        }
    }
}

/// One pane of the card.
struct Line {
    session: SessionId,
    pane: BlockId,
    tile: Tile,
    name: SharedString,
    folder: Option<SharedString>,
    reports: Vec<(Option<SharedString>, Report)>,
}

fn card(
    workspace: &Entity<Workspace>,
    about: &Named,
    room: Pixels,
    window: &Window,
    cx: &App,
) -> Option<Stateful<Div>> {
    let state = workspace.read(cx);
    let core = state.core().read(cx);
    let session = state.find(about.session(), cx)?;
    let (title, blocks): (_, Vec<&Block>) = match about {
        Named::Tab(_, tab) => {
            let tab = session.window(tab)?;
            (core.tab(tab).title.clean(), tab.blocks().collect())
        }
        Named::Pane(_, pane) => {
            let block = session.block(pane)?;
            (core.block_title(block).clean(), vec![block])
        }
        Named::Session(_) => return None,
    };
    let lines = blocks.into_iter().map(|block| {
        let title = core.block_title(block).clean();
        Line {
            session: session.id.clone(),
            pane: block.id.clone(),
            tile: core.block_tile(block),
            name: title.text,
            folder: title.folder.or_else(|| core.short_folder(&block.id)),
            reports: core.all_reports(&block.id),
        }
    });
    let theme = Theme::get(cx);
    let surfaces = &theme.surfaces;
    let holder = workspace.clone();
    let card = popup(Elevation::Popup, window, cx)
        .id("hover-card")
        .occlude()
        .flex()
        .flex_col()
        .w(WIDTH)
        .max_h(room)
        .rounded(RADIUS)
        .bg(surfaces.card)
        .border(hairline(window))
        .border_color(surfaces.card_edge)
        .py(px(4.))
        .child(
            div()
                .flex_none()
                .px(TEXT_X / 2.)
                .py(px(3.))
                .text_role(TextRole::Row)
                .font_weight(FontWeight::MEDIUM)
                .child(title.plain()),
        )
        .child(
            // Another tab starts from its first pane.
            div()
                .id(SharedString::from(format!("panes of {about:?}")))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(lines.map(|line| pane(line, workspace, cx))),
        )
        .on_hover(move |hovered, _, cx| {
            holder.update(cx, |workspace, cx| workspace.hold_card(*hovered, cx))
        });
    Some(card)
}

fn pane(line: Line, workspace: &Entity<Workspace>, cx: &App) -> Stateful<Div> {
    let surfaces = &Theme::get(cx).surfaces;
    let hover = surfaces.button_hover;
    let quiet = surfaces.text_secondary;
    let workspace = workspace.clone();
    let (session, pane) = (line.session, line.pane);
    let reports = line
        .reports
        .into_iter()
        .filter(|(_, report)| report.kind != Kind::Idle)
        .map(|(name, report)| {
            let text = said(name, &report);
            let color = match report.kind {
                Kind::Blocked => Theme::get(cx).palette.accent,
                Kind::Failed => Theme::get(cx).palette.danger,
                _ => quiet,
            };
            // The whole message, over as many lines as it needs.
            div().text_color(color).child(text)
        });
    div()
        .id(SharedString::from(pane.to_string()))
        .relative()
        .flex_none()
        .mx(px(4.))
        .py(px(3.))
        .pl(TEXT_X - px(4.))
        .pr(px(6.))
        .rounded(px(7.))
        .hover(move |row| row.bg(hover))
        .child(
            div()
                .absolute()
                .left(ICON_X - px(4.))
                .top(px(5.))
                .child(line.tile.glyph.view(ICON).text_color(surfaces.text)),
        )
        .child(div().text_role(TextRole::Row).child(fading_text(line.name)))
        .child(
            div()
                .text_role(TextRole::Detail)
                .text_color(quiet)
                .children(line.folder.map(fading_text))
                .children(reports),
        )
        .on_click(move |_, _, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.close_card_now(cx);
                workspace.go_to_pane(&session, &pane, cx);
            })
        })
}

/// `Working 40% · Indexing`, after the name of a helper.
fn said(name: Option<SharedString>, report: &Report) -> String {
    let state = match (report.kind, report.progress) {
        (Kind::Blocked | Kind::Failed, _) => report.reason().unwrap_or_default().to_owned(),
        (Kind::Working, Some(progress)) => format!("Working {progress}%"),
        (Kind::Working, None) => "Working".to_owned(),
        (Kind::Done, _) => "Done".to_owned(),
        (Kind::Idle, _) => "Idle".to_owned(),
    };
    let parts = [name.as_deref(), Some(&*state), report.message.as_deref()];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::status_tests::{report_of, says};
    use gpui::{point, size};
    use rex_client::ProgramState;

    #[test]
    fn the_card_has_the_room_on_its_side_of_the_tab() {
        let all = size(px(800.), px(600.));
        let place = |left: f32, top: f32, placement, is_pane| {
            let tab = Bounds::new(point(px(left), px(top)), size(px(100.), px(30.)));
            Place::new(tab, all, placement, is_pane)
        };
        let expected = |left: f32, side, room: f32| Place {
            left: px(left),
            side,
            room: px(room),
        };
        use ToolbarPlacement::*;
        let beside = expected(105., Side::Beside(px(550.)), 584.);
        assert_eq!(place(0., 550., Left, false), beside);
        let below = expected(512., Side::Below(px(45.)), 547.);
        assert_eq!(place(700., 10., Above, false), below);
        let above = expected(100., Side::Above(px(45.)), 547.);
        assert_eq!(place(100., 560., Below, false), above);
        assert_eq!(place(100., 560., Left, true), above);
        let below = expected(100., Side::Below(px(235.)), 357.);
        assert_eq!(place(100., 200., Left, true), below);
    }

    #[test]
    fn says_the_state_then_the_message() {
        let mut status = says(ProgramState::Working);
        status.programs[0].progress = Some(40);
        status.programs[0].msg = Some("Indexing".into());
        let report = report_of(&status).unwrap();
        assert_eq!(said(None, &report), "Working 40% · Indexing");
        assert_eq!(
            said(Some("Tests".into()), &report),
            "Tests · Working 40% · Indexing"
        );
        let failed = report_of(&says(ProgramState::Error)).unwrap();
        assert_eq!(said(None, &failed), "Failed");
    }
}
