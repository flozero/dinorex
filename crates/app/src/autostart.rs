//! Opening dinorex with the desktop: a file in the folder `autostart`, that the settings write and
//! remove. Once the user has changed that file, it is theirs: dinorex leaves it as it is.

use crate::settings::{program_path, short};
use dinorex_ui::settings::files::{folder, read, write_safely};
use dinorex_ui::settings::{Store, is_setting_unsure};
use dinorex_ui::{Notice, NoticeKind, Settings};
use gpui::App;
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The last line, with the [`seal`] of what is above it.
const MARK: &str = "X-Dinorex=";

const SETTINGS: [&str; 2] = ["interface.launch.login", "interface.launch.show_window"];

/// `is_remote`: this dinorex was started with `--remote`, and so is the one of the next login.
pub fn follow(is_remote: bool, cx: &mut App) {
    if let Some(folder) = folder("XDG_CONFIG_HOME", ".config") {
        follow_in(
            folder.join("autostart/dinorex.desktop"),
            is_remote,
            tell,
            cx,
        );
    }
}

fn tell(why: String, cx: &mut App) {
    let notice = Notice::new(NoticeKind::Error, "Open at Login Is Not Changed").detail(why);
    crate::shell::notify(notice.about("autostart"), cx);
}

fn follow_in(
    file: PathBuf,
    is_remote: bool,
    tell: impl Fn(String, &mut App) + 'static,
    cx: &mut App,
) {
    let program = program_path().and_then(|path| Some(path.to_str()?.to_owned()));
    let program = program.unwrap_or("dinorex".to_owned());
    let mut last = None;
    let mut follow = move |cx: &mut App| {
        // What the user wants is not known: the entry stays as it is.
        if SETTINGS.iter().any(|name| is_setting_unsure(name, cx)) {
            return;
        }
        let settings = Settings::get(cx);
        let is_on = settings.open_at_login;
        let wanted = is_on.then(|| entry(&program, settings.window_at_login, is_remote));
        if last.as_ref() == Some(&wanted) {
            return;
        }
        let is_start = last.is_none();
        let put = put(&file, wanted.as_deref());
        last = Some(wanted);
        let name = short(&file);
        let why = match put {
            Ok(Put::Done) => return,
            // It was told when the user changed the setting.
            Ok(Put::OfTheUser) if is_start => return,
            Ok(Put::OfTheUser) => {
                format!("{name} was changed by hand, and stays. Delete it to use this setting.")
            }
            Err(error) => format!("{name}: {error}."),
        };
        tell(why, cx);
    };
    follow(cx);
    let follow = Rc::new(RefCell::new(follow));
    let again = follow.clone();
    cx.observe_global::<Settings>(move |cx| again.borrow_mut()(cx))
        .detach();
    // Once the file is right again, the settings may be the same.
    cx.observe_global::<Store>(move |cx| follow.borrow_mut()(cx))
        .detach();
}

fn entry(program: &str, has_window: bool, is_remote: bool) -> String {
    let remote = if is_remote { " --remote" } else { "" };
    let background = if has_window { "" } else { " --background" };
    let program = quoted(program);
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=dinorex\nExec={program}{remote}{background}\n"
    );
    let seal = seal(&text);
    format!("{text}{MARK}{seal}\n")
}

/// As the specification of desktop entries wants a program: `%` is for fields, the quotes have
/// their signs to escape, and then every text of the file has its own.
fn quoted(program: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "/._-+".contains(letter);
    if program.chars().all(is_plain) {
        return program.to_owned();
    }
    let mut quoted = String::new();
    for letter in program.chars() {
        match letter {
            '%' => quoted.push_str("%%"),
            '"' | '`' | '$' => quoted.extend(["\\\\", letter.encode_utf8(&mut [0; 4])]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '\n' => quoted.push_str("\\n"),
            letter => quoted.push(letter),
        }
    }
    format!("\"{quoted}\"")
}

/// Changes with any letter of the text (FNV-1a). The same in every version of dinorex.
fn seal(text: &str) -> String {
    let seal = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |seal, byte| {
        (seal ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{seal:016x}")
}

/// Whether dinorex wrote all of it, also another version or from another folder.
fn is_ours(text: &str) -> bool {
    let parts = text.rsplit_once(MARK);
    parts.is_some_and(|(above, mark)| mark.strip_suffix('\n') == Some(&seal(above)))
}

#[derive(Debug, PartialEq)]
enum Put {
    Done,
    /// It is not the one that dinorex wrote.
    OfTheUser,
}

fn put(file: &Path, wanted: Option<&str>) -> io::Result<Put> {
    let now = read(file)?;
    if now.as_deref() == wanted {
        return Ok(Put::Done);
    }
    if now.is_some_and(|now| !is_ours(&now)) {
        return Ok(Put::OfTheUser);
    }
    match wanted {
        Some(wanted) => write_safely(file, wanted)?,
        None => std::fs::remove_file(file)?,
    }
    Ok(Put::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::{follow_settings_file, update_settings};
    use gpui::TestAppContext;

    struct Lab {
        folder: PathBuf,
        told: Rc<RefCell<Vec<String>>>,
        file: PathBuf,
    }

    impl Lab {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("dinorex-{name}-{}", std::process::id()));
            let file = folder.join("autostart/dinorex.desktop");
            std::fs::create_dir_all(folder.join("autostart")).unwrap();
            let told = Rc::default();
            Self { folder, file, told }
        }

        /// As a start of dinorex.
        fn start(&self, settings: Settings, cx: &mut TestAppContext) {
            cx.update(|cx| {
                dinorex_ui::init(settings, cx);
                self.follow(cx);
            });
        }

        fn follow(&self, cx: &mut App) {
            let told = self.told.clone();
            let tell = move |why, _: &mut App| told.borrow_mut().push(why);
            follow_in(self.file.clone(), false, tell, cx);
        }

        fn text(&self) -> Option<String> {
            std::fs::read_to_string(&self.file).ok()
        }

        fn write(&self, text: &str) {
            std::fs::write(&self.file, text).unwrap();
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn on() -> Settings {
        Settings {
            open_at_login: true,
            ..Settings::default()
        }
    }

    #[gpui::test]
    fn the_file_follows_the_settings(cx: &mut TestAppContext) {
        let lab = Lab::new("login");
        lab.start(Settings::default(), cx);
        assert_eq!(lab.text(), None, "it is off by default");

        cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = true));
        assert!(!lab.text().unwrap().contains(" --background"));
        cx.update(|cx| update_settings(cx, |settings| settings.window_at_login = false));
        assert!(lab.text().unwrap().contains(" --background\n"));
        // From another folder: the program has moved.
        lab.write(&entry("/old/dinorex", true, false));
        cx.update(|cx| update_settings(cx, |settings| settings.window_at_login = true));
        assert!(!lab.text().unwrap().contains("/old/"));
        cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = false));
        assert_eq!(lab.text(), None);
    }

    #[gpui::test]
    fn a_file_of_the_user_stays(cx: &mut TestAppContext) {
        let lab = Lab::new("login-edited");
        let ours = entry("dinorex", true, false);
        let edited = [
            format!("{ours}Hidden=true\n"),
            ours.replace("Exec=dinorex", "Exec=dinorex --dark"),
            "[Desktop Entry]\n".to_owned(),
        ];
        for text in edited {
            lab.write(&text);
            let lab = &lab;
            lab.start(on(), cx);
            assert_eq!(lab.told.take(), [""; 0], "a start says nothing");
            for is_on in [false, true] {
                cx.update(|cx| update_settings(cx, |settings| settings.open_at_login = is_on));
                assert_eq!(lab.text().as_ref(), Some(&text));
            }
            let told = lab.told.take();
            assert!(told.len() >= 2 && told[0].contains("dinorex.desktop was changed by hand"));
        }
    }

    #[gpui::test]
    fn nothing_changes_while_the_settings_are_wrong(cx: &mut TestAppContext) {
        // A thread watches the file.
        cx.executor().allow_parking();
        let ours = entry("/old/dinorex", false, false);
        let wrong = [
            "{ \"interface.launch.login\": true,",
            "{ \"interface.launch.login\": \"yes\" }",
            "{ \"interface.launch.login\": true, \"interface.launch.show_window\": 3 }",
        ];
        for text in wrong {
            let lab = Lab::new("login-wrong");
            lab.write(&ours);
            let settings = lab.folder.join("settings.json");
            std::fs::write(&settings, text).unwrap();
            cx.update(|cx| {
                dinorex_ui::init(Settings::default(), cx);
                follow_settings_file(settings.clone(), cx);
                lab.follow(cx);
            });
            assert_eq!(lab.text().as_ref(), Some(&ours), "{text}");
            // The same settings as before, but now they are sure.
            std::fs::write(&settings, "{}").unwrap();
            cx.update(|cx| follow_settings_file(settings, cx));
            assert_eq!(lab.text(), None, "{text}");
        }
    }

    #[test]
    fn the_program_is_written_for_a_desktop_entry() {
        let line = |program: &str| {
            let entry = entry(program, true, false);
            let line = entry.lines().find(|line| line.starts_with("Exec="));
            line.unwrap().to_owned()
        };
        assert_eq!(line("/opt/dinorex"), "Exec=/opt/dinorex");
        assert_eq!(
            line("/opt/mes appli\u{e9}s/d"),
            "Exec=\"/opt/mes appli\u{e9}s/d\""
        );
        assert_eq!(line(r#"/a%/$b"\c"#), r#"Exec="/a%%/\\$b\\"\\\\c""#);
        assert!(entry("dinorex", false, true).contains("Exec=dinorex --remote --background\n"));
    }
}
