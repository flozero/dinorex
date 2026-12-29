//! The fonts of the system, for a list where those of terminals come first.

use gpui::{App, AppContext, Global, SharedString};
use std::collections::BTreeSet;
use std::process::Command;
use std::rc::Rc;

/// The global with the fonts, once [`load_fonts`] has read them.
#[derive(Clone, Default)]
pub struct Fonts {
    names: Rc<[SharedString]>,
}

impl Global for Fonts {}

impl Fonts {
    /// The ones where every letter has the same width first, then the others, by name.
    pub fn names(cx: &App) -> Rc<[SharedString]> {
        let fonts = cx.try_global::<Self>();
        fonts.map_or_else(Rc::default, |fonts| fonts.names.clone())
    }
}

/// Reads the fonts beside the interface. The names come in [`Fonts`].
pub fn load_fonts(cx: &mut App) {
    let all = cx.text_system().all_font_names();
    let sorted = cx.background_spawn(async move {
        // It takes a few milliseconds, where opening every font would take a second.
        let output = Command::new("fc-list")
            .args([":", "family", "spacing"])
            .output();
        // Without it, the list is only by name.
        let listed = output.map(|output| output.stdout).unwrap_or_default();
        sorted(all, &String::from_utf8_lossy(&listed))
    });
    cx.spawn(async move |cx| {
        let names = sorted.await;
        cx.update(|cx| {
            let names = names.into_iter().map(SharedString::from).collect();
            cx.set_global(Fonts { names });
        });
    })
    .detach();
}

/// `listed` has a line for each font: `Family,Other name:spacing=100`.
fn sorted(all: Vec<String>, listed: &str) -> Vec<String> {
    let mut fixed = BTreeSet::new();
    for line in listed.lines() {
        let (families, spacing) = line.split_once(":spacing=").unwrap_or((line, "0"));
        // 90 is for fonts with letters of one width and of two, 100 for one width only.
        if spacing
            .trim()
            .parse()
            .is_ok_and(|spacing: u32| spacing >= 90)
        {
            fixed.extend(families.split(',').map(|name| name.replace('\\', "")));
        }
    }
    let is_fixed = |name: &str| {
        // Some fonts do not say it.
        let says_mono = name.split(' ').any(|word| word == "Mono" || word == "Code");
        (fixed.contains(name) || says_mono) && !name.ends_with(" Propo")
    };
    let mut names: Vec<_> = all
        .into_iter()
        .filter(|name| !name.starts_with('.') && !name.ends_with("Emoji"))
        .collect();
    names.sort_by_cached_key(|name| (!is_fixed(name), name.to_lowercase()));
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_of_terminals_come_first() {
        let listed = "Hack\\-ish,Hack:spacing=100\nInter\nNerd Mono Propo:spacing=100\n";
        let all = [
            "Inter",
            "Hack-ish",
            "Arial",
            "Arial",
            ".hidden",
            "Noto Color Emoji",
            "Noto Sans Mono CJK",
            "Nerd Mono Propo",
        ];
        let names = sorted(all.map(str::to_owned).to_vec(), listed);
        let expected = [
            "Hack-ish",
            "Noto Sans Mono CJK",
            "Arial",
            "Inter",
            "Nerd Mono Propo",
        ];
        assert_eq!(names, expected);
    }
}
