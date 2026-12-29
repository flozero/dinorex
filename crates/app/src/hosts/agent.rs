//! The program that holds the keys of `ssh`.

use dinorex_ui::Settings;
use dinorex_ui::settings::SshAgent;
use dinorex_ui::settings::files::folder;
use std::path::PathBuf;

/// Its socket, where its own documentation says it is. `None`: `ssh` decides.
pub fn socket(settings: &Settings) -> Option<PathBuf> {
    let home = || std::env::home_dir();
    let runtime = || folder("XDG_RUNTIME_DIR", ".");
    match settings.ssh_agent {
        SshAgent::System => None,
        SshAgent::OnePassword => Some(home()?.join(".1password/agent.sock")),
        SshAgent::Bitwarden => Some(home()?.join(".bitwarden-ssh-agent.sock")),
        SshAgent::YubikeyAgent => Some(runtime()?.join("yubikey-agent/yubikey-agent.sock")),
        SshAgent::GpgAgent => Some(runtime()?.join("gnupg/S.gpg-agent.ssh")),
        SshAgent::Custom => {
            let path = settings.ssh_agent_socket.trim();
            let path = match (path.strip_prefix("~/"), home()) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(path),
            };
            (!path.as_os_str().is_empty()).then_some(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_socket_of_another_agent_is_the_one_of_the_user() {
        let mut settings = Settings::default();
        assert_eq!(socket(&settings), None);
        settings.ssh_agent = SshAgent::Custom;
        assert_eq!(socket(&settings), None);
        settings.ssh_agent_socket = " /run/keys.sock ".into();
        assert_eq!(socket(&settings), Some("/run/keys.sock".into()));
        settings.ssh_agent_socket = "~/keys.sock".into();
        let home = std::env::home_dir().unwrap();
        assert_eq!(socket(&settings), Some(home.join("keys.sock")));
    }
}
