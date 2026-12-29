//! The themes that come with dinorex. Their authors and licenses are in
//! `assets/themes/CREDITS.md`.

use super::{ThemeFile, ghostty};

/// Names and files, in the order of the alphabet.
const FILES: [(&str, &str); 30] = [
    (
        "Ayu Dark",
        include_str!("../../assets/themes/ayu-dark.conf"),
    ),
    (
        "Ayu Light",
        include_str!("../../assets/themes/ayu-light.conf"),
    ),
    (
        "Ayu Mirage",
        include_str!("../../assets/themes/ayu-mirage.conf"),
    ),
    (
        "Catppuccin Frappé",
        include_str!("../../assets/themes/catppuccin-frappe.conf"),
    ),
    (
        "Catppuccin Latte",
        include_str!("../../assets/themes/catppuccin-latte.conf"),
    ),
    (
        "Catppuccin Macchiato",
        include_str!("../../assets/themes/catppuccin-macchiato.conf"),
    ),
    (
        "Catppuccin Mocha",
        include_str!("../../assets/themes/catppuccin-mocha.conf"),
    ),
    ("Dracula", include_str!("../../assets/themes/dracula.conf")),
    (
        "Everforest Dark",
        include_str!("../../assets/themes/everforest-dark.conf"),
    ),
    (
        "Everforest Light",
        include_str!("../../assets/themes/everforest-light.conf"),
    ),
    (
        "Flexoki Dark",
        include_str!("../../assets/themes/flexoki-dark.conf"),
    ),
    (
        "Flexoki Light",
        include_str!("../../assets/themes/flexoki-light.conf"),
    ),
    (
        "Gruvbox Dark",
        include_str!("../../assets/themes/gruvbox-dark.conf"),
    ),
    (
        "Gruvbox Light",
        include_str!("../../assets/themes/gruvbox-light.conf"),
    ),
    (
        "Kanagawa Dragon",
        include_str!("../../assets/themes/kanagawa-dragon.conf"),
    ),
    (
        "Kanagawa Lotus",
        include_str!("../../assets/themes/kanagawa-lotus.conf"),
    ),
    (
        "Kanagawa Wave",
        include_str!("../../assets/themes/kanagawa-wave.conf"),
    ),
    (
        "Night Owl",
        include_str!("../../assets/themes/night-owl.conf"),
    ),
    ("Nord", include_str!("../../assets/themes/nord.conf")),
    (
        "One Dark",
        include_str!("../../assets/themes/one-dark.conf"),
    ),
    (
        "One Light",
        include_str!("../../assets/themes/one-light.conf"),
    ),
    (
        "Rosé Pine",
        include_str!("../../assets/themes/rose-pine.conf"),
    ),
    (
        "Rosé Pine Dawn",
        include_str!("../../assets/themes/rose-pine-dawn.conf"),
    ),
    (
        "Rosé Pine Moon",
        include_str!("../../assets/themes/rose-pine-moon.conf"),
    ),
    (
        "Solarized Dark",
        include_str!("../../assets/themes/solarized-dark.conf"),
    ),
    (
        "Solarized Light",
        include_str!("../../assets/themes/solarized-light.conf"),
    ),
    (
        "Tokyo Night",
        include_str!("../../assets/themes/tokyo-night.conf"),
    ),
    (
        "Tokyo Night Day",
        include_str!("../../assets/themes/tokyo-night-day.conf"),
    ),
    (
        "Tokyo Night Moon",
        include_str!("../../assets/themes/tokyo-night-moon.conf"),
    ),
    (
        "Tokyo Night Storm",
        include_str!("../../assets/themes/tokyo-night-storm.conf"),
    ),
];

pub fn all() -> Vec<ThemeFile> {
    let read = |(name, text): (&str, &str)| ghostty::parse(name, text);
    // A test reads them all.
    FILES
        .into_iter()
        .filter_map(|file| read(file).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_right() {
        assert_eq!(all().len(), FILES.len());
        assert!(all().is_sorted_by_key(|theme| theme.name.clone()));
        for theme in all() {
            assert!(theme.given.len() >= 16, "{}", theme.name);
        }
    }
}
