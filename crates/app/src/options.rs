//! The command line.

use dinorex_ui::ColorScheme;

pub const USAGE: &str = "usage: dinorex [--light | --dark] [--demo]";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub color_scheme: ColorScheme,
    /// Shows the terminal grid of the first demo instead of the app.
    pub demo: bool,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--light" => options.color_scheme = ColorScheme::Light,
                "--dark" => options.color_scheme = ColorScheme::Dark,
                "--demo" => options.demo = true,
                _ => return Err(format!("unknown option {arg}")),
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
    }
}
