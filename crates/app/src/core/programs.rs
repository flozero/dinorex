//! What runs in a pane: a shell, a known program, or another one.

pub use super::known_programs::{Known, find};
use dinorex_ui::{Glyph, Tile};
use rex_client::Process;
use std::path::Path;

/// The tile of a shell, and of a program that is not in the table.
pub const SHELL: Tile = Tile::new(Glyph::Terminal, 0x3f454e);
pub const UNKNOWN: Tile = Tile::new(Glyph::Terminal, 0x68707c);

/// Names that say nothing about the program. The folder around them does.
const GENERIC: [&str; 9] = [
    "bin", "cli", "dist", "index", "lib", "main", "run", "server", "src",
];

pub fn is_shell(process: &Process) -> bool {
    process.script.is_none()
        && matches!(
            command(process),
            "sh" | "bash" | "zsh" | "fish" | "nu" | "dash" | "ksh" | "elvish" | "xonsh" | "pwsh"
        )
}

/// The name of the command, without its folder. Login shells start with a dash.
pub fn command(process: &Process) -> &str {
    let path = process.argv0.as_deref().unwrap_or(&process.name);
    let name = path.rsplit('/').next().unwrap_or(path);
    // Some programs rewrite the text to tell what they do: `nginx: worker process`.
    let name = name.split([' ', ':']).next().unwrap_or(name);
    name.trim_start_matches('-')
}

/// The name to show for a process, and the program it is when it is known.
pub fn identify(process: &Process) -> (String, Option<Known>) {
    if let Some(script) = &process.script {
        let names = script_names(script);
        let found = names.iter().find_map(|name| find(name));
        let name = names.first().map_or(command(process), |name| name);
        return (name.to_owned(), found.or_else(|| find(command(process))));
    }
    let name = command(process);
    (name.to_owned(), find(name))
}

/// What a script can be called, from the file to its folders: `…/claude-code/cli.js` is
/// `claude-code`.
fn script_names(script: &str) -> Vec<&str> {
    let path = Path::new(script);
    let file = path.file_stem().and_then(|name| name.to_str());
    let folders = path
        .parent()
        .into_iter()
        .flat_map(Path::iter)
        .rev()
        .filter_map(|name| name.to_str());
    file.into_iter()
        .chain(folders)
        .filter(|name| !GENERIC.contains(name) && *name != "/")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(argv0: &str, script: Option<&str>) -> Process {
        Process {
            pid: 1,
            name: String::new(),
            path: None,
            argv0: Some(argv0.into()),
            script: script.map(Into::into),
            cwd: None,
            user_id: None,
            user: None,
        }
    }

    #[test]
    fn commands_lose_their_folder_and_dash() {
        assert_eq!(command(&process("-bash", None)), "bash");
        assert_eq!(command(&process("/usr/bin/nvim", None)), "nvim");
        assert_eq!(command(&process("nginx: worker process", None)), "nginx");
        assert!(is_shell(&process("-zsh", None)));
        assert!(!is_shell(&process("bash", Some("/home/me/deploy.sh"))));
    }

    #[test]
    fn scripts_are_named_by_their_file_or_folder() {
        let name = |script| identify(&process("node", Some(script))).0;
        assert_eq!(name("/srv/app/deploy.js"), "deploy");
        assert_eq!(name("/srv/shop/dist/index.js"), "shop");
        assert_eq!(name("index.js"), "node");
    }

    #[test]
    fn a_script_of_a_known_program_takes_its_tile() {
        let look = |script| {
            identify(&process("node", Some(script)))
                .1
                .unwrap()
                .name
                .unwrap()
        };
        assert_eq!(
            look("/lib/node_modules/@a/claude-code/cli.js"),
            "Claude Code"
        );
        assert_eq!(look("/srv/app/deploy.js"), "Node.js");
    }
}
