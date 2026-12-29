//! Interface.

use super::setting;
use super::{Control, Page, Section, choices, field, number, range, switch};
use crate::settings::{
    AnimationStyle, BarButton, ColorScheme, ConfirmClose, Density, InterfaceStyle, MinimizedCorner,
    MostFrames, PaneButton, ShownWhen, SidebarSwipe, ToolbarPlacement,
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
        more: None,
    },
    Section {
        page: Page::Interface,
        title: "Toolbar",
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
                ShownWhen::CHOICES,
            )
            .about("On hover, they come when the pointer reaches the edge of the window.")
            .words("toolbar hide auto reveal")
            .feature("toolbar-toolbar-behavior")
            .ready(field!(toolbar_shown)),
            setting(
                "interface.toolbar.hidden_buttons",
                "Buttons",
                Control::Buttons(BarButton::CHOICES),
            )
            .about("A right click on a button hides it too.")
            .words("toolbar hide show customize view activity palette new tab")
            .ready(field!(hidden_bar_buttons)),
            switch("interface.toolbar.back_forward", "Back and forward buttons")
                .about("They go to the panes you were in.")
                .words("toolbar navigate history")
                .ready(field!(back_forward_buttons)),
        ],
        more: Some(Page::Tabs),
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
            choices(
                "interface.panes.headers",
                "Show the pane headers",
                ShownWhen::CHOICES,
            )
            .words("title hide reveal")
            .feature("panes-pane-header-behavior")
            .ready(field!(pane_headers)),
            setting(
                "interface.panes.hidden_buttons",
                "Buttons of the header",
                Control::Buttons(PaneButton::CHOICES),
            )
            .words("hide show customize view split float zoom close")
            .ready(field!(hidden_pane_buttons)),
        ],
        more: Some(Page::Panes),
    },
    Section {
        page: Page::Interface,
        title: "Floating windows",
        settings: &[choices(
            "interface.floating_windows.minimized_corner",
            "Minimized floating windows",
            MinimizedCorner::CHOICES,
        )
        .about("The corner of the tab where they line up. You can drag them there too.")
        .words("panes capsules minimize move corner")
        .feature("floating-windows-minimized-floating-windows")
        .checked("the changelog of the Mac app")
        .ready(field!(minimized_corner))],
        more: None,
    },
    Section {
        page: Page::Interface,
        title: "Window",
        settings: &[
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
                SidebarSwipe::CHOICES,
            )
            .about("Two fingers that go sideways over the panes show or hide it.")
            .words("touchpad gesture")
            .feature("window-use-a-gesture-to-toggle-the-sidebar")
            .checked("the docs")
            .ready(field!(sidebar_swipe))
            .only_if(|settings| settings.toolbar_placement.is_sidebar()),
        ],
        more: None,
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
                range(0., 600., 5., "s"),
            )
            .about("What was closed keeps running meanwhile. 0 closes for good.")
            .words("reopen restore limit")
            .feature("closing-time-limit")
            .ready(field!(undo_close_limit)),
        ],
        more: None,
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
            .about("Spread two fingers over a pane to zoom it, and bring them together to put it back.")
            .words("swipe trackpad pinch")
            .feature("keyboard-and-trackpad-use-trackpad-gestures")
            .checked("the changelog of the Mac app")
            .ready(field!(touchpad_gestures)),
        ],
        more: None,
    },
    Section {
        page: Page::Interface,
        title: "Animation",
        settings: &[
            choices(
                "interface.animation.style",
                "Animation style",
                AnimationStyle::CHOICES,
            )
            .about("How panes, tabs and lists move.")
            .words("motion speed spring reduce")
            .feature("animation-animation-style")
            .ready(field!(animation)),
            choices(
                "interface.rendering.most_frames",
                "Most frames per second",
                MostFrames::CHOICES,
            )
            .about("Fewer frames save power. A window without the keyboard draws 30 at most.")
            .words("max fps rendering refresh rate battery cpu limit")
            .ready(field!(most_frames)),
        ],
        more: None,
    },
];
