//! Opening dinorex with the desktop: a file in the folder `autostart`, that the settings write and
//! remove.

use crate::settings::program;
use dinorex_ui::settings::files::{folder, read, write_safely};
use dinorex_ui::{Notice, NoticeKind, Settings};
use gpui::App;
use std::io;
use std::path::{Path, PathBuf};

/// A file without this line is not ours: the user has made it.
const MARK: &str = "X-Dinorex=true";

pub fn follow(cx: &mut App) {
    if let Some(folder) = folder("XDG_CONFIG_HOME", ".config") {
        follow_in(folder.join("autostart/dinorex.desktop"), cx);
    }
}

fn follow_in(file: PathBuf, cx: &mut App) {
    let mut last = None;
    let mut follow = move |cx: &mut App| {
        let settings = Settings::get(cx);
        let is_on = settings.open_at_login;
        let wanted = is_on.then(|| entry(&program(), settings.window_at_login));
        if last.as_ref() == Some(&wanted) {
            return;
        }
        let put = put(&file, wanted.as_deref());
        last = Some(wanted);
        if let Err(error) = put {
            let notice = Notice::new(NoticeKind::Error, "Open at Login Is Not Changed")
                .detail(crate::failure::sentence(error));
            crate::shell::notify(notice, cx);
        }
    };
    follow(cx);
    cx.observe_global::<Settings>(follow).detach();
}

fn entry(program: &str, has_window: bool) -> String {
    let option = if has_window { "" } else { " --background" };
    format!("[Desktop Entry]\nType=Application\nName=dinorex\nExec={program}{option}\n{MARK}\n")
}

fn put(file: &Path, wanted: Option<&str>) -> io::Result<()> {
    let now = read(file)?;
    let is_ours = now
        .as_ref()
        .is_none_or(|now| now.lines().any(|line| line == MARK));
    if !is_ours || now.as_deref() == wanted {
        return Ok(());
    }
    match wanted {
        Some(wanted) => write_safely(file, wanted),
        None => std::fs::remove_file(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::update_settings;
    use gpui::TestAppContext;

    #[gpui::test]
    fn the_file_follows_the_settings(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("dinorex-login-{}", std::process::id()));
        let file = folder.join("autostart/dinorex.desktop");
        let text = || std::fs::read_to_string(&file).ok();
        cx.update(|cx| {
            dinorex_ui::init(Settings::default(), cx);
            follow_in(file.clone(), cx);
        });
        assert!(!folder.exists(), "it is off by default");

        cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = true));
        assert_eq!(text(), Some(entry(&program(), true)));
        cx.update(|cx| update_settings(cx, |settings| settings.window_at_login = false));
        assert!(text().unwrap().contains(" --background\n"));
        cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = false));
        assert_eq!(text(), None);

        std::fs::write(&file, "[Desktop Entry]\n").unwrap();
        for is_on in [true, false] {
            cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = is_on));
            assert_eq!(text().as_deref(), Some("[Desktop Entry]\n"));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
