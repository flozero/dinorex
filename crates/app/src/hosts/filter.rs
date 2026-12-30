//! Which hosts the sidebar shows.

use super::{Host, HostId, list, status};
use gpui::App;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The host of the window is there with each of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostFilter {
    #[default]
    All,
    Online,
    Only(BTreeSet<String>),
}

impl HostFilter {
    pub fn only(host: &HostId) -> Self {
        Self::Only([host.to_string()].into())
    }

    /// Whether the sidebar shows it. One that waits for an answer or that failed is always there:
    /// else nobody would see it.
    pub fn shows(&self, host: &Host, current: &HostId, cx: &App) -> bool {
        self.takes(host, current, cx) || status(host, cx).needs_user()
    }

    /// Whether the user chose it. `current`: the host of the window.
    pub fn takes(&self, host: &Host, current: &HostId, cx: &App) -> bool {
        host.id == *current
            || match self {
                Self::All => true,
                Self::Online => status(host, cx).is_connected(),
                Self::Only(ids) => ids.contains(host.id.as_ref()),
            }
    }

    /// Shows this host too, or hides it. The others stay as they are.
    pub fn toggled(&self, host: &HostId, current: &HostId, cx: &App) -> Self {
        let shown = list(cx).iter().filter(|host| self.takes(host, current, cx));
        let mut ids: BTreeSet<_> = shown.map(|host| host.id.to_string()).collect();
        if !ids.remove(host.as_ref()) {
            ids.insert(host.to_string());
        }
        match ids.len() == list(cx).len() {
            true => Self::All,
            false => Self::Only(ids),
        }
    }
}
