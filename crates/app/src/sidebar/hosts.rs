//! The hosts in the sidebar: a heading for each one, then its sessions. The ones that the user has
//! disconnected are together at the end. With only this computer, nothing of it is shown.

use super::Sidebar;
use super::row_view::{hover_share, plus_button};
use super::rows::{place, place_hosts};
use crate::core::Core;
use crate::hosts::{self, Host, HostId, HostStatus, order};
use crate::tab_parts::part;
use dinorex_ui::{
    Icon, Metrics, Motion, PillKind, Settings, TextRole, Theme, Tooltip, Typography, fading_text,
    pill_button, working,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, MouseButton, MouseDownEvent, Pixels,
    SharedString, Window, div, prelude::*, px,
};
use gpui_base::motion::spring;
use std::ops::Range;

/// The heading of the hosts that are not connected.
const DISCONNECTED: SharedString = SharedString::new_static("Disconnected");

impl Sidebar {
    /// The sessions of every host, one host under the other.
    pub(super) fn hosts(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metrics = Metrics::get(cx);
        let (shown, off): (Vec<HostId>, Vec<HostId>) = {
            let listed = self.listed_hosts(cx);
            let (shown, off): (Vec<_>, Vec<_>) = listed.partition(|host| host.core.is_some());
            let ids = |hosts: Vec<&Host>| hosts.iter().map(|host| host.id.clone()).collect();
            (ids(shown), ids(off))
        };
        let tops = self.tops(cx);
        let mut parts = Vec::new();
        for (id, top) in shown.iter().zip(tops) {
            parts.extend(self.host(id, top, width, window, cx));
        }
        if !off.is_empty() {
            parts.push(self.disconnected(&off, cx).into_any_element());
        }
        let others = hosts::list(cx).len() - shown.len() - off.len();
        if others > 0 {
            parts.push(self.left_out(others, cx).into_any_element());
        }
        div()
            .flex()
            .flex_col()
            .gap(metrics.sidebar_host_gap)
            .pb(px(4.))
            .children(parts)
            .into_any_element()
    }

    #[cfg(test)]
    pub fn host_names(&self, cx: &App) -> Vec<SharedString> {
        self.listed_hosts(cx).map(Host::name).collect()
    }

    /// The ones that the user wants to see.
    fn listed_hosts<'a>(&self, cx: &'a App) -> impl Iterator<Item = &'a Host> + use<'a> {
        let workspace = self.workspace.read(cx);
        let (filter, current) = (workspace.host_filter.clone(), workspace.host(cx).clone());
        let hosts = hosts::list(cx).iter();
        hosts.filter(move |host| filter.shows(host, &current, cx))
    }

    /// The hosts that have a client, and the height of the rows of each one.
    fn heights(&self, cx: &App) -> Vec<(Entity<Core>, Pixels)> {
        let metrics = Metrics::get(cx);
        let filter = self.workspace.read(cx).filter_text(cx);
        let height = |core: &Entity<Core>| {
            let listed = self.listed_of(core, cx);
            if listed.is_empty() {
                return metrics.sidebar_row_height;
            }
            let groups = self.groups(core, &listed, &filter, cx);
            let order: Vec<_> = (0..groups.len()).collect();
            place(&groups, &order, !filter.is_empty(), &metrics).1
        };
        let cores = self.listed_hosts(cx).filter_map(|host| host.core.as_ref());
        cores.map(|core| (core.clone(), height(core))).collect()
    }

    fn tops(&self, cx: &App) -> Vec<Pixels> {
        let heights: Vec<_> = self.heights(cx).iter().map(|(_, height)| *height).collect();
        place_hosts(&heights, &Metrics::get(cx))
    }

    /// Where the rows of the host on screen are in the list. `None` when it is alone.
    pub(super) fn rows_of_current(&self, cx: &App) -> Option<Range<Pixels>> {
        if !hosts::has_remote(cx) {
            return None;
        }
        let current = self.workspace.read(cx).core();
        let heights = self.heights(cx);
        let index = heights.iter().position(|(core, _)| core == current)?;
        let top = self.tops(cx)[index];
        Some(top..top + heights[index].1)
    }

    fn host(
        &mut self,
        id: &HostId,
        top: Pixels,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let metrics = Metrics::get(cx);
        let key = heading_key(id);
        let hover = hover_share(&key, self.hovered.as_ref() == Some(&key), window, cx);
        let host = hosts::get(id, cx)?;
        let (core, status) = (host.core.clone()?, hosts::status(host, cx));
        let heading = self
            .host_heading(host, &status, hover, cx)
            .into_any_element();
        let (rows, height) = self.list(&core, top, width, window, cx);
        let rows = match rows.is_empty() && core.read(cx).state().sessions.is_empty() {
            true => self.instead(id, &status, cx).into_any_element(),
            false => {
                let policy = Motion::sidebar_rows(Settings::get(cx).animation);
                let height = spring(part(id, "list-height"), height, policy, window, cx);
                let rows = div().relative().h(height).children(rows);
                rows.into_any_element()
            }
        };
        let host = div()
            .flex()
            .flex_col()
            .gap(metrics.sidebar_row_gap)
            .child(heading)
            .child(rows);
        let host = order::takes_drop(host, hosts::get(id, cx)?, cx);
        Some(host.into_any_element())
    }

    fn host_heading(
        &self,
        host: &Host,
        status: &HostStatus,
        hover: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = Theme::get(cx);
        let color = theme.surfaces.text.opacity(0.7);
        let is_well = matches!(status, HostStatus::Connected | HostStatus::Connecting);
        let icon = match is_well {
            true => {
                let own = host.saved.as_ref().and_then(|saved| saved.color());
                let own = own.map(|own| own.color(theme));
                host.icon().view(px(12.)).text_color(own.unwrap_or(color))
            }
            false => Icon::Alert.view(px(12.)).text_color(theme.palette.warning),
        };
        let connecting = *status == HostStatus::Connecting;
        let connecting = connecting.then(|| working(part(&host.id, "way"), None, color));
        let tooltip = (!is_well).then(|| Tooltip::new(status.text()).build());
        let (click, menu) = (host.id.clone(), host.id.clone());
        let needs_user = !is_well && !status.is_connected();
        let new = status.is_connected().then(|| {
            let host = host.id.clone();
            plus_button(part(&host, "new-session"), "New Session", hover, cx).on_click(
                cx.listener(move |this, _, window, cx| this.new_session_on(&host, window, cx)),
            )
        });
        order::drags(heading_row(part(&host.id, "host"), cx), host)
            .pr(Metrics::get(cx).sidebar_inset + px(4.))
            .text_color(color)
            .child(icon)
            .child(div().min_w_0().child(fading_text(host.name())))
            .children(connecting)
            .child(div().flex_1())
            .children(new)
            .on_hover(self.follow_hover(&heading_key(&host.id), cx))
            .when_some(tooltip, |row, tooltip| row.tooltip(tooltip))
            .on_click(cx.listener(move |this, _, window, cx| {
                match needs_user {
                    true => hosts::show(&click, cx),
                    false => this
                        .workspace
                        .update(cx, |workspace, cx| workspace.go_to_host(&click, window, cx)),
                }
            }))
            .on_mouse_down(MouseButton::Right, self.open_host_menu(menu))
    }

    pub fn new_session_on(&mut self, host: &HostId, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.update(cx, |workspace, cx| {
            workspace.on_host(host, window, cx, |w, _, cx| w.new_session(None, cx));
        });
    }

    /// What stands for the sessions of a host that has none to show.
    fn instead(&self, id: &HostId, status: &HostStatus, cx: &Context<Self>) -> Div {
        let is_connected = status.is_connected();
        let button = match status {
            _ if is_connected => Some("New Session"),
            HostStatus::Connecting => None,
            HostStatus::Asks(_) | HostStatus::Doubt(_) => Some("Answer"),
            HostStatus::Waits(_) => Some("Show"),
            _ => Some("Try Again"),
        };
        let text = match is_connected {
            true => "No sessions".to_owned(),
            false => status.text(),
        };
        let retries = status.can_retry();
        let host = id.clone();
        let button = button.map(|label| {
            pill_button(part(id, "help"), label, PillKind::Quiet, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    if is_connected {
                        this.new_session_on(&host, window, cx);
                    } else if retries {
                        let hosts = hosts::shared(cx).clone();
                        hosts.update(cx, |hosts, cx| hosts.retry(&host, cx));
                    } else {
                        hosts::show(&host, cx);
                    }
                },
            ))
        });
        line(text, cx).children(button)
    }

    fn disconnected(&self, ids: &[HostId], cx: &Context<Self>) -> Div {
        let metrics = Metrics::get(cx);
        let is_open = self.shows_disconnected;
        let chevron = match is_open {
            true => Icon::ChevronDown,
            false => Icon::ChevronRight,
        };
        let color = Theme::get(cx).surfaces.text_secondary;
        let heading = heading_row(DISCONNECTED, cx)
            .text_color(color)
            .child(format!("{DISCONNECTED} ({})", ids.len()))
            .child(chevron.view(px(10.)).text_color(color))
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_disconnected = !this.shows_disconnected;
                cx.notify();
            }));
        let shown = ids.iter().filter(|_| is_open);
        let rows = shown.filter_map(|id| self.disconnected_row(id, cx));
        div()
            .flex()
            .flex_col()
            .gap(metrics.sidebar_row_gap)
            .child(heading)
            .children(rows)
    }

    /// How many hosts the user does not want to see. A click shows them again.
    fn left_out(&self, count: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let text = match count {
            1 => "1 other host".to_owned(),
            count => format!("{count} other hosts"),
        };
        heading_row("left-out", cx)
            .text_color(Theme::get(cx).surfaces.text_secondary)
            .child(text)
            .tooltip(Tooltip::new("Choose Hosts").build())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let workspace = this.workspace.clone();
                workspace.update(cx, |workspace, cx| {
                    workspace.open_filter_menu(Some(event.position()), window, cx)
                });
            }))
    }

    fn disconnected_row(
        &self,
        id: &HostId,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let host = hosts::get(id, cx)?;
        let status = hosts::status(host, cx);
        let text = match &status {
            HostStatus::SameAs(_) | HostStatus::Failed(_) => {
                format!("{}: {}", host.name(), status.text())
            }
            _ => host.name().into(),
        };
        let label = match &status {
            HostStatus::Disconnected => Some("Connect"),
            HostStatus::Failed(_) => Some("Details"),
            _ => None,
        };
        let button = label.map(|label| {
            let host = id.clone();
            pill_button(part(id, "connect"), label, PillKind::Quiet, cx).on_click(
                move |_, _, cx| {
                    // Without a client, it shows its page.
                    let hosts = hosts::shared(cx).clone();
                    hosts.update(cx, |hosts, cx| hosts.connect(&host, cx));
                },
            )
        });
        let row = line(text, cx)
            .children(button)
            .on_mouse_down(MouseButton::Right, self.open_host_menu(id.clone()));
        Some(row)
    }

    fn open_host_menu(
        &self,
        host: HostId,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let workspace = self.workspace.clone();
        move |event, window, cx| {
            cx.stop_propagation();
            workspace.update(cx, |workspace, cx| {
                workspace.open_host_menu(&host, event.position, window, cx)
            });
        }
    }
}

/// What the pointer is on, when it is on the heading of this host.
fn heading_key(host: &HostId) -> SharedString {
    format!("host:{host}").into()
}

fn heading_row(id: impl Into<gpui::ElementId>, cx: &App) -> gpui::Stateful<Div> {
    let metrics = Metrics::get(cx);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(metrics.sidebar_heading_height)
        .px(metrics.sidebar_inset + px(9.5))
        .text_role(TextRole::HostName)
}

/// A line in place of the sessions.
fn line(text: String, cx: &App) -> Div {
    let metrics = Metrics::get(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .h(metrics.sidebar_row_height)
        .pl(metrics.sidebar_inset + px(9.5))
        .pr(metrics.sidebar_inset)
        .text_role(TextRole::Detail)
        .text_color(Theme::get(cx).surfaces.text_secondary)
        .child(div().flex_1().min_w_0().child(fading_text(text)))
}
