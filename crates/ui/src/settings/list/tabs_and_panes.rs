//! The pages that Interface opens: Tabs and Panes.

use super::{
    Control, Field, Page, Section, choice, choices, field, number, range, setting, switch,
};
use crate::settings::{HighlightAnimation, HighlightColor, LastTab, PaddingColor, Stored};

const LAST_TAB: Field = Field::Ready {
    get: |settings| {
        let answer = match settings.close_empty_sessions {
            true => LastTab::CloseSession,
            false => LastTab::KeepSession,
        };
        answer.write()
    },
    set: |settings, value| match LastTab::read(value) {
        Some(answer) => {
            settings.close_empty_sessions = answer == LastTab::CloseSession;
            true
        }
        None => false,
    },
};

pub const SECTIONS: &[Section] = &[
    Section {
        page: Page::Tabs,
        title: "Tab icons",
        settings: &[
            number(
                "interface.tabs.count",
                "Icons on a tab",
                range(0., 5., 1., ""),
            )
            .about("The most icons of panes that a tab shows. With 0, only its dot.")
            .words("program tiles count")
            .feature("tab-icons-show-tab-icons")
            .ready(field!(tab_icon_count)),
            choices(
                "interface.tabs.color",
                "Icons in color",
                &[
                    choice("always", "Always"),
                    choice("active_panes", "In the active pane"),
                    choice("active_tabs", "On the active tab"),
                    choice("never", "Never"),
                ],
            )
            .words("grey monochrome")
            .feature("tab-icons-use-color-for-tab-icons"),
            choices(
                "interface.tabs.shell_icon_theme",
                "Color of the shell icon",
                &[
                    choice("default", "Its own"),
                    choice("theme", "Theme"),
                    choice("theme_accent", "Accent"),
                ],
            )
            .feature("tab-icons-shell-icon-theme"),
        ],
        more: None,
    },
    Section {
        page: Page::Tabs,
        title: "Closing tabs",
        settings: &[choices(
            "interface.tab_closing.last_tab",
            "Closing the last tab",
            LastTab::CHOICES,
        )
        .words("session empty")
        .feature("closing-tabs-closing-last-tab")
        .ready(LAST_TAB)],
        more: None,
    },
    Section {
        page: Page::Tabs,
        title: "Tab behavior",
        settings: &[switch("interface.tab_behavior.fill", "Tabs fill the bar")
            .about("Tabs share the whole width instead of keeping a usual one.")
            .words("wide stretch width")
            .feature("tab-behavior-tabs-fill-available-space")
            .ready(field!(tabs_fill_space))],
        more: None,
    },
    Section {
        page: Page::Panes,
        title: "Padding",
        settings: &[
            number(
                "interface.pane_padding.horizontal",
                "Left and right",
                range(0., 60., 1., "pt"),
            )
            .words("padding margin space x horizontal")
            .feature("padding-padding-x")
            .ready(field!(terminal_padding_x)),
            number(
                "interface.pane_padding.vertical",
                "Above and below",
                range(0., 60., 1., "pt"),
            )
            .about("The header of a pane already leaves space above.")
            .words("padding margin space y vertical top bottom")
            .feature("padding-padding-y")
            .checked("the changelog of the Mac app, preview 26")
            .ready(field!(terminal_padding_y)),
            choices(
                "interface.pane_padding.color",
                "Fill with the colors of programs",
                PaddingColor::CHOICES,
            )
            .about("Automatic: when a program paints the whole terminal, as an editor does.")
            .words("padding background full screen extend")
            .feature("padding-fill-with-program-colors")
            .ready(field!(padding_color)),
            switch(
                "interface.pane_padding.program_background",
                "Fill the pane header too",
            )
            .words("padding title program background")
            .feature("padding-include-pane-header")
            .checked("the changelog of the Windows app")
            .ready(field!(program_color_in_header))
            .only_if(|settings| settings.padding_color != PaddingColor::Off),
        ],
        more: None,
    },
    Section {
        page: Page::Panes,
        title: "Active pane",
        settings: &[
            switch(
                "interface.active_panes.active_border",
                "Highlight the active pane",
            )
            .words("border edge outline focus")
            .feature("active-pane-highlight-active-pane-edges")
            .ready(field!(pane_highlight)),
            setting(
                "interface.active_panes.active_border_color",
                "Highlight color",
                Control::Colors(HighlightColor::CHOICES),
            )
            .words("border edge red blue green yellow cyan magenta accent")
            .feature("active-pane-highlight-color")
            .ready(field!(pane_highlight_color))
            .only_if(|settings| settings.pane_highlight),
            setting(
                "interface.active_panes.active_border_opacity",
                "Highlight opacity",
                Control::Share,
            )
            .words("border edge strength")
            .feature("active-pane-highlight-opacity")
            .ready(field!(pane_highlight_opacity))
            .only_if(|settings| settings.pane_highlight),
            choices(
                "interface.active_panes.active_border_animation",
                "Highlight animation",
                HighlightAnimation::CHOICES,
            )
            .about("What it does when another pane becomes active.")
            .words("border edge move fade")
            .feature("active-pane-animate-active-pane-highlight")
            .ready(field!(pane_highlight_animation))
            .only_if(|settings| settings.pane_highlight),
        ],
        more: None,
    },
    Section {
        page: Page::Panes,
        title: "Inactive panes",
        settings: &[
            setting(
                "interface.inactive_panes.content_opacity",
                "Content opacity",
                Control::Share,
            )
            .words("dim fade text unfocused")
            .feature("inactive-panes-content-opacity")
            .checked("the changelog of the Mac app")
            .ready(field!(inactive_content_opacity)),
            setting(
                "interface.inactive_panes.surface_opacity",
                "Background opacity",
                Control::Share,
            )
            .words("dim fade surface unfocused")
            .feature("inactive-panes-surface-opacity")
            .checked("the changelog of the Mac app")
            .ready(field!(inactive_surface_opacity)),
        ],
        more: None,
    },
    Section {
        page: Page::Panes,
        title: "Splits and focus",
        settings: &[
            switch("interface.splits_focus.autobalance", "Balance the panes")
                .about("Panes share the space evenly when one opens or closes.")
                .words("splits equal resize even")
                .feature("splits-focus-autobalance-splits")
                .checked("the changelog of the Mac app")
                .ready(field!(autobalance_splits)),
            switch(
                "interface.splits_focus.focus_follows_mouse",
                "Focus follows the pointer",
            )
            .words("mouse hover sloppy")
            .feature("splits-focus-focus-follows-mouse")
            .checked("the changelog of the Mac app")
            .ready(field!(focus_follows_mouse)),
        ],
        more: None,
    },
];
