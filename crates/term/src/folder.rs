//! Folders and files the shell or a link names with an address.

use std::path::PathBuf;

/// The path in a `file://` address, if it is on this machine. Shells give their folder this way.
pub(crate) fn on_this_machine(address: &str) -> Option<PathBuf> {
    on_machine(address, &host_name())
}

/// The same for the machine with this name.
pub(crate) fn on_machine(address: &str, name: &str) -> Option<PathBuf> {
    let (host, path) = read(address)?;
    let is_there = host.is_empty() || host == "localhost" || host.eq_ignore_ascii_case(name);
    is_there.then_some(path)
}

/// The machine and the path.
fn read(address: &str) -> Option<(&str, PathBuf)> {
    let rest = match address.split_at_checked("file://".len()) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file://") => Some(rest),
        _ => address.strip_prefix("kitty-shell-cwd://"),
    };
    let Some(rest) = rest else {
        // Some programs give the path alone.
        return address.starts_with('/').then(|| ("", address.into()));
    };
    let (host, path) = rest.split_at(rest.find('/')?);
    // Kitty's own scheme is not encoded.
    if address.starts_with("kitty") {
        return Some((host, path.into()));
    }
    Some((host, decode_percents(path)?.into()))
}

pub(crate) fn host_name() -> String {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    name.trim().to_owned()
}

fn decode_percents(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(code, 16).ok()?);
        bytes.extend(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_address_of_a_folder() {
        let path = |address: &str| on_this_machine(address);
        assert_eq!(path("file:///a%20b/%C3%A9"), Some("/a b/\u{e9}".into()));
        assert_eq!(path("file://localhost/tmp"), Some("/tmp".into()));
        assert_eq!(
            path(&format!("file://{}/tmp", host_name())),
            Some("/tmp".into())
        );
        assert_eq!(
            path("kitty-shell-cwd://localhost/100%"),
            Some("/100%".into())
        );
        assert_eq!(path("/tmp"), Some("/tmp".into()));
    }

    #[test]
    fn a_folder_of_another_machine_is_not_ours() {
        assert_eq!(on_this_machine("file://elsewhere.example/tmp"), None);
        assert_eq!(on_this_machine("file:///bad%zz"), None);
        assert_eq!(on_this_machine(""), None);
    }
}
