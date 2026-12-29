//! The command line.

use dinorex_ui::{ColorScheme, ToolbarPlacement};
use std::path::PathBuf;

pub const USAGE: &str =
    "usage: dinorex [--light | --dark] [--tabs above|below|left|right] [--remote] [FOLDER]";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub color_scheme: ColorScheme,
    /// Where the tabs go. Without it, they stay where they were the last time.
    pub tabs: Option<ToolbarPlacement>,
    /// The server is on another computer: its files are copied, and its ports forwarded.
    pub remote: bool,
    /// Opens a new tab there, also when dinorex is already running.
    pub folder: Option<PathBuf>,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--light" => options.color_scheme = ColorScheme::Light,
                "--dark" => options.color_scheme = ColorScheme::Dark,
                "--remote" => options.remote = true,
                "--tabs" => {
                    let place = args.next().unwrap_or_default();
                    let known = placement(&place);
                    options.tabs = Some(known.ok_or(format!("unknown place {place:?} for tabs"))?);
                }
                _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
                _ => {
                    // The app that opens it can run in another folder.
                    let folder = std::fs::canonicalize(&arg).ok();
                    let folder = folder.filter(|folder| folder.is_dir());
                    options.folder = Some(folder.ok_or(format!("{arg} is not a folder"))?);
                }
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
        let options = parse(&["--dark"]).unwrap();
        assert_eq!(options.color_scheme, ColorScheme::Dark);
        assert!(parse(&["--drak"]).is_err());
        let options = parse(&["--tabs", "right"]).unwrap();
        assert_eq!(options.tabs, Some(ToolbarPlacement::Right));
        assert!(parse(&["--tabs"]).is_err());
        assert!(parse(&["--remote"]).unwrap().remote);
        assert_eq!(parse(&["/"]).unwrap().folder, Some(PathBuf::from("/")));
        assert!(parse(&["/no/such/folder"]).is_err());
    }
}
