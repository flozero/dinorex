//! Themes.

use super::{Control, Page, Section, field, setting, switch};

pub const SECTIONS: &[Section] = &[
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
        more: None,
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
        more: None,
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
        more: None,
    },
];
