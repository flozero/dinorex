//! The web pages of other addresses that can use the Rex server of this computer. A server takes
//! its list when it starts. It takes any text: what is wrong in it is said here.

use crate::untrusted::clean;
use dinorex_ui::{Settings, listed};

const OPTION: &str = "--websocket-origin-pattern";

/// The origin as the server compares it, or why it cannot be allowed.
pub fn read(text: &str) -> Result<String, &'static str> {
    let text = text.trim().to_lowercase();
    if text.trim_matches('*').is_empty() {
        return Err("This would allow every web page.");
    }
    let Some((scheme, rest)) = text.split_once("://") else {
        return Err("It starts with https://.");
    };
    // The address of a page often comes with it.
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.contains(['/', '?', '#']) {
        return Err("Only the site counts: leave out the path.");
    }
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let usual_port = match scheme {
        "https" => 443,
        "http" if host == "localhost" => 80,
        "http" => return Err("http:// is for localhost only."),
        _ => return Err("It starts with https://."),
    };
    let port = match port.map(str::parse::<u16>) {
        None => usual_port,
        Some(Ok(port)) if port > 0 => port,
        Some(_) => return Err("The port is a number."),
    };
    let (subdomains, name) = match host.strip_prefix("*.") {
        Some(name) => ("*.", name),
        None => ("", host),
    };
    if name.contains('*') {
        return Err("The * stands for a whole subdomain, at the start: https://*.example.com.");
    }
    if !subdomains.is_empty() && !name.contains('.') {
        return Err("This would allow too many sites.");
    }
    let is_letter = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    let is_name = |part: &str| !part.is_empty() && part.chars().all(is_letter);
    if !name.split('.').all(is_name) {
        return Err("This is not the name of a site.");
    }
    // Browsers leave out the usual port.
    Ok(match port == usual_port {
        true => format!("{scheme}://{subdomains}{name}"),
        false => format!("{scheme}://{subdomains}{name}:{port}"),
    })
}

/// The list of the user. The file of the settings can have anything: only what is right counts.
pub fn allowed(settings: &Settings) -> Vec<String> {
    let mut origins: Vec<_> = listed(&settings.web_origins)
        .filter_map(|origin| read(origin).ok())
        .collect();
    origins.sort();
    origins.dedup();
    origins
}

/// The origins in the options of a server, or in its whole command line.
pub fn of(options: &[String]) -> Vec<String> {
    let mut origins = Vec::new();
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.strip_prefix(OPTION) {
            Some("") => origins.extend(options.next().cloned()),
            Some(value) => origins.extend(value.strip_prefix('=').map(str::to_owned)),
            None => {}
        }
    }
    origins.sort();
    origins
}

/// The same options with these origins in place of the ones there.
pub fn with(options: &[String], origins: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.strip_prefix(OPTION) {
            Some("") => drop(options.next()),
            Some(value) if value.starts_with('=') => {}
            _ => kept.push(option.clone()),
        }
    }
    for origin in origins {
        kept.extend([OPTION.to_owned(), origin.clone()]);
    }
    kept
}

/// The ones of `these` that are not in `others`.
pub fn missing(these: &[String], others: &[String]) -> Vec<String> {
    let missing = these.iter().filter(|origin| !others.contains(origin));
    missing.cloned().collect()
}

/// The sites, in words for the user. The text can come from the options of a server.
pub fn in_words(origins: &[String]) -> String {
    let words = origins.iter().map(|origin| {
        let origin = clean(origin, 80);
        match every_site_under(&origin) {
            Some(name) => format!("every site under {name}"),
            None => origin,
        }
    });
    words.collect::<Vec<_>>().join(", ")
}

/// `example.com` for `https://*.example.com`. Whoever has a site there gets in: many names, such as
/// the ones that host pages, belong to everyone.
pub fn every_site_under(origin: &str) -> Option<&str> {
    origin.strip_prefix("https://*.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| text.to_string()).collect()
    }

    #[test]
    fn an_origin_is_a_site_and_nothing_more() {
        for (typed, origin) in [
            ("https://a.example", "https://a.example"),
            (" HTTPS://A.Example/ ", "https://a.example"),
            ("https://*.a.example", "https://*.a.example"),
            ("https://a.example:8443", "https://a.example:8443"),
            ("https://a.example:443", "https://a.example"),
            ("http://localhost:3000", "http://localhost:3000"),
            ("http://localhost:80", "http://localhost"),
            ("https://localhost", "https://localhost"),
        ] {
            assert_eq!(read(typed).as_deref(), Ok(origin), "{typed}");
        }
    }

    #[test]
    fn what_allows_more_than_it_says_is_refused() {
        for text in [
            "",
            "*",
            "null",
            "a.example",
            "*.a.example",
            "https://",
            "https://*",
            "https://*.",
            "https://*.com",
            "https://*.*.example",
            "https://a.*.example",
            "https://a*.example.com",
            "https://a.example:*",
            "https://a.example:0",
            "https://a.example:",
            "https://a.example/page",
            "https://a.example?x",
            "https://me@a.example",
            "https://a..example",
            "https://a.example,https://b.example",
            "https://[::1]",
            "https://é.example",
            "http://a.example",
            "http://localhost.a.example",
            "http://*.localhost",
            "ws://a.example",
            "file://",
            "--help",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_wrong_line_of_the_file_is_not_given_to_the_server() {
        let settings = Settings {
            web_origins: "https://b.example, *, https://a.example, https://b.example/".into(),
            ..Settings::default()
        };
        assert_eq!(
            allowed(&settings),
            ["https://a.example", "https://b.example"]
        );
    }

    #[test]
    fn the_other_options_stay() {
        let before = texts(&[
            "--max-panes",
            "9",
            OPTION,
            "https://a.example",
            "--websocket-origin-pattern=https://b.example",
            "--restore",
        ]);
        assert_eq!(of(&before), ["https://a.example", "https://b.example"]);
        let after = with(&before, &texts(&["https://c.example"]));
        let wanted = texts(&["--max-panes", "9", "--restore", OPTION, "https://c.example"]);
        assert_eq!(after, wanted);
        assert_eq!(of(&with(&before, &[])), texts(&[]));
    }

    #[test]
    fn a_wildcard_says_what_it_lets_in() {
        let origins = texts(&["https://*.github.io", "https://a.example"]);
        assert_eq!(
            in_words(&origins),
            "every site under github.io, https://a.example"
        );
        assert_eq!(missing(&origins, &origins[1..]), origins[..1]);
    }
}
