//! The line at the top of a pane: icon, title, folder and buttons.

use crate::actions::shortcut;
use crate::core::Title;
use crate::drag::{Carried, drag};
use crate::files::{copies, show_transfers};
use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    Icon, IconButton, Metrics, Motion, Settings, TextRole, Theme, Tile, Tooltip, Typography,
    fading_text, icon_button, working,
};
use gpui::{
    AnyElement, App, Context, Entity, MouseButton, MouseDownEvent, Pixels, SharedString, Window,
    div, prelude::*, px,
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
    /// The only pane of its tab.
    pub alone: bool,
    /// A card asks whether to close the pane.
    pub asked: bool,
}

pub struct PaneHeader {
    workspace: Entity<Workspace>,
    look: Look,
    pane_hovered: bool,
    title_hovered: bool,
}

impl PaneHeader {
    pub fn new(workspace: Entity<Workspace>, look: Look, cx: &mut Context<Self>) -> Self {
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
            look,
            pane_hovered: false,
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

    fn buttons(&self, cx: &App) -> Vec<IconButton> {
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
        if self.look.zoomed {
            return vec![zoom(Icon::Restore, "Restore Pane"), close];
        }
        vec![
            self.button(
                "pane.split.right",
                shortcut("pane.split.right", cx),
                Icon::SplitRight,
                "Split Right",
                |workspace, session, block, _, cx| {
                    workspace.split(session, block, Toward::Right, cx)
                },
            ),
            self.button(
                "pane.split.down",
                shortcut("pane.split.down", cx),
                Icon::SplitDown,
                "Split Down",
                |workspace, session, block, _, cx| {
                    workspace.split(session, block, Toward::Down, cx)
                },
            ),
            self.button(
                "pane.float",
                None,
                Icon::Float,
                "Float Pane",
                |_, _, _, _, _| {},
            )
            .disabled(true),
            zoom(Icon::Zoom, "Zoom Pane"),
            close,
        ]
    }

    /// How far the files of this pane are. A click shows them all.
    fn copies(&self, cx: &App) -> Option<AnyElement> {
        let percent = copies(cx).read(cx).percent_for(&self.look.block)?;
        let workspace = self.workspace.clone();
        let color = Theme::get(cx).palette.content_secondary;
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
        let palette = Theme::get(cx).palette.clone();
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
            Some(folder) => title.then(format!(" {folder}"), palette.content_secondary),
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
            .bg(palette.content_secondary.opacity(0.08 * shown))
            .relative()
            .when(self.title_hovered, |title| {
                title.child(self.workspace.read(cx).openers.card.mark())
            })
            .child(icon.text_color(palette.content))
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

impl Render for PaneHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        let asked = self.workspace.read(cx).asked_about(&self.named());
        let buttons_shown = transition(
            "buttons",
            if self.look.focused || self.pane_hovered || self.look.asked {
                1.
            } else {
                0.
            },
            Motion::PaneHeaderButton.transition(Settings::get(cx).animation),
            window,
            cx,
        );
        div()
            .id("pane-header")
            .flex()
            .items_center()
            .size_full()
            .pl(metrics.pane_header_inset)
            .pt(px(1.))
            .pr(metrics.pane_header_inset + px(1.5))
            .text_role(TextRole::PaneTitle)
            .text_color(Theme::get(cx).palette.content)
            .child(self.title(window, cx))
            .child(div().flex_1())
            .children(self.copies(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(2.))
                    .relative()
                    .opacity(buttons_shown)
                    .children(self.buttons(cx))
                    // The button that closes is the last one.
                    .children(asked.map(|target| {
                        let place = div().absolute().right_0().size(BUTTON);
                        place.child(target.mark())
                    })),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let carried = Carried::Pane(this.look.session.clone(), this.look.block.clone());
                    if event.click_count == 1 {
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
}
