//! Interface and Themes.

use super::{Choice, setting};
use super::{Control, Field, Page, Section, choice, choices, field, number, range, switch};
use crate::settings::{
    AnimationStyle, ColorScheme, ConfirmClose, Density, HighlightAnimation, InterfaceStyle,
    LastTab, Stored, ToolbarPlacement,
};

const SHOWN: &[Choice] = &[
    choice("always_show", "Always"),
    choice("on_hover", "Under the pointer"),
    choice("hidden", "Never"),
];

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
        page: Page::Interface,
        title: "Appearance",
        settings: &[
            choices(
                "interface.appearance.scheme",
                "Color scheme",
                ColorScheme::CHOICES,
            )
            .words("light dark mode night day system")
            .feature("appearance-color-scheme")
            .checked("the docs: it follows the system")
            .ready(field!(color_scheme)),
            choices(
                "interface.appearance.style",
                "Interface style",
                InterfaceStyle::CHOICES,
            )
            .about("Edges that catch the light, or flat ones.")
            .words("flat border look")
            .feature("appearance-interface-style")
            .ready(field!(interface_style)),
            switch("interface.appearance.tint", "Tint with theme")
                .about("The window takes the colors of the theme instead of greys.")
                .words("color grey neutral background")
                .feature("appearance-tint-with-theme")
                .ready(field!(tint_with_theme)),
            setting(
                "interface.appearance.transparency",
                "Window transparency",
                Control::Share,
            )
            .about("Shows what is behind the window. The compositor can blur it.")
            .words("opacity translucent see through blur glass")
            .feature("override-window-appearance-window-transparency")
            .ready(field!(window_transparency)),
            switch("interface.appearance.highlights", "Highlights")
                .about("Edges shine as if a light moved over them.")
                .words("light shine effect")
                .feature("appearance-effects-specular-highlights"),
        ],
    },
    Section {
        page: Page::Interface,
        title: "Animation",
        settings: &[choices(
            "interface.animation.style",
            "Animation style",
            AnimationStyle::CHOICES,
        )
        .about("How panes, tabs and lists move.")
        .words("motion speed spring reduce")
        .feature("animation-animation-style")
        .ready(field!(animation))],
    },
    Section {
        page: Page::Interface,
        title: "Tabs",
        settings: &[
            choices(
                "interface.toolbar.layout",
                "Tabs placement",
                ToolbarPlacement::CHOICES,
            )
            .about("In a bar above or below the panes, or in a sidebar.")
            .words("toolbar layout sidebar vertical horizontal top bottom position")
            .feature("toolbar-toolbar-layout")
            .ready(field!(toolbar_placement)),
            choices(
                "interface.toolbar.auto_hide_toolbar",
                "Show the tabs",
                SHOWN,
            )
            .words("toolbar hide auto")
            .feature("toolbar-toolbar-behavior"),
            switch("interface.tab_behavior.fill", "Tabs fill the bar")
                .about("Tabs share the whole width instead of keeping a usual one.")
                .words("wide stretch width")
                .feature("tab-behavior-tabs-fill-available-space")
                .ready(field!(tabs_fill_space)),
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
            number(
                "interface.window.sidebar_text_size",
                "Sidebar text size",
                range(13., 15., 1., "pt"),
            )
            .words("font sessions larger")
            .feature("window-sidebar-text-size")
            .checked("the docs: from 13 to 15")
            .ready(field!(sidebar_text_size)),
            choices(
                "interface.window.sidebar_swipe",
                "Swipe for the sidebar",
                &[
                    choice("swipe", "Swipe"),
                    choice("option_swipe", "Alt and swipe"),
                    choice("off", "Off"),
                ],
            )
            .words("touchpad gesture")
            .feature("window-use-a-gesture-to-toggle-the-sidebar"),
        ],
    },
    Section {
        page: Page::Interface,
        title: "Closing",
        settings: &[
            choices(
                "interface.undo_close.confirm",
                "Ask before closing",
                ConfirmClose::CHOICES,
            )
            .about("Automatic asks when a program still works, waits or has just finished.")
            .words("confirm question quit warn")
            .feature("closing-confirm-before-closing")
            .checked("the changelog of the Mac app")
            .ready(field!(confirm_close)),
            number(
                "interface.undo_close.time_limit",
                "Time to undo a close",
                range(0., 300., 5., "s"),
            )
            .about("What was closed keeps running meanwhile. 0 closes for good.")
            .words("reopen restore limit")
            .feature("closing-time-limit")
            .ready(field!(undo_close_limit)),
            choices(
                "interface.tab_closing.last_tab",
                "Closing the last tab",
                LastTab::CHOICES,
            )
            .words("session empty")
            .feature("closing-tabs-closing-last-tab")
            .ready(LAST_TAB),
        ],
    },
    Section {
        page: Page::Interface,
        title: "Panes",
        settings: &[
            choices("interface.panes.density", "Pane style", Density::CHOICES)
                .about("Space around the panes, or panes that touch.")
                .words("density compact comfortable gap margin")
                .feature("panes-pane-style")
                .ready(field!(density)),
            choices("interface.panes.headers", "Show the pane headers", SHOWN)
                .words("title hide")
                .feature("panes-pane-header-behavior"),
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
    },
    Section {
        page: Page::Interface,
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
                &[
                    choice("off", "Never"),
                    choice("automatic", "Automatic"),
                    choice("always", "Always"),
                ],
            )
            .words("padding background full screen")
            .feature("padding-fill-with-program-colors"),
            switch(
                "interface.pane_padding.program_background",
                "Fill the pane header too",
            )
            .feature("padding-include-pane-header"),
        ],
    },
    Section {
        page: Page::Interface,
        title: "Active pane",
        settings: &[
            switch(
                "interface.active_panes.active_border",
                "Highlight the active pane",
            )
            .words("border edge outline focus")
            .feature("active-pane-highlight-active-pane-edges")
            .ready(field!(pane_highlight)),
            choices(
                "interface.active_panes.active_border_color",
                "Highlight color",
                &[
                    choice("accent", "Accent"),
                    choice("red", "Red"),
                    choice("blue", "Blue"),
                    choice("green", "Green"),
                    choice("yellow", "Yellow"),
                    choice("cyan", "Cyan"),
                    choice("magenta", "Magenta"),
                    choice("text", "Text"),
                ],
            )
            .words("border edge")
            .feature("active-pane-highlight-color"),
            setting(
                "interface.active_panes.active_border_opacity",
                "Highlight opacity",
                Control::Share,
            )
            .words("border edge strength")
            .feature("active-pane-highlight-opacity")
            .ready(field!(pane_highlight_opacity)),
            choices(
                "interface.active_panes.active_border_animation",
                "Highlight animation",
                HighlightAnimation::CHOICES,
            )
            .about("What it does when another pane becomes active.")
            .words("border edge move fade")
            .feature("active-pane-animate-active-pane-highlight")
            .ready(field!(pane_highlight_animation)),
        ],
    },
    Section {
        page: Page::Interface,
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
    },
    Section {
        page: Page::Interface,
        title: "Keyboard and touchpad",
        settings: &[
            switch(
                "interface.keyboard_trackpad.vim_motions",
                "Ctrl+J and Ctrl+K in lists",
            )
            .about("They move in the lists that have a search field.")
            .words("vim keyboard palette motions")
            .feature("keyboard-and-trackpad-vim-motions-in-list-search-fields")
            .checked("the changelog of the Windows app")
            .ready(field!(vim_motions_in_lists)),
            switch(
                "interface.keyboard_trackpad.use_gestures",
                "Touchpad gestures",
            )
            .words("swipe trackpad")
            .feature("keyboard-and-trackpad-use-trackpad-gestures"),
        ],
    },
    Section {
        page: Page::Themes,
        title: "Light",
        settings: &[
            setting(
                "themes.light.palette",
                "Light theme",
                Control::Theme { dark: false },
            )
            .words("colors palette day")
            .feature("light-mode-light-theme")
            .ready(field!(light_theme)),
            switch("themes.light.extended_palette", "All colors from the theme")
                .about("Programs that ask for one of 256 colors get one that suits the theme.")
                .words("extended palette 256 xterm")
                .feature("light-mode-use-extended-theme-palette")
                .checked("the changelog of the Windows app")
                .ready(field!(light_extended_palette)),
        ],
    },
    Section {
        page: Page::Themes,
        title: "Dark",
        settings: &[
            setting(
                "themes.dark.palette",
                "Dark theme",
                Control::Theme { dark: true },
            )
            .words("colors palette night")
            .feature("dark-mode-dark-theme")
            .ready(field!(dark_theme)),
            switch("themes.dark.extended_palette", "All colors from the theme")
                .about("Programs that ask for one of 256 colors get one that suits the theme.")
                .words("extended palette 256 xterm")
                .feature("dark-mode-use-extended-theme-palette")
                .checked("the changelog of the Windows app")
                .ready(field!(dark_extended_palette)),
        ],
    },
    Section {
        page: Page::Themes,
        title: "System",
        settings: &[
            switch("themes.system.omarchy", "Follow the theme of Omarchy")
                .about("It takes the place of the light and dark themes while it is on.")
                .words("system desktop colors sync")
                .ready(field!(follow_omarchy)),
        ],
    },
];
