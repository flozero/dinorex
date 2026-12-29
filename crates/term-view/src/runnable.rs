//! Files that could run something when they are opened: scripts, programs, desktop files and
//! packages. The file itself says it first, then its name.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// What the start of a file must show: enough for a desktop file that begins with comments.
const HEAD: u64 = 16 * 1024;

/// Scripts, programs of other systems and packages. They run without the right to be executed.
const NAMES: [&str; 36] = [
    "apk",
    "appimage",
    "bash",
    "bat",
    "cmd",
    "com",
    "command",
    "csh",
    "deb",
    "desktop",
    "exe",
    "fish",
    "flatpak",
    "flatpakref",
    "flatpakrepo",
    "jar",
    "jnlp",
    "ksh",
    "lnk",
    "msi",
    "pif",
    "ps1",
    "pyc",
    "pyw",
    "pyz",
    "reg",
    "rpm",
    "run",
    "scr",
    "service",
    "sh",
    "snap",
    "vbs",
    "wsf",
    "xpi",
    "zsh",
];

/// Reads the file: do not call it on the thread that draws. What cannot be read could run too.
pub fn could_run(path: &Path) -> bool {
    // The name of the file behind a symbolic link counts as well.
    let Ok(real) = fs::canonicalize(path) else {
        return true;
    };
    let Ok(metadata) = fs::metadata(&real) else {
        return true;
    };
    if metadata.is_dir() {
        return false;
    }
    // Reading a pipe or a device can wait forever.
    if !metadata.is_file() {
        return true;
    }
    let can_execute = metadata.permissions().mode() & 0o111 != 0;
    if can_execute || has_name(path) || has_name(&real) {
        return true;
    }
    let mut head = Vec::new();
    let read = File::open(&real).and_then(|file| file.take(HEAD).read_to_end(&mut head));
    read.is_err() || is_program(&head)
}

fn has_name(path: &Path) -> bool {
    let extension = path.extension().map(|name| name.to_ascii_lowercase());
    extension.is_some_and(|extension| NAMES.iter().any(|name| extension == *name))
}

fn is_program(head: &[u8]) -> bool {
    const STARTS: [&[u8]; 3] = [b"#!", b"\x7fELF", b"MZ"];
    let contains = |mark: &[u8]| head.windows(mark.len()).any(|part| part == mark);
    let is_java = head.starts_with(b"PK") && contains(b"META-INF/");
    STARTS.iter().any(|start| head.starts_with(start)) || is_java || is_desktop_file(head)
}

fn is_desktop_file(head: &[u8]) -> bool {
    let lines = head.split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii);
    let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with(b"#"));
    lines.next() == Some(b"[Desktop Entry]")
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("dinorex-runnable-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Folder(path)
        }

        fn file(&self, name: &str, content: &[u8], mode: u32) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, content).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_file_says_if_it_could_run() {
        let folder = Folder::new();
        let desktop = b"# a comment\n[Desktop Entry]\nExec=sh\n";
        let risky = [
            folder.file("executable.txt", b"words", 0o755),
            folder.file("script.txt", b"#!/bin/sh\n", 0o644),
            folder.file("program", b"\x7fELF\x02", 0o644),
            folder.file("photo.png", b"MZ\x90", 0o644),
            folder.file("notes", desktop, 0o644),
            folder.file("archive.zip", b"PK\x03\x04..META-INF/MANIFEST.MF", 0o644),
            folder.file("empty.SH", b"", 0o644),
            folder.file("secret.txt", b"words", 0o000),
            folder.0.join("missing.txt"),
            PathBuf::from("/dev/null"),
        ];
        for path in risky {
            assert!(could_run(&path), "{path:?}");
        }
        let safe = [
            folder.file("notes.txt", b"about #! and ELF", 0o644),
            folder.file("guide.md", b"Start with:\n[Desktop Entry]\n", 0o644),
            folder.file("main.rs", b"fn main() {}", 0o644),
            folder.file("photos.zip", b"PK\x03\x04one.png", 0o644),
            folder.0.clone(),
        ];
        for path in safe {
            assert!(!could_run(&path), "{path:?}");
        }
        let link = folder.0.join("link.txt");
        symlink(folder.0.join("empty.SH"), &link).unwrap();
        assert!(could_run(&link));
    }
}
