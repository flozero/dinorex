//! The command line.

use dinorex_ui::{ColorScheme, ToolbarPlacement};

pub const USAGE: &str =
    "usage: dinorex [--light | --dark] [--tabs above|below|left|right] [--demo]";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub color_scheme: ColorScheme,
    /// Where the tabs go. Without it, they stay where they were the last time.
    pub tabs: Option<ToolbarPlacement>,
    /// Shows the terminal grid of the first demo instead of the app.
    pub demo: bool,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--light" => options.color_scheme = ColorScheme::Light,
                "--dark" => options.color_scheme = ColorScheme::Dark,
                "--tabs" => {
                    let place = args.next().unwrap_or_default();
                    let known = placement(&place);
                    options.tabs = Some(known.ok_or(format!("unknown place {place:?} for tabs"))?);
                }
                "--demo" => options.demo = true,
                _ => return Err(format!("unknown option {arg}")),
            }
        }
        Ok(options)
    }
}

pub fn placement(name: &str) -> Option<ToolbarPlacement> {
    use ToolbarPlacement::*;
    [Above, Below, Left, Right]
        .into_iter()
        .find(|placement| placement_name(*placement) == name)
}

pub fn placement_name(placement: ToolbarPlacement) -> &'static str {
    match placement {
        ToolbarPlacement::Above => "above",
        ToolbarPlacement::Below => "below",
        ToolbarPlacement::Left => "left",
        ToolbarPlacement::Right => "right",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn follows_the_system_by_default() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(Options::default().color_scheme, ColorScheme::Auto);
    }

    #[test]
    fn reads_every_option() {
        let options = parse(&["--dark", "--demo"]).unwrap();
        assert_eq!(options.color_scheme, ColorScheme::Dark);
        assert!(options.demo);
        assert!(parse(&["--drak"]).is_err());
        let options = parse(&["--tabs", "right"]).unwrap();
        assert_eq!(options.tabs, Some(ToolbarPlacement::Right));
        assert!(parse(&["--tabs"]).is_err());
    }
}
