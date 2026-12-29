//! Themes of iTerm2: `.itermcolors` files, in the XML of property lists.

use super::ThemeFile;
use super::ghostty::Parts;
use roxmltree::{Document, Node, ParsingOptions};

/// The error is a sentence for the user.
pub fn parse(name: &str, text: &str) -> Result<ThemeFile, String> {
    let options = ParsingOptions {
        // These files start with one.
        allow_dtd: true,
        ..Default::default()
    };
    let document = Document::parse_with_options(text, options)
        .map_err(|error| format!("The theme \"{name}\" cannot be read: {error}."))?;
    let mut parts = Parts::default();
    let colors = document.root_element().first_element_child();
    for (key, value) in colors.map(entries).unwrap_or_default() {
        let Some(color) = color_of(value) else {
            continue;
        };
        let part = match key {
            "Foreground Color" => &mut parts.foreground,
            "Background Color" => &mut parts.background,
            "Cursor Color" => &mut parts.cursor,
            "Cursor Text Color" => &mut parts.cursor_text,
            "Selection Color" => &mut parts.selection,
            "Selected Text Color" => &mut parts.selection_text,
            _ => {
                let index = key.strip_prefix("Ansi ");
                let index = index.and_then(|rest| rest.strip_suffix(" Color")?.parse().ok());
                parts.palette.extend(index.map(|index| (index, color)));
                continue;
            }
        };
        *part = Some(color);
    }
    parts.theme(name)
}

/// The keys of a `dict`, each with the element after it.
fn entries<'a>(dict: Node<'a, 'a>) -> Vec<(&'a str, Node<'a, 'a>)> {
    let keys = dict.children().filter(|child| child.has_tag_name("key"));
    keys.filter_map(|key| Some((key.text()?, key.next_sibling_element()?)))
        .collect()
}

fn color_of(dict: Node) -> Option<u32> {
    let entries = entries(dict);
    let channel = |name: &str| {
        let (_, value) = entries.iter().find(|(key, _)| *key == name)?;
        let part: f32 = value.text()?.trim().parse().ok()?;
        Some((part.clamp(0., 1.) * 255.).round() as u32)
    };
    let (red, green) = (channel("Red Component")?, channel("Green Component")?);
    Some(red << 16 | green << 8 | channel("Blue Component")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(colors: &[(&str, [f32; 3])]) -> String {
        let color = |(name, [red, green, blue]): &(&str, [f32; 3])| {
            format!(
                "<key>{name}</key>
                <dict>
                    <key>Blue Component</key><real>{blue}</real>
                    <key>Color Space</key><string>sRGB</string>
                    <key>Green Component</key><real>{green}</real>
                    <key>Red Component</key><real>{red}</real>
                </dict>"
            )
        };
        let colors: String = colors.iter().map(color).collect();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>{colors}</dict></plist>"#
        )
    }

    #[test]
    fn a_file_is_read() {
        let text = file(&[
            ("Ansi 1 Color", [1., 0., 0.]),
            ("Ansi 12 Color", [0., 0., 1.]),
            ("Background Color", [0., 0.2, 0.4]),
            ("Foreground Color", [1., 1., 1.]),
            ("Badge Color", [1., 0., 1.]),
        ]);
        let theme = parse("Mine", &text).unwrap();
        assert_eq!(theme.colors.background, 0x003366);
        assert_eq!(theme.colors.ansi[1], 0xff0000);
        assert_eq!(theme.colors.ansi[12], 0x0000ff);
        assert_eq!(theme.colors.cursor, 0xffffff);
    }

    #[test]
    fn mistakes_are_told() {
        assert!(parse("Mine", "<plist><dict>").is_err());
        let error = parse("Mine", &file(&[])).unwrap_err();
        assert!(error.contains("background"), "{error}");
    }
}
