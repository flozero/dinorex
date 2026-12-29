//! The command line.

use crate::request::Request;
use dinorex_ui::{ColorScheme, Stored, ToolbarPlacement};

pub const USAGE: &str =
    "usage: dinorex [--light | --dark] [--tabs above|below|left|right] [--remote]
               [--quick-terminal | --toggle | --quit | FOLDER]

  --quick-terminal  show or hide the Quick Terminal
  --toggle          show dinorex, or hide it when it is in front
  --quit            end dinorex, also when it has no window
  FOLDER            open a new tab there";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    /// Without these two, the settings decide.
    pub color_scheme: Option<ColorScheme>,
    pub tabs: Option<ToolbarPlacement>,
    /// The server is on another computer: its files are copied, and its ports forwarded.
    pub remote: bool,
    /// The app that already runs answers it, or else this one.
    pub request: Request,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--quick-terminal" => options.request = Request::ToggleQuickTerminal,
                "--toggle" => options.request = Request::ToggleVisibility,
                "--quit" => options.request = Request::Quit,
                "--remote" => options.remote = true,
                "--light" => options.color_scheme = Some(ColorScheme::Light),
                "--dark" => options.color_scheme = Some(ColorScheme::Dark),
                "--tabs" => {
                    let place = args.next().unwrap_or_default();
                    let known = ToolbarPlacement::read(&place.as_str().into());
                    options.tabs = Some(known.ok_or(format!("unknown place {place:?} for tabs"))?);
                }
                _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
                _ => {
                    // The app that opens it can run in another folder.
                    let folder = std::fs::canonicalize(&arg).ok();
                    let folder = folder.filter(|folder| folder.is_dir());
                    let folder = folder.ok_or(format!("{arg} is not a folder"))?;
                    options.request = Request::OpenFolder(folder);
                }
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn the_settings_decide_by_default() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(Options::default().color_scheme, None);
    }

    #[test]
    fn reads_every_option() {
        let options = parse(&["--dark"]).unwrap();
        assert_eq!(options.color_scheme, Some(ColorScheme::Dark));
        assert!(parse(&["--drak"]).is_err());
        let options = parse(&["--tabs", "right"]).unwrap();
        assert_eq!(options.tabs, Some(ToolbarPlacement::Right));
        assert!(parse(&["--tabs"]).is_err());
        assert!(parse(&["--remote"]).unwrap().remote);
        let request = |arg| parse(&[arg]).unwrap().request;
        assert_eq!(request("/"), Request::OpenFolder("/".into()));
        assert_eq!(request("--toggle"), Request::ToggleVisibility);
        assert_eq!(request("--quit"), Request::Quit);
        assert_eq!(request("--quick-terminal"), Request::ToggleQuickTerminal);
        assert!(parse(&["/no/such/folder"]).is_err());
    }
}
