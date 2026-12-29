//! The programs dinorex knows: their name and their tile.

use dinorex_ui::{Glyph, Tile};
use rex_client::Process;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Known {
    /// `None` when the name of the command says more: `btop` and not "Monitor".
    pub name: Option<&'static str>,
    pub tile: Tile,
}

const fn known(name: &'static str, glyph: Glyph, fill: u32) -> Known {
    Known {
        name: Some(name),
        tile: Tile::new(glyph, fill),
    }
}

const fn command_of(glyph: Glyph, fill: u32) -> Known {
    Known {
        name: None,
        tile: Tile::new(glyph, fill),
    }
}

/// The tile of a shell, and of a program that is not in the table.
pub const SHELL: Tile = Tile::new(Glyph::Terminal, 0x3f454e);
pub const UNKNOWN: Tile = Tile::new(Glyph::Terminal, 0x68707c);

const INK_DARK: u32 = 0x1d1f23;

/// Finds a program by the name of its command, or by the name it gives itself.
pub fn find(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => known("Claude Code", Asterisk, 0xc9684a),
        "codex" => known("Codex", Sparkles, 0x2b2d31),
        "gemini" | "gemini-cli" => known("Gemini", Sparkles, 0x4a78d6),
        "aider" => known("Aider", Agent, 0x2f8f5b),
        "opencode" => known("OpenCode", Agent, 0x55595f),
        "amp" => known("Amp", Bolt, 0xc0503a),
        "copilot" => known("Copilot", Agent, 0x5a55c4),
        "cursor-agent" => known("Cursor", Agent, 0x33363b),
        "ollama" => known("Ollama", Agent, 0x4c5057),

        "nvim" | "neovim" => known("Neovim", File, 0x3f8f4a),
        "vim" | "vi" => known("Vim", File, 0x2f7d3c),
        "hx" | "helix" => known("Helix", File, 0x6a4f9e),
        "emacs" => known("Emacs", File, 0x6f58b0),
        "nano" => known("nano", File, 0x5b6470),
        "micro" => known("micro", File, 0x4257b2),
        "kak" => known("Kakoune", File, 0x8a5a34),

        "git" => known("Git", Branch, 0xd9532f),
        "lazygit" => known("Lazygit", Branch, 0xc8552d),
        "tig" => known("tig", Branch, 0xa34a4a),
        "gh" => known("GitHub CLI", Branch, 0x30353c),
        "jj" => known("Jujutsu", Branch, 0x3e6ea8),
        "gitui" => known("GitUI", Branch, 0xb5512f),

        "node" | "nodejs" => known("Node.js", Hexagon, 0x4d8a42),
        "npm" => known("npm", Package, 0xb93a38),
        "pnpm" => known("pnpm", Package, 0xd68a1c),
        "yarn" => known("Yarn", Package, 0x3a7ca5),
        "bun" => known("Bun", Package, 0xe9d8b8).ink_dark(),
        "deno" => known("Deno", Hexagon, 0x2b2d31),
        "vite" => known("Vite", Bolt, 0x7a55d8),
        "next" | "next-server" => known("Next.js", Layers, 0x1f2125),
        "tsc" => known("TypeScript", Braces, 0x3474bf),
        "vitest" | "jest" | "playwright" => command_of(Flask, 0x9b3b54),
        "python" | "python3" | "ipython" => known("Python", Worm, 0x3b71a3),
        "uv" => known("uv", Package, 0x8a4bb8),
        "pytest" => known("pytest", Flask, 0x3d8a9b),
        "ruby" | "irb" => known("Ruby", Gem, 0xb52f2a),
        "rails" => known("Rails", Gem, 0xb0252c),
        "php" => known("PHP", Braces, 0x5f6aa3),
        "java" => known("Java", Coffee, 0xb5682c),
        "gradle" | "gradlew" => known("Gradle", Hammer, 0x2c6e78),
        "mvn" => known("Maven", Feather, 0xb23a4e),
        "lua" | "luajit" => known("Lua", Moon, 0x32409a),
        "elixir" | "iex" | "mix" => known("Elixir", Flask, 0x67448a),
        "cargo" | "rustc" | "rustup" => known("Cargo", Gear, 0xb0683a),
        "go" => known("Go", Bolt, 0x2a93b0),
        "zig" => known("Zig", Bolt, 0xdf9021),
        "make" | "cmake" | "ninja" | "just" => command_of(Hammer, 0x7a6a52),

        "docker" | "docker-compose" => known("Docker", Container, 0x2a7fd0),
        "podman" => known("Podman", Container, 0x86438f),
        "lazydocker" => known("Lazydocker", Container, 0x3a78b5),
        "kubectl" | "k9s" | "helm" => command_of(Hexagon, 0x3b6fd8),
        "terraform" | "tofu" => known("Terraform", Layers, 0x7349c4),
        "ansible" | "ansible-playbook" => known("Ansible", Rocket, 0x33363b),
        "aws" | "gcloud" | "az" | "wrangler" | "vercel" | "fly" => command_of(Cloud, 0xc77f28),
        "ssh" | "mosh" | "et" => known("SSH", Server, 0x3a7f86),
        "psql" | "postgres" => known("Postgres", Database, 0x35668f),
        "mysql" | "mariadb" => known("MySQL", Database, 0x2f7488),
        "redis-cli" | "redis-server" => known("Redis", Database, 0xbf3a2f),
        "sqlite3" => known("SQLite", Database, 0x3a719c),
        "nix" | "nixos-rebuild" => known("Nix", Snowflake, 0x5478b8),
        "pacman" | "yay" | "paru" | "apt" | "dnf" | "brew" => command_of(Package, 0x3b7fae),
        "op" | "pass" | "gpg" => command_of(Key, 0x7a6a3a),

        "btop" | "htop" | "top" | "btm" => command_of(Graph, 0x3d8f77),
        "man" => known("Manual", Book, 0x7a5a3e),
        "less" | "more" | "bat" => command_of(Document, 0x5b6470),
        "tail" | "journalctl" => command_of(Log, 0x4e6b7f),
        "yazi" | "ranger" | "lf" | "nnn" => command_of(Files, 0xc79a2e),
        "fzf" | "rg" | "grep" | "find" => command_of(Search, 0x6a5fa8),
        "curl" | "wget" | "yt-dlp" => command_of(Download, 0x4b7f9b),
        "mpv" | "ffmpeg" => command_of(Play, 0x7c4a9a),
        "w3m" | "lynx" => command_of(Globe, 0x3b71a3),
        _ => return None,
    })
}

impl Known {
    const fn ink_dark(mut self) -> Self {
        self.tile = self.tile.ink(INK_DARK);
        self
    }
}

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
