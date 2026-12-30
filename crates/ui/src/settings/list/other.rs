//! The other pages. Most of them come later.

use super::{Control, Field, Page, Section, choices, field, setting, switch};
use crate::settings::{
    ActivityGrouping, Density, NoticePosition, QuickEdge, QuickScreen, ShownWhen, Sound, SshAgent,
    Stored,
};

pub const SECTIONS: &[Section] = &[
    Section {
        page: Page::Server,
        title: "Updates",
        settings: &[switch(
            "server.restart_when_idle",
            "Restart an idle server after an update",
        )
        .about("When dinorex opens, and only if the server has no session and no other client.")
        .words("newer version automatic")
        .checked("the changelog of the Mac app")
        .ready(field!(restarts_idle_server))],
        more: None,
    },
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
                .ready(field!(open_at_login)),
            switch("interface.launch.show_window", "Show a window at login")
                .about("Without it, dinorex waits for the Quick Terminal or for the launcher.")
                .words("startup launch hidden background")
                .feature("startup-show-a-window-when-rex-opens")
                .ready(field!(window_at_login))
                .only_if(|settings| settings.open_at_login),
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
                "Move blocked tabs",
            )
            .about("When a program needs you, its icon jumps and its message scrolls.")
            .words("animate bounce attention")
            .feature("program-activity-animate-blocked-tabs")
            .ready(field!(scroll_blocked_message)),
            switch("notifications.activity.tab_activity", "Show it on tabs")
                .about("Without it, there is no list of the activity either.")
                .words("dots progress badge")
                .feature("program-activity-show-activity-in-tabs")
                .checked("the changelog of the Mac app")
                .ready(field!(tab_activity)),
            choices(
                "notifications.activity.grouping",
                "Order of the list",
                ActivityGrouping::CHOICES,
            )
            .words("activity priority session group sort")
            .ready(field!(activity_grouping)),
            switch(
                "notifications.activity.idle_in_activity",
                "Keep idle programs in the list",
            )
            .words("filter activity")
            .feature("program-activity-include-idle-processes-in-activity")
            .checked("the changelog of the Mac app")
            .ready(field!(idle_in_activity)),
            switch(
                "notifications.activity.system_notifications",
                "Desktop notifications",
            )
            .about("What programs do while you use another app.")
            .words("system alert")
            .feature("program-activity-show-system-notifications")
            .ready(field!(system_notifications)),
            switch("notifications.activity.dock_badge", "Count on the icon")
                .words("badge dock")
                .feature("program-activity-badge-dock-icon")
                .checked("the changelog of the Windows app")
                .later(5),
            switch("notifications.activity.sounds", "Sounds")
                .words("play audio")
                .feature("program-activity-play-sounds")
                .ready(field!(sounds)),
            setting(
                "notifications.activity.sound_volume",
                "Volume",
                Control::Share,
            )
            .words("sound loud")
            .feature("program-activity-sound-volume")
            .ready(field!(sound_volume)),
            switch(
                "notifications.macos.terminal_notifications",
                "Notifications of programs",
            )
            .about("Programs can ask for one themselves.")
            .words("osc 9 777")
            .feature("system-notifications-terminal-notifications")
            .ready(field!(program_notifications)),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "When a program waits for you",
        settings: &[
            switch(
                "notifications.activity.status_blocked",
                "Show programs that wait",
            )
            .words("status blocked")
            .feature("program-activity-blocked")
            .checked("the changelog of the Mac app")
            .ready(field!(when_blocked.shown)),
            switch(
                "notifications.activity.status_blocked.notifications",
                "Notify when a program waits",
            )
            .words("status blocked desktop")
            .ready(field!(when_blocked.notifies)),
            choices(
                "notifications.activity.status_blocked.sound",
                "Sound when a program waits",
                Sound::CHOICES,
            )
            .words("status blocked play")
            .ready(field!(when_blocked.sound)),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "When a program fails",
        settings: &[
            switch(
                "notifications.activity.status_error",
                "Show programs that failed",
            )
            .words("status error")
            .feature("program-activity-error")
            .checked("the changelog of the Mac app")
            .ready(field!(when_failed.shown)),
            switch(
                "notifications.activity.status_error.notifications",
                "Notify when a program fails",
            )
            .words("status error desktop")
            .ready(field!(when_failed.notifies)),
            choices(
                "notifications.activity.status_error.sound",
                "Sound when a program fails",
                Sound::CHOICES,
            )
            .words("status error play")
            .ready(field!(when_failed.sound)),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "When a program finishes",
        settings: &[
            switch(
                "notifications.activity.status_done",
                "Show programs that finished",
            )
            .words("status done")
            .feature("program-activity-done")
            .checked("the changelog of the Mac app")
            .ready(field!(when_done.shown)),
            switch(
                "notifications.activity.status_done.notifications",
                "Notify when a program finishes",
            )
            .words("status done desktop")
            .ready(field!(when_done.notifies)),
            choices(
                "notifications.activity.status_done.sound",
                "Sound when a program finishes",
                Sound::CHOICES,
            )
            .words("status done play")
            .ready(field!(when_done.sound)),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "When a program works",
        settings: &[
            switch(
                "notifications.activity.status_working",
                "Show programs that work",
            )
            .words("status working")
            .feature("program-activity-working")
            .checked("the changelog of the Mac app")
            .ready(field!(when_working.shown)),
            switch(
                "notifications.activity.status_working.notifications",
                "Notify when a program works",
            )
            .words("status working desktop")
            .ready(field!(when_working.notifies)),
            choices(
                "notifications.activity.status_working.sound",
                "Sound when a program works",
                Sound::CHOICES,
            )
            .words("status working play")
            .ready(field!(when_working.sound)),
        ],
        more: None,
    },
    Section {
        page: Page::Notifications,
        title: "Tailscale",
        settings: &[
            switch(
                "notifications.tailscale.approval",
                "A device waits for approval",
            )
            .words("tailscale")
            .feature("system-notifications-tailscale-device-approval")
            .ready(field!(tells_tailscale_approval)),
            switch("notifications.tailscale.failures", "Tailscale fails")
                .feature("system-notifications-tailscale-failures")
                .ready(field!(tells_tailscale_failures)),
            switch("notifications.tailscale.sign_in", "Tailscale needs a login")
                .feature("system-notifications-tailscale-sign-in")
                .ready(field!(tells_tailscale_sign_in)),
        ],
        more: None,
    },
    Section {
        page: Page::RemoteHosts,
        title: "SSH",
        settings: &[
            choices("remote_hosts.ssh.agent", "SSH agent", SshAgent::CHOICES)
                .about("What holds the keys that open your hosts.")
                .words("keys")
                .feature("ssh-ssh-agent")
                .ready(field!(ssh_agent)),
            setting(
                "remote_hosts.ssh.custom_path",
                "Socket of the agent",
                Control::Text,
            )
            .about("For another agent: the path that it gives in SSH_AUTH_SOCK.")
            .words("ssh agent path")
            .feature("ssh-ssh-agent-socket")
            .ready(field!(ssh_agent_socket))
            .only_if(|settings| settings.ssh_agent == SshAgent::Custom),
        ],
        more: None,
    },
    Section {
        page: Page::QuickTerminal,
        title: "Quick terminal",
        settings: &[
            setting("quick_terminal.host", "Host", Control::Host)
                .about("The computer that its session is on.")
                .words("remote server")
                .feature("quick-terminal-host")
                .ready(field!(quick_terminal_host)),
            choices("quick_terminal.position", "Pin to", QuickEdge::CHOICES)
                .about("The edge of the screen that it comes from.")
                .words("position edge side")
                .feature("quick-terminal-window-pin-to")
                .ready(field!(quick_terminal.edge)),
            setting("quick_terminal.width", "Width", Control::Share)
                .about("Of the screen, without its bars.")
                .words("size percent")
                .feature("quick-terminal-window-width")
                .ready(field!(quick_terminal.width)),
            setting("quick_terminal.height", "Height", Control::Share)
                .about("Of the screen, without its bars.")
                .words("size percent")
                .feature("quick-terminal-window-height")
                .ready(field!(quick_terminal.height)),
            choices("quick_terminal.screen", "Screen", QuickScreen::CHOICES)
                .words("monitor display open on")
                .feature("quick-terminal-window-open-on")
                .ready(field!(quick_terminal.screen)),
            switch(
                "quick_terminal.close_unfocused",
                "Hide it when another window is used",
            )
            .words("close focus lost")
            .feature("quick-terminal-close-when-focus-is-lost")
            .ready(field!(quick_terminal.close_unfocused)),
            choices(
                "quick_terminal.toolbar",
                "Show the tabs",
                ShownWhen::CHOICES,
            )
            .about("When it has more than one.")
            .words("toolbar bar hover")
            .feature("quick-terminal-window-toolbar")
            .ready(Field::Ready {
                get: |settings| settings.quick_terminal.toolbar.write(),
                set: |settings, value| {
                    // It was a switch before.
                    let before = value.as_bool().map(|is_shown| match is_shown {
                        true => ShownWhen::Always,
                        false => ShownWhen::Hidden,
                    });
                    let wanted = before.or_else(|| ShownWhen::read(value));
                    let Some(wanted) = wanted else {
                        return false;
                    };
                    settings.quick_terminal.toolbar = wanted;
                    true
                },
            }),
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
            setting(
                "quick_terminal.transparency",
                "Transparency",
                Control::Share,
            )
            .feature("quick-terminal-window-transparency")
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
            switch(
                "developer.experimental.new_quick_switcher",
                "One list for everything",
            )
            .about("Changing the session and Activity open Go to Anything.")
            .words("switcher goto")
            .feature("experimental-features-new-quick-switcher")
            .checked("the changelog of the Mac app")
            .ready(field!(one_switcher)),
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
    Section {
        page: Page::Developer,
        title: "Web clients",
        settings: &[setting(
            "developer.web_origins",
            "Allowed web origins",
            Control::Origins,
        )
        .about("A page of these sites can control the terminals of this computer.")
        .words("websocket cors browser allowlist domain security site")
        .feature("web-client-origins-allowed-origins")
        .checked("the changelog of the Mac app: it is empty")
        .ready(field!(web_origins))],
        more: None,
    },
];
