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
    AnyElement, App, Context, Div, Entity, FontWeight, Pixels, SharedString, Stateful, Task,
    Window, deferred, div, prelude::*, px,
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

    /// The pointer has left the tab, and maybe goes to the card.
    pub fn leave_card(&mut self, cx: &mut Context<Self>) {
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
    let card = card(workspace, &about, window, cx)?;
    let all = content_bounds(window);
    let (left, top) = (tab.left() - all.left(), tab.top() - all.top());
    let widest = all.size.width - WIDTH - MARGIN;
    let place = div().absolute();
    let is_pane = matches!(about, Named::Pane(..));
    let place = match Settings::get(cx).toolbar_placement {
        ToolbarPlacement::Left if !is_pane => place.left(left + tab.size.width + GAP).top(top),
        ToolbarPlacement::Right if !is_pane => place.left(left - WIDTH - GAP).top(top),
        ToolbarPlacement::Below if !is_pane => {
            let bottom = all.size.height - top + GAP;
            place.left(left.min(widest)).bottom(bottom)
        }
        // A capsule is most often at the bottom of the window.
        _ if is_pane && top > all.size.height * 0.75 => place
            .left(left.min(widest))
            .bottom(all.size.height - top + GAP),
        _ => place
            .left(left.min(widest))
            .top(top + tab.size.height + GAP),
    };
    Some(deferred(place.child(card)).into_any_element())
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
    window: &Window,
    cx: &App,
) -> Option<Stateful<Div>> {
    let state = workspace.read(cx);
    let core = state.core().read(cx);
    let session = state.find(about.session(), cx)?;
    let (title, blocks): (_, Vec<&Block>) = match about {
        Named::Tab(_, tab) => {
            let tab = session.window(tab)?;
            (core.tab(tab).title, tab.blocks().collect())
        }
        Named::Pane(_, pane) => {
            let block = session.block(pane)?;
            (core.block_title(block), vec![block])
        }
        Named::Session(_) => return None,
    };
    let lines = blocks.into_iter().map(|block| {
        let title = core.block_title(block);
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
    let (enter, close) = (workspace.clone(), workspace.clone());
    let card = popup(Elevation::Popup, window, cx)
        .id("hover-card")
        .occlude()
        .w(WIDTH)
        .rounded(RADIUS)
        .bg(surfaces.card)
        .border(hairline(window))
        .border_color(surfaces.card_edge)
        .py(px(4.))
        .child(
            div()
                .px(TEXT_X / 2.)
                .py(px(3.))
                .text_role(TextRole::Row)
                .font_weight(FontWeight::MEDIUM)
                .child(title.plain()),
        )
        .children(lines.map(|line| pane(line, workspace, cx)))
        .on_hover(move |hovered, _, cx| {
            let workspace = if *hovered { &enter } else { &close };
            workspace.update(cx, |workspace, cx| match hovered {
                true => workspace.hover_card.wait = None,
                false => workspace.leave_card(cx),
            })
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
    use rex_client::ProgramState;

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
