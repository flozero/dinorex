//! The other pages. Most of them come later.

use super::{Control, Page, Section, choice, choices, field, number, range, setting, switch};
use crate::settings::{Density, NoticePosition};

pub const SECTIONS: &[Section] = &[
    Section {
        page: Page::General,
        title: "This device",
        settings: &[
            switch("general.client.remote_control", "Remote control")
                .about("The rex command and scripts can use this window.")
                .words("rex do cli script automation")
                .feature("client-info-remote-control")
                .checked("the settings of a new Mac app")
                .ready(field!(allow_remote_control)),
            setting("general.client.label", "Name", Control::Text)
                .words("device label host")
                .feature("client-info-label"),
            switch("interface.launch.login", "Open at login")
                .words("startup autostart")
                .feature("startup-open-rex-at-login")
                .later(4),
            switch("interface.launch.show_window", "Show a window at start")
                .words("startup launch hidden")
                .feature("startup-show-a-window-when-rex-opens"),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "In the window",
        settings: &[choices(
            "notifications.overview.position",
            "Position",
            NoticePosition::CHOICES,
        )
        .about("Where notices show in the window.")
        .words("notification corner toast")
        .feature("in-app-notifications-notification-position")
        .ready(field!(notice_position))],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "Activity of programs",
        settings: &[
            switch(
                "notifications.activity.animate_blocked",
                "Move the title of blocked tabs",
            )
            .about("The message of a program that waits for you scrolls on its tab.")
            .words("animate bounce attention")
            .feature("program-activity-animate-blocked-tabs")
            .ready(field!(scroll_blocked_message)),
            switch("notifications.activity.tab_activity", "Show it on tabs")
                .words("dots progress badge")
                .feature("program-activity-show-activity-in-tabs")
                .checked("the changelog of the Mac app"),
            switch(
                "notifications.activity.idle_in_activity",
                "Keep idle programs in the list",
            )
            .words("filter activity")
            .feature("program-activity-include-idle-processes-in-activity")
            .checked("the changelog of the Mac app"),
            switch(
                "notifications.activity.system_notifications",
                "System notifications",
            )
            .words("desktop alert")
            .feature("program-activity-show-system-notifications"),
            switch("notifications.activity.dock_badge", "Count on the icon")
                .words("badge dock")
                .feature("program-activity-badge-dock-icon")
                .checked("the changelog of the Windows app"),
            switch("notifications.activity.sounds", "Sounds")
                .words("play audio")
                .feature("program-activity-play-sounds"),
            setting(
                "notifications.activity.sound_volume",
                "Volume",
                Control::Share,
            )
            .words("sound loud")
            .feature("program-activity-sound-volume"),
            switch(
                "notifications.activity.status_working",
                "When a program works",
            )
            .feature("program-activity-working"),
            switch(
                "notifications.activity.status_blocked",
                "When a program waits for you",
            )
            .feature("program-activity-blocked"),
            switch(
                "notifications.activity.status_error",
                "When a program fails",
            )
            .feature("program-activity-error"),
            switch(
                "notifications.activity.status_done",
                "When a program finishes",
            )
            .feature("program-activity-done"),
            switch(
                "notifications.macos.terminal_notifications",
                "Notifications of programs",
            )
            .words("osc 9 777")
            .feature("system-notifications-terminal-notifications"),
            switch(
                "notifications.tailscale.approval",
                "A device waits for approval",
            )
            .words("tailscale")
            .feature("system-notifications-tailscale-device-approval")
            .later(5),
            switch("notifications.tailscale.failures", "Tailscale fails")
                .feature("system-notifications-tailscale-failures")
                .later(5),
            switch("notifications.tailscale.sign_in", "Tailscale needs a login")
                .feature("system-notifications-tailscale-sign-in")
                .later(5),
        ],
        more: None,
    },
    Section {
        page: Page::Integrations,
        title: "Agents",
        settings: &[
            switch("integrations.agents.name_sessions", "Agents name sessions")
                .words("claude codex label title")
                .feature("agent-behavior-let-agents-name-sessions")
                .checked("the changelog of the Mac app"),
        ],
        more: None,
    },
    Section {
        page: Page::RemoteHosts,
        title: "SSH",
        settings: &[
            choices(
                "remote_hosts.ssh.agent",
                "SSH agent",
                &[
                    choice("system", "The one of the system"),
                    choice("1password", "1Password"),
                    choice("bitwarden", "Bitwarden"),
                    choice("yubikey_agent", "yubikey-agent"),
                    choice("gpg_agent", "gpg-agent"),
                    choice("custom", "Another one"),
                ],
            )
            .words("keys")
            .feature("ssh-ssh-agent")
            .later(5),
            setting("remote_hosts.ssh.custom_path", "Socket", Control::Text)
                .words("ssh agent path")
                .feature("ssh-ssh-agent-socket")
                .later(5),
        ],
        more: None,
    },
    Section {
        page: Page::QuickTerminal,
        title: "Quick terminal",
        settings: &[
            setting("quick_terminal.shortcut", "Shortcut", Control::Text)
                .feature("quick-terminal-shortcut")
                .later(5),
            setting("quick_terminal.host", "Host", Control::Text)
                .feature("quick-terminal-host")
                .later(5),
            switch(
                "quick_terminal.close_unfocused",
                "Close it when another window is used",
            )
            .feature("quick-terminal-close-when-focus-is-lost")
            .later(5),
            setting("quick_terminal.width", "Width", Control::Share)
                .feature("quick-terminal-window-width")
                .later(5),
            setting("quick_terminal.height", "Height", Control::Share)
                .feature("quick-terminal-window-height")
                .later(5),
            setting("quick_terminal.position", "Position", Control::Text)
                .words("pin edge")
                .feature("quick-terminal-window-pin-to")
                .later(5),
            setting("quick_terminal.screen", "Screen", Control::Text)
                .words("monitor display")
                .feature("quick-terminal-window-open-on")
                .later(5),
            switch(
                "quick_terminal.hide_when_shared",
                "Hide it when the screen is shared",
            )
            .feature("quick-terminal-window-hide-during-screen-sharing")
            .later(5),
            switch("quick_terminal.own_style", "Its own style")
                .feature("quick-terminal-window-style")
                .later(5),
            choices("quick_terminal.density", "Pane style", Density::CHOICES)
                .feature("quick-terminal-window-pane-style")
                .later(5),
            switch("quick_terminal.toolbar", "Show the tabs")
                .feature("quick-terminal-window-toolbar")
                .later(5),
            setting(
                "quick_terminal.transparency",
                "Transparency",
                Control::Share,
            )
            .feature("quick-terminal-window-transparency")
            .later(5),
            number(
                "quick_terminal.minimized",
                "Minimized floating windows",
                range(0., 10., 1., ""),
            )
            .feature("floating-windows-minimized-floating-windows")
            .later(5),
        ],
        more: None,
    },
    Section {
        page: Page::Developer,
        title: "Developer",
        settings: &[
            switch("developer.mode.enabled", "Developer mode")
                .words("debug")
                .feature("developer-developer-mode"),
            choices(
                "developer.experimental.terminal_anchor",
                "Text starts at",
                &[choice("top", "The top"), choice("bottom", "The bottom")],
            )
            .words("anchor pin")
            .feature("experimental-features-terminal-anchoring"),
            switch(
                "developer.experimental.new_quick_switcher",
                "One list for everything",
            )
            .words("switcher goto")
            .feature("experimental-features-new-quick-switcher")
            .later(2),
            switch(
                "developer.experimental.microphone",
                "Microphone of other devices",
            )
            .words("audio speaker phone")
            .feature("experimental-features-rex-microphone")
            .later(3),
        ],
        more: None,
    },
];
