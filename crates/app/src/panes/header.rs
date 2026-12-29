//! The line at the top of a pane: icon, title, folder and buttons.

use super::content::PaneContent;
use crate::actions::shortcut;
use crate::core::Title;
use crate::drag::{Carried, drag};
use crate::files::{copies, show_transfers};
use crate::workspace::{Named, Workspace};
use dinorex_ui::color::{mix, most_readable};
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{
    Elevation, Icon, IconButton, Metrics, Motion, PaneButton, Settings, TextRole, Theme, Tile,
    Tooltip, Typography, fading_text, hairline, icon_button, working,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, Hsla, MouseButton, MouseDownEvent, Pixels, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use gpui_base::motion::transition;
use rex_client::{BlockId, SessionId, Toward};

const TITLE_HEIGHT: Pixels = px(22.);
const ICON: Pixels = px(14.);
const BUTTON: Pixels = px(22.);

/// What the header shows. It draws again only when this changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub session: SessionId,
    pub block: BlockId,
    pub title: Title,
    pub tile: Tile,
    pub focused: bool,
    pub zoomed: bool,
    pub floating: bool,
    /// Another pane stays in the layout without it.
    pub can_float: bool,
    /// The only pane of its tab.
    pub alone: bool,
    /// A card asks whether to close the pane.
    pub asked: bool,
    /// An action shows the header for a moment.
    pub revealed: bool,
}

pub struct PaneHeader {
    workspace: Entity<Workspace>,
    content: Entity<PaneContent>,
    look: Look,
    pane_hovered: bool,
    /// Over the terminal, the pointer leaves the pane for them.
    pills_hovered: bool,
    title_hovered: bool,
}

impl PaneHeader {
    pub fn new(
        workspace: Entity<Workspace>,
        content: &Entity<PaneContent>,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Self {
        // It tells the color of its program.
        cx.observe(content, |_, _, cx| cx.notify()).detach();
        let mut shown = None;
        cx.observe(&copies(cx).clone(), move |this: &mut Self, copies, cx| {
            let percent = copies.read(cx).percent_for(&this.look.block);
            if percent != shown {
                shown = percent;
                cx.notify();
            }
        })
        .detach();
        Self {
            workspace,
            content: content.clone(),
            look,
            pane_hovered: false,
            pills_hovered: false,
            title_hovered: false,
        }
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            cx.notify();
        }
    }

    pub fn set_pane_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.pane_hovered = hovered;
        cx.notify();
    }

    /// The colors of the text and of what is quieter, on the color of the program if it has one.
    fn inks(&self, cx: &App) -> (Hsla, Hsla) {
        let palette = &Theme::get(cx).palette;
        let is_plain = Settings::get(cx).pane_headers != ShownWhen::Always && !self.look.floating;
        let behind = self.content.read(cx).program_color(cx);
        match behind.filter(|_| !is_plain) {
            Some(behind) => {
                let ink = most_readable(behind, [palette.content, palette.surface]);
                (ink, mix(behind, ink, 0.65))
            }
            None => (palette.content, palette.content_secondary),
        }
    }

    fn named(&self) -> Named {
        Named::Pane(self.look.session.clone(), self.look.block.clone())
    }

    /// A button for an action of the list, on this pane.
    fn button(
        &self,
        id: &'static str,
        shortcut: Option<SharedString>,
        icon: Icon,
        label: &'static str,
        run: fn(&mut Workspace, &SessionId, &BlockId, &mut Window, &mut Context<Workspace>),
    ) -> IconButton {
        let workspace = self.workspace.clone();
        let (session, block) = (self.look.session.clone(), self.look.block.clone());
        icon_button(id, icon)
            .pane_header()
            .tooltip(Tooltip::new(label).shortcut(shortcut))
            .on_click(move |_, window, cx| {
                workspace.update(cx, |workspace, cx| {
                    run(workspace, &session, &block, window, cx)
                })
            })
    }

    fn buttons(&self, cx: &App) -> Vec<(PaneButton, IconButton)> {
        let zoom = |icon, label| {
            self.button(
                "pane.zoom",
                shortcut("pane.zoom", cx),
                icon,
                label,
                |workspace, session, block, _, cx| workspace.toggle_zoom(session, block, cx),
            )
            .disabled(self.look.alone && !self.look.zoomed)
        };
        let close = self
            .button(
                "pane.close",
                shortcut("pane.close", cx),
                Icon::Close,
                "Close Pane",
                |workspace, session, block, window, cx| {
                    workspace.close_pane(session, block, window, cx)
                },
            )
            .disabled(self.look.alone);
        let last = match self.look.floating {
            true => self.minimize(cx).disabled(self.look.alone),
            false => close,
        };
        if self.look.zoomed {
            let restore = zoom(Icon::Restore, "Restore Pane").accent(self.look.floating);
            return vec![(PaneButton::Zoom, restore), (PaneButton::Close, last)];
        }
        let split_right = self.button(
            "pane.split.right",
            shortcut("pane.split.right", cx),
            Icon::SplitRight,
            "Split Right",
            |workspace, session, block, _, cx| workspace.split(session, block, Toward::Right, cx),
        );
        let split_down = self.button(
            "pane.split.down",
            shortcut("pane.split.down", cx),
            Icon::SplitDown,
            "Split Down",
            |workspace, session, block, _, cx| workspace.split(session, block, Toward::Down, cx),
        );
        let float = self
            .button(
                "pane.float",
                shortcut("pane.float", cx),
                Icon::Float,
                if self.look.floating {
                    "Dock Pane"
                } else {
                    "Float Pane"
                },
                |workspace, session, block, _, cx| workspace.toggle_float(session, block, cx),
            )
            .accent(self.look.floating)
            .disabled(!self.look.floating && !self.look.can_float);
        vec![
            (PaneButton::SplitRight, split_right),
            (PaneButton::SplitDown, split_down),
            (PaneButton::Float, float),
            (PaneButton::Zoom, zoom(Icon::Zoom, "Zoom Pane")),
            (PaneButton::Close, last),
        ]
    }

    /// The last button of a floating pane.
    fn minimize(&self, cx: &App) -> IconButton {
        self.button(
            "pane.minimize_floating",
            shortcut("pane.minimize_floating", cx),
            Icon::Minimize,
            "Minimize",
            |workspace, session, block, _, cx| workspace.minimize_pane(session, block, cx),
        )
    }

    /// How far the files of this pane are. A click shows them all.
    fn copies(&self, cx: &App) -> Option<AnyElement> {
        let percent = copies(cx).read(cx).percent_for(&self.look.block)?;
        let workspace = self.workspace.clone();
        let color = self.inks(cx).1;
        let button = div()
            .id("copies")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(BUTTON)
            .mr(px(2.))
            .child(working("progress", Some(percent), color))
            .tooltip(Tooltip::new("Transfers").build())
            .on_click(move |_, window, cx| {
                workspace.update(cx, |workspace, cx| show_transfers(workspace, window, cx))
            });
        Some(button.into_any_element())
    }

    /// The icon and the title, on a pill while the pointer is over them.
    fn title(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (ink, quiet) = self.inks(cx);
        let shown = transition(
            "title-pill",
            if self.title_hovered { 1. } else { 0. },
            Motion::PaneHeaderButton.transition(Settings::get(cx).animation),
            window,
            cx,
        );
        let icon = match self.title_hovered {
            true => Icon::Move.view(ICON),
            false => self.look.tile.glyph.view(ICON),
        };
        let title = fading_text(self.look.title.text.clone());
        let title = match &self.look.title.folder {
            Some(folder) => title.then(format!(" {folder}"), quiet),
            None => title,
        };
        div()
            .id("title")
            .flex()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .h(TITLE_HEIGHT)
            .px(px(6.))
            .rounded(TITLE_HEIGHT / 2.)
            .bg(quiet.opacity(0.08 * shown))
            .relative()
            .when(self.title_hovered, |title| {
                title.child(self.workspace.read(cx).openers.card.mark())
            })
            .child(icon.text_color(ink))
            .child(div().min_w_0().child(title))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.title_hovered = *hovered;
                let about = this.named();
                this.workspace.update(cx, |workspace, cx| match hovered {
                    true => workspace.hover_about(about, cx),
                    false => workspace.leave_card(cx),
                });
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        let named = this.named();
                        this.workspace.update(cx, |workspace, cx| {
                            workspace.start_rename(named, window, cx)
                        });
                        cx.stop_propagation();
                    }
                }),
            )
            .into_any_element()
    }
}

impl PaneHeader {
    /// A right click opens the menu of the button, not the one of the pane.
    fn hideable(&self, which: PaneButton, button: IconButton) -> Div {
        let workspace = self.workspace.clone();
        div().child(button).on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                workspace.update(cx, |workspace, cx| {
                    const SETTING: &str = "interface.panes.hidden_buttons";
                    workspace.open_button_menu(SETTING, which.name(), event.position, window, cx)
                });
            },
        )
    }

    /// The buttons, with the mark of the question about closing the pane.
    fn button_row(&self, cx: &App) -> gpui::Div {
        let asked = self.workspace.read(cx).asked_about(&self.named());
        let row = div().flex().flex_none().gap(px(2.)).relative();
        let settings = Settings::get(cx);
        let quiet = self.inks(cx).1;
        let buttons = self.buttons(cx).into_iter();
        let buttons = buttons.filter(|(which, _)| settings.shows_pane_button(*which));
        let buttons = buttons.map(|(which, button)| self.hideable(which, button.ink(quiet)));
        // The button that closes is the last one.
        row.children(buttons).children(asked.map(|target| {
            let place = div().absolute().right_0().size(BUTTON);
            place.child(target.mark())
        }))
    }

    /// A left press carries the pane, a right one opens its menu.
    fn grip(element: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        element
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let carried = Carried::Pane(this.look.session.clone(), this.look.block.clone());
                    // A floating window moves with its header: see `PaneArea::press_header`.
                    if event.click_count == 1 && !this.look.floating {
                        this.workspace.update(cx, |workspace, cx| {
                            let load = workspace.load(carried, event.position, cx);
                            drag(cx).update(cx, |drag, cx| drag.press(load, window, cx));
                        });
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let named = this.named();
                    this.workspace.update(cx, |workspace, cx| {
                        workspace.open_menu(named, event.position, window, cx)
                    });
                    cx.stop_propagation();
                }),
            )
    }

    /// Over the terminal, that has the mouse between the two pills.
    fn floating(&self, row: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let settings = Settings::get(cx);
        let is_hovered = self.pane_hovered || self.pills_hovered;
        let is_hovered = is_hovered && settings.pane_headers == ShownWhen::OnHover;
        let is_shown = is_hovered || self.look.revealed || self.look.asked;
        let policy = Motion::PaneHeaderButton.transition(settings.animation);
        let share = if is_shown { 1. } else { 0. };
        let share = transition("floating", share, policy, window, cx);
        if share == 0. {
            return row;
        }
        let theme = Theme::get(cx);
        let fill = theme.surfaces.pane.alpha(1.);
        let shadows = Elevation::Popup.shadows(theme.dark, hairline(window));
        let pill = |id: &'static str, cx: &mut Context<Self>| {
            let pill = div()
                .id(id)
                .min_w_0()
                .rounded(TITLE_HEIGHT / 2.)
                .bg(fill)
                .shadow(shadows.clone())
                .opacity(share)
                .occlude()
                .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                    this.pills_hovered = *is_hovered;
                    cx.notify();
                }));
            Self::grip(pill, cx)
        };
        let title = pill("title-place", cx).child(self.title(window, cx));
        let buttons = pill("buttons-place", cx).flex().flex_none();
        row.justify_between()
            .gap(px(8.))
            .child(title)
            .child(buttons.children(self.copies(cx)).child(self.button_row(cx)))
    }
}

impl Render for PaneHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        let row = div()
            .flex()
            .items_center()
            .size_full()
            .pl(metrics.pane_header_inset)
            .pt(px(1.))
            .pr(metrics.pane_header_inset + px(1.5))
            .text_role(TextRole::PaneTitle)
            .text_color(self.inks(cx).0);
        let is_always_shown = Settings::get(cx).pane_headers == ShownWhen::Always;
        if !is_always_shown && !self.look.floating {
            return self.floating(row, window, cx).into_any_element();
        }
        let is_shown = self.look.focused || self.pane_hovered || self.look.asked;
        let buttons_shown = transition(
            "buttons",
            if is_shown { 1. } else { 0. },
            Motion::PaneHeaderButton.transition(Settings::get(cx).animation),
            window,
            cx,
        );
        let row = row
            .id("pane-header")
            .child(self.title(window, cx))
            .child(div().flex_1())
            .children(self.copies(cx))
            .child(self.button_row(cx).opacity(buttons_shown));
        Self::grip(row, cx).into_any_element()
    }
}
