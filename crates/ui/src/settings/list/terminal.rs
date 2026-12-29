//! Terminal.

use super::{Control, Page, Section, choice, choices, field, number, range, setting, switch};
use crate::settings::{Access, BoldBright, CursorBlink, CursorStyle, FontStyles, SelectionColor};

pub const SECTIONS: &[Section] = &[
    Section {
        page: Page::Terminal,
        title: "Text",
        settings: &[
            setting("terminal.typography.font", "Font", Control::Font)
                .words("typeface family monospace")
                .feature("typography-terminal-font")
                .ready(field!(terminal_font)),
            number(
                "terminal.typography.size",
                "Size",
                range(1., 255., 1., "pt"),
            )
            .words("font larger smaller zoom")
            .feature("typography-font-size")
            .ready(field!(terminal_font_size)),
            number(
                "terminal.typography.weight",
                "Weight",
                range(100., 900., 100., ""),
            )
            .about("Takes the nearest one that the font has.")
            .words("font thin light medium bold thickness")
            .feature("typography-font-weight")
            .only_if(|settings| settings.terminal_font_style.is_empty())
            .ready(field!(terminal_font_weight)),
            setting("terminal.typography.style", "Style", Control::FontStyle)
                .about("A face of the font, instead of a weight.")
                .words("font face light book medium italic variant")
                .feature("typography-font-style")
                .ready(field!(terminal_font_style)),
            number(
                "terminal.typography.line_height",
                "Space between lines",
                range(-0.2, 1., 0.05, "%"),
            )
            .words("line height leading spacing")
            .feature("typography-line-height")
            .ready(field!(terminal_line_spacing)),
        ],
        more: Some(Page::Fonts),
    },
    Section {
        page: Page::Terminal,
        title: "Colors",
        settings: &[
            switch("terminal.colors.contrast", "Improve the contrast of text")
                .about("Text too close to its background becomes lighter or darker.")
                .words("readable legible accessibility minimum")
                .feature("colors-improve-text-contrast")
                .checked("the changelog of the Mac app")
                .ready(field!(improve_contrast)),
            switch("terminal.colors.palette", "Only the colors of the theme")
                .about("Text of another color takes the nearest one of the theme.")
                .words("force palette rgb truecolor")
                .feature("colors-force-theme-palette-for-text")
                .ready(field!(force_theme_palette)),
            choices(
                "terminal.colors.bold_bright",
                "Bright colors for bold text",
                BoldBright::CHOICES,
            )
            .words("ansi")
            .feature("colors-bold-text-uses-bright-colors")
            .ready(field!(bold_bright)),
            switch("terminal.colors.display_p3", "Wide colors")
                .words("display p3 gamut")
                .feature("colors-use-display-p3-color-space"),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Cursor",
        settings: &[
            choices(
                "terminal.cursor.style",
                "Cursor style",
                CursorStyle::CHOICES,
            )
            .words("shape caret beam line")
            .feature("cursor-cursor-style")
            .ready(field!(cursor_style)),
            switch("terminal.cursor.force", "Keep this style")
                .about("Programs cannot change the shape of the cursor.")
                .words("force shape")
                .feature("cursor-force-style")
                .ready(field!(force_cursor_style)),
            choices("terminal.cursor.blink", "Blinking", CursorBlink::CHOICES)
                .words("cursor blink speed")
                .feature("cursor-blink-speed")
                .ready(field!(cursor_blink)),
            number(
                "terminal.cursor.interval",
                "Time between blinks",
                range(0.1, 2., 0.05, "s"),
            )
            .about("For the custom speed.")
            .words("cursor blink interval")
            .feature("cursor-blink-interval")
            .ready(field!(cursor_blink_interval))
            .only_if(|settings| settings.cursor_blink == CursorBlink::Custom),
            number(
                "terminal.cursor.thickness",
                "Thickness",
                range(0.5, 3., 0.5, "pt"),
            )
            .about("Of the bar, of the underline and of the frame.")
            .words("cursor width stroke")
            .feature("cursor-adjust-thickness")
            .checked("the docs, and the changelog of the Windows app")
            .ready(field!(cursor_thickness)),
            switch("terminal.cursor.rounded", "Round corners")
                .words("cursor radius")
                .feature("cursor-rounded-corners")
                .ready(field!(cursor_rounded)),
            switch("terminal.cursor.smooth", "Smooth movement")
                .words("cursor glide animation")
                .feature("cursor-smooth-movement")
                .ready(field!(cursor_smooth)),
            switch("terminal.cursor.shaders", "Cursor trail")
                .words("shader effect")
                .feature("cursor-cursor-shaders"),
            choices(
                "terminal.cursor.shader",
                "Effect of the trail",
                &[
                    choice("warp", "Warp"),
                    choice("sweep", "Sweep"),
                    choice("comet", "Comet"),
                    choice("blaze", "Blaze"),
                    choice("blaze_tapered", "Thin blaze"),
                    choice("blaze_no_trail", "Blaze without a trail"),
                    choice("rainbow", "Rainbow"),
                    choice("gradient", "Gradient"),
                    choice("frozen", "Frozen"),
                ],
            )
            .words("cursor shader")
            .feature("cursor-cursor-shader"),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Keyboard",
        settings: &[switch(
            "terminal.keyboard.sequence_hints",
            "Hints for sequences of keys",
        )
        .words("keyboard shortcuts which key")
        .feature("keyboard-show-key-sequence-hints")
        .ready(field!(sequence_hints))],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Scrolling",
        settings: &[
            switch("terminal.scrolling.smooth", "Smooth scrolling")
                .about("The wheel glides instead of jumping by whole lines.")
                .words("scroll pixels wheel")
                .feature("scrolling-smooth-scrolling")
                .checked("the changelog of the Mac app, preview 22")
                .ready(field!(smooth_scrolling)),
            switch(
                "terminal.scrolling.wheel_font_size",
                "Ctrl and the wheel change the text size",
            )
            .words("zoom font size control scroll")
            .checked("the changelog of the Windows app")
            .ready(field!(wheel_font_size)),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Resizing",
        settings: &[switch("terminal.resizing.smooth", "Smooth resizing")
            .words("reflow resize")
            .feature("resizing-smooth-terminal-resizing")
            .checked("the changelog of the Mac app, preview 25")],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Selection",
        settings: &[
            switch("terminal.selection.copy_on_select", "Copy what is selected")
                .about("Without a shortcut, to the same clipboard. A middle click always works.")
                .words("clipboard automatic")
                .feature("selection-copy-on-selection")
                .checked("the changelog of the Mac app")
                .ready(field!(copy_on_selection)),
            switch(
                "terminal.selection.play_animation_on_copy",
                "Flash what is copied",
            )
            .words("animation clipboard shine")
            .feature("selection-play-animation-on-copy")
            .checked("the changelog of the Mac app")
            .ready(field!(copy_animation)),
            choices(
                "terminal.selection.foreground",
                "Selected text",
                SelectionColor::CHOICES,
            )
            .words("selection color foreground")
            .feature("selection-selection-foreground")
            .ready(field!(selection_foreground)),
            choices(
                "terminal.selection.background",
                "Selection background",
                SelectionColor::CHOICES,
            )
            .words("color highlight")
            .feature("selection-selection-background")
            .ready(field!(selection_background)),
            switch("terminal.selection.corners", "Round corners")
                .words("selection radius")
                .feature("selection-rounded-corners")
                .ready(field!(selection_rounded)),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Permissions",
        settings: &[
            choices(
                "terminal.links.custom_schemes",
                "Links that open apps",
                Access::CHOICES,
            )
            .about("Such as ssh:// links. Web pages always open in the browser.")
            .words("url scheme permission vscode launch")
            .feature("permissions-links-that-open-apps")
            .checked("the changelog of the Mac app: it asks")
            .ready(field!(app_links)),
            setting("terminal.links.trusted", "Trusted links", Control::Words)
                .about("They open without a question.")
                .words("url scheme permission always open apps")
                .feature("permissions-trusted-links")
                .only_if(|settings| {
                    settings.app_links == Access::Ask && !settings.trusted_links.is_empty()
                })
                .ready(field!(trusted_links)),
            choices(
                "terminal.clipboard.read",
                "Programs read the clipboard",
                Access::CHOICES,
            )
            .about("Only a program of the pane in use can.")
            .words("osc 52 paste permission")
            .feature("permissions-clipboard-read-access")
            .ready(field!(clipboard_access)),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Path browser",
        settings: &[
            switch("terminal.path_browser.recent_paths", "Recent paths first")
                .words("insert path folder")
                .feature("integrated-path-browser-show-recently-used-paths")
                .ready(field!(recent_paths)),
        ],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Titles",
        settings: &[switch(
            "terminal.titles.prefer_generated",
            "Name tabs after programs",
        )
        .words("title generated")
        .feature("titles-prefer-generated-titles")],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "New sessions",
        settings: &[setting(
            "terminal.new_sessions.default_folder",
            "Folder of new sessions",
            Control::Folder,
        )
        .words("directory path start")
        .about("Without one, your home folder.")
        .feature("new-sessions-default-folder")
        .ready(field!(new_session_folder))],
        more: None,
    },
    Section {
        page: Page::Terminal,
        title: "Shell",
        settings: &[setting(
            "terminal.shell.command",
            "Command of new terminals",
            Control::Shell,
        )
        .words("shell bash zsh fish startup")
        .about("Runs instead of your shell, such as fish or tmux attach.")
        .feature("shell-startup-command")
        .ready(field!(shell_command))],
        more: None,
    },
    Section {
        page: Page::Fonts,
        title: "More about fonts",
        settings: &[
            number(
                "terminal.advanced_fonts.character_spacing",
                "Space between characters",
                range(-0.2, 0.5, 0.05, "%"),
            )
            .words("letter spacing width tracking")
            .feature("advanced-font-settings-character-spacing")
            .ready(field!(terminal_letter_spacing)),
            switch("terminal.advanced_fonts.ligatures", "Ligatures")
                .about("Draws -> and != as one symbol, if the font has it.")
                .words("arrows symbols calt")
                .feature("advanced-font-settings-ligatures")
                .ready(field!(terminal_ligatures)),
            setting(
                "terminal.advanced_fonts.features",
                "Font features",
                Control::Text,
            )
            .about("OpenType features, such as ss01, cv02 = 3, -calt.")
            .words("opentype stylistic set zero slashed variant")
            .ready(field!(terminal_font_features)),
            choices(
                "terminal.advanced_fonts.bold_italic",
                "Bold and italic text",
                FontStyles::CHOICES,
            )
            .words("render styles")
            .feature("advanced-font-settings-render-bold-and-italic")
            .ready(field!(terminal_font_styles)),
            setting(
                "terminal.advanced_fonts.bold_font",
                "Bold font",
                Control::Font,
            )
            .about("Without one, the bold of the font.")
            .words("face family")
            .feature("advanced-font-settings-bold-face")
            .ready(field!(terminal_bold_font)),
            setting(
                "terminal.advanced_fonts.italic_font",
                "Italic font",
                Control::Font,
            )
            .about("Without one, the italic of the font.")
            .words("face family cursive")
            .feature("advanced-font-settings-italic-face")
            .ready(field!(terminal_italic_font)),
            setting(
                "terminal.advanced_fonts.bold_italic_font",
                "Bold italic font",
                Control::Font,
            )
            .about("Without one, the bold italic of the font.")
            .words("face family")
            .feature("advanced-font-settings-bold-italic-face")
            .ready(field!(terminal_bold_italic_font)),
            switch(
                "terminal.advanced_fonts.synthesize",
                "Make up missing styles",
            )
            .words("force faux bold italic")
            .feature("advanced-font-settings-force-bold-and-italic-styles")
            .checked("the changelog of the Mac app")
            .ready(field!(terminal_made_up_styles)),
            setting(
                "terminal.advanced_fonts.fallback_fonts",
                "Other fonts",
                Control::Fonts,
            )
            .about("For what the font does not have, the first ones first.")
            .words("fallback missing characters symbols emoji")
            .feature("advanced-font-settings-fallback-fonts")
            .ready(field!(terminal_fallback_fonts)),
        ],
        more: None,
    },
];
