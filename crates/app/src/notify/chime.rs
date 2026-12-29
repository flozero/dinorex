//! The sounds of the statuses. They are the ones of the desktop's sound theme: this app has none.

use dinorex_ui::Sound;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread;

/// Its name in the sound theme.
/// <https://specifications.freedesktop.org/sound-naming-spec/latest/>
fn name(sound: Sound) -> Option<&'static str> {
    Some(match sound {
        Sound::None => return None,
        Sound::Attention => "window-attention",
        Sound::Warning => "dialog-warning",
        Sound::Error => "dialog-error",
        Sound::Success => "complete",
        Sound::Ready => "message-new-instant",
        Sound::Loading => "device-added",
        Sound::Tap => "audio-volume-change",
    })
}

/// The file of the sound, in the first folder that has it.
fn file(sound: Sound) -> Option<PathBuf> {
    let name = format!("sounds/freedesktop/stereo/{}.oga", name(sound)?);
    let mut files = data_folders().into_iter().map(|folder| folder.join(&name));
    files.find(|file| file.exists())
}

fn data_folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
    let own = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or(home);
    let shared = std::env::var_os("XDG_DATA_DIRS").filter(|folders| !folders.is_empty());
    let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    own.into_iter()
        .chain(std::env::split_paths(&shared))
        .collect()
}

/// Plays one sound after the other, each with its volume from 0 to 1.
pub fn start() -> Sender<(Sound, f32)> {
    let (sender, sounds) = channel::<(Sound, f32)>();
    thread::spawn(move || {
        while let Ok(sound) = sounds.recv() {
            // Late sounds are no news: only the last one is.
            let (sound, volume) = sounds.try_iter().last().unwrap_or(sound);
            if let Some(file) = file(sound) {
                play(&file, volume);
            }
        }
    });
    sender
}

fn play(file: &std::path::Path, volume: f32) {
    let player = Command::new("pw-play")
        .arg(format!("--volume={volume:.2}"))
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if let Err(error) = player {
        eprintln!("dinorex: cannot play a sound with pw-play: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::Stored;

    #[test]
    fn every_sound_has_a_name_in_the_theme() {
        for choice in Sound::CHOICES {
            let sound = Sound::read(&choice.name.into()).unwrap();
            assert_eq!(name(sound).is_none(), sound == Sound::None);
        }
    }
}
