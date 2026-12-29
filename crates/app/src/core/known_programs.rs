//! The programs dinorex knows: their name and their tile. The drawings only hint at the program:
//! they are not its logo.

use dinorex_ui::{Glyph, Tile};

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

impl Known {
    /// For a light tile.
    const fn ink_dark(mut self) -> Self {
        self.tile = self.tile.ink(0x1d1f23);
        self
    }
}

/// Finds a program by the name of its command, or by the name it gives itself.
pub fn find(command: &str) -> Option<Known> {
    let command = command.to_ascii_lowercase();
    let command = command.as_str();
    agent(command)
        .or_else(|| editor(command))
        .or_else(|| language(command))
        .or_else(|| build(command))
        .or_else(|| service(command))
        .or_else(|| tool(command))
}

fn agent(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "claude" | "claude-code" => known("Claude Code", Asterisk, 0xc9684a),
        "codex" => known("Codex", Sparkles, 0x2b2d31),
        "gemini" | "gemini-cli" => known("Gemini", Sparkles, 0x4a78d6),
        "grok" | "grok-build" => known("Grok", Orbit, 0x1f2125),
        "aider" => known("Aider", Agent, 0x2f8f5b),
        "opencode" => known("OpenCode", Agent, 0x55595f),
        "openclaw" => known("OpenClaw", Shrimp, 0xc7402f),
        "amp" => known("Amp", Bolt, 0xc0503a),
        "copilot" => known("Copilot", Agent, 0x5a55c4),
        "cursor-agent" | "cursor" => known("Cursor", Agent, 0x33363b),
        "crush" => known("Crush", Agent, 0xb0529a),
        "droid" => known("Droid", Agent, 0xb8622e),
        "goose" => known("Goose", Bird, 0x33363b),
        "kiro" | "kiro-cli" => known("Kiro", Agent, 0x7a55d8),
        "pi" => known("Pi", Pi, 0x2f3338),
        "qwen" => known("Qwen Code", Sparkles, 0x6a55d0),
        "ollama" => known("Ollama", Agent, 0x4c5057),
        "llama-cli" | "llama-server" | "llm" => command_of(Agent, 0x5b6470),
        _ => return None,
    })
}

fn editor(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "nvim" | "neovim" => known("Neovim", File, 0x3f8f4a),
        "vim" | "vi" => known("Vim", File, 0x2f7d3c),
        "hx" | "helix" => known("Helix", File, 0x6a4f9e),
        "emacs" | "emacsclient" => known("Emacs", File, 0x6f58b0),
        "nano" => known("nano", File, 0x5b6470),
        "micro" => known("micro", File, 0x4257b2),
        "kak" => known("Kakoune", File, 0x8a5a34),
        "subl" | "sublime_text" => known("Sublime Text", File, 0xd9822b),
        "code" => known("VS Code", File, 0x2f7fc2),
        "zed" | "zeditor" => known("Zed", File, 0x2f62c9),
        "freehand" => known("Freehand", Pen, 0xc9527c),
        "minimal" => known("Minimal", Ring, 0x33363b),
        "jupyter" | "jupyter-lab" | "jupyter-notebook" => known("Jupyter", Notebook, 0xd0702a),
        "glow" => known("Glow", Book, 0xb0529a),
        "pandoc" | "typst" | "latexmk" | "pdflatex" => command_of(Pilcrow, 0x3a7f86),
        _ => return None,
    })
}

fn language(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "node" | "nodejs" => known("Node.js", Hexagon, 0x4d8a42),
        "deno" => known("Deno", Hexagon, 0x2b2d31),
        "tsc" | "tsx" | "ts-node" => known("TypeScript", Braces, 0x3474bf),
        "python" | "python3" | "ipython" => known("Python", Worm, 0x3b71a3),
        "ruby" | "irb" => known("Ruby", Gem, 0xb52f2a),
        "php" => known("PHP", Braces, 0x5f6aa3),
        "java" | "jshell" => known("Java", Coffee, 0xb5682c),
        "kotlin" | "kotlinc" => known("Kotlin", Triangle, 0x8a55d8),
        "scala" | "sbt" => known("Scala", Layers, 0xb93a38),
        "clojure" | "clj" | "lein" => known("Clojure", Ring, 0x4f8a3c),
        "dotnet" => known(".NET", Hash, 0x5a3fc0),
        "lua" | "luajit" => known("Lua", Moon, 0x32409a),
        "elixir" | "iex" | "mix" => known("Elixir", Flask, 0x67448a),
        "erl" | "rebar3" => known("Erlang", Network, 0xa3283c),
        "gleam" => known("Gleam", Sparkles, 0xd65fae),
        "cargo" | "rustc" | "rustup" => known("Cargo", Gear, 0xb0683a),
        "go" => known("Go", Bolt, 0x2a93b0),
        "zig" => known("Zig", Bolt, 0xdf9021),
        "swift" => known("Swift", Bird, 0xd9602f),
        "dart" => known("Dart", Triangle, 0x2a7fb0),
        "flutter" => known("Flutter", Phone, 0x3a8fd0),
        "ghc" | "ghci" | "cabal" | "stack" => known("Haskell", Braces, 0x5e5086),
        "ocaml" | "dune" | "opam" => known("OCaml", Braces, 0xc77f28),
        "julia" => known("Julia", Ring, 0x7a4fa3),
        "r" | "rscript" | "radian" => known("R", Chart, 0x3b6fae),
        "perl" => known("Perl", Gem, 0x3f5f8f),
        "gcc" | "g++" | "clang" | "clang++" => command_of(Braces, 0x4b6a8f),
        "gdb" | "lldb" | "strace" | "valgrind" => command_of(Bug, 0xa34a4a),
        _ => return None,
    })
}

fn build(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "git" | "delta" => known("Git", Branch, 0xd9532f),
        "lazygit" => known("Lazygit", Branch, 0xc8552d),
        "tig" => known("tig", Branch, 0xa34a4a),
        "gh" => known("GitHub CLI", Branch, 0x30353c),
        "glab" | "gitlab-runner" => known("GitLab", Cat, 0xd9632b),
        "jj" => known("Jujutsu", Branch, 0x3e6ea8),
        "gitui" => known("GitUI", Branch, 0xb5512f),
        "hg" => known("Mercurial", Branch, 0x5b6470),

        "npm" | "npx" => known("npm", Package, 0xb93a38),
        "pnpm" => known("pnpm", Package, 0xd68a1c),
        "yarn" => known("Yarn", Package, 0x3a7ca5),
        "bun" | "bunx" => known("Bun", Package, 0xe9d8b8).ink_dark(),
        "vite" => known("Vite", Bolt, 0x7a55d8),
        "vp" | "vite-plus" => known("Vite+", Bolt, 0xc77f28),
        "next" | "next-server" => known("Next.js", Layers, 0x1f2125),
        "nuxt" | "nuxi" => known("Nuxt", Mountain, 0x1f9a6b),
        "ember" => known("Ember", Flame, 0xd9532f),
        "astro" => known("Astro", Rocket, 0x7a4fc0),
        "ng" => known("Angular", Shield, 0xc23a5a),
        "svelte-kit" => known("SvelteKit", Flame, 0xd9602f),
        "remix" => known("Remix", Layers, 0x33363b),
        "gatsby" => known("Gatsby", Layers, 0x6a3f9e),
        "expo" => known("Expo", Phone, 0x33363b),
        "storybook" => known("Storybook", Book, 0xd1527c),
        "sanity" => known("Sanity", Pilcrow, 0xd94f3a),
        "tailwindcss" => known("Tailwind CSS", Wind, 0x2a93b0),
        "webpack" | "rollup" | "esbuild" | "parcel" => command_of(Boxes, 0x3b7fae),
        "turbo" => known("Turborepo", Rocket, 0xb8476a),
        "nx" => known("Nx", Boxes, 0x2f4f7f),
        "vitest" | "jest" | "playwright" | "cypress" => command_of(Flask, 0x9b3b54),
        "eslint" | "biome" | "oxlint" => command_of(Shield, 0x5448b8),
        "prettier" => known("Prettier", Paint, 0x3a7f86),

        "uv" | "uvx" => known("uv", Package, 0x8a4bb8),
        "pip" | "pip3" | "poetry" | "conda" | "mamba" => command_of(Package, 0x3b71a3),
        "pytest" => known("pytest", Flask, 0x3d8a9b),
        "ruff" => known("Ruff", Shield, 0x7a8f2a),
        "rails" => known("Rails", Gem, 0xb0252c),
        "bundle" | "gem" | "rake" => command_of(Gem, 0xa3283c),
        "composer" => known("Composer", Music, 0x7a5a3e),
        "artisan" => known("Laravel", Boxes, 0xd94f3a),
        "gradle" | "gradlew" => known("Gradle", Hammer, 0x2c6e78),
        "mvn" => known("Maven", Feather, 0xb23a4e),
        "bazel" | "bazelisk" => known("Bazel", Blocks, 0x3f8f4a),
        "cmake" | "ccmake" => known("CMake", Triangle, 0x3b6fae),
        "make" | "ninja" | "just" | "meson" | "task" => command_of(Hammer, 0x7a6a52),
        "nextflow" => known("Nextflow", Workflow, 0x1f9a7b),
        "nix" | "nixos-rebuild" => known("Nix", Snowflake, 0x5478b8),
        "mise" | "asdf" | "direnv" => command_of(Gear, 0x4e6b7f),
        "pacman" | "yay" | "paru" | "apt" | "dnf" | "brew" | "zypper" | "flatpak" | "snap" => {
            command_of(Package, 0x3b7fae)
        }
        _ => return None,
    })
}

fn service(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "docker" | "docker-compose" => known("Docker", Container, 0x2a7fd0),
        "podman" => known("Podman", Container, 0x86438f),
        "lazydocker" => known("Lazydocker", Container, 0x3a78b5),
        "kubectl" | "k9s" | "helm" | "minikube" | "kind" => command_of(Hexagon, 0x3b6fd8),
        "terraform" | "tofu" => known("Terraform", Layers, 0x7349c4),
        "pulumi" => known("Pulumi", Boxes, 0x8a4fb0),
        "ansible" | "ansible-playbook" => known("Ansible", Rocket, 0x33363b),
        "vagrant" => known("Vagrant", Boxes, 0x2f62c9),
        "packer" | "vault" | "consul" | "nomad" => command_of(Hexagon, 0x33363b),
        "aws" | "gcloud" | "az" | "wrangler" | "fly" | "flyctl" | "heroku" | "doctl" => {
            command_of(Cloud, 0xc77f28)
        }
        "vercel" => known("Vercel", Triangle, 0x1f2125),
        "netlify" => known("Netlify", Cloud, 0x2a8f8a),
        "railway" => known("Railway", Train, 0x4a3f6e),
        "supabase" => known("Supabase", Bolt, 0x2f9a63),
        "firebase" => known("Firebase", Flame, 0xd98a1f),
        "stripe" => known("Stripe", Layers, 0x5a55d8),
        "polar" => known("Polar", Snowflake, 0x2f62c9),

        "psql" | "postgres" | "pgcli" => known("Postgres", Database, 0x35668f),
        "mysql" | "mariadb" | "mysqld" => known("MySQL", Database, 0x2f7488),
        "redis-cli" | "redis-server" => known("Redis", Database, 0xbf3a2f),
        "valkey-cli" | "valkey-server" => known("Valkey", Database, 0x4a5fc0),
        "mongosh" | "mongod" => known("MongoDB", Database, 0x3f8f4a),
        "sqlite3" | "litecli" => known("SQLite", Database, 0x3a719c),
        "duckdb" => known("DuckDB", Bird, 0xe5c132).ink_dark(),
        "clickhouse" | "clickhouse-client" => known("ClickHouse", Chart, 0xd9b52a).ink_dark(),
        "prisma" => known("Prisma", Triangle, 0x2f4a5f),
        "vd" | "visidata" => known("VisiData", Table, 0x3d8a9b),

        "nginx" | "caddy" | "httpd" | "traefik" => command_of(Server, 0x3f8f4a),
        "ngrok" | "cloudflared" => command_of(Globe, 0xc77f28),
        "tailscale" | "wg" | "openvpn" => command_of(Network, 0x4e6b7f),
        "ssh" | "mosh" | "mosh-client" | "et" => known("SSH", Server, 0x3a7f86),
        _ => return None,
    })
}

fn tool(command: &str) -> Option<Known> {
    use Glyph::*;
    Some(match command {
        "tmux" | "zellij" | "screen" => command_of(Panes, 0x3f8f4a),
        "btop" | "htop" | "top" | "btm" | "glances" => command_of(Graph, 0x3d8f77),
        "nvtop" | "nvidia-smi" | "fastfetch" | "neofetch" => command_of(Chip, 0x4f8a3c),
        "man" => known("Manual", Book, 0x7a5a3e),
        "less" | "more" | "bat" | "most" => command_of(Document, 0x5b6470),
        "tail" | "journalctl" | "lnav" | "dmesg" => command_of(Log, 0x4e6b7f),
        "yazi" | "ranger" | "lf" | "nnn" | "mc" | "broot" => command_of(Files, 0xc79a2e),
        "ncdu" | "dust" | "duf" | "df" | "du" => command_of(Disk, 0x6b7280),
        "fzf" | "rg" | "grep" | "find" | "fd" | "ag" => command_of(Search, 0x6a5fa8),
        "jq" | "yq" | "fx" | "jless" => command_of(Braces, 0x7a6a3a),
        "curl" | "wget" | "yt-dlp" | "aria2c" | "http" => command_of(Download, 0x4b7f9b),
        "rsync" | "rclone" | "syncthing" | "scp" => command_of(Sync, 0x3a7f86),
        "tar" | "zip" | "unzip" | "7z" | "restic" | "borg" => command_of(Archive, 0x8a6a3e),
        "ping" | "nmap" | "tcpdump" | "mtr" | "iftop" => command_of(Network, 0x3b71a3),
        "watch" | "hyperfine" | "sleep" => command_of(Timer, 0x6a5fa8),
        "op" | "pass" | "gpg" | "age" => command_of(Key, 0x7a6a3a),
        "openssl" | "trivy" | "snyk" => command_of(Shield, 0x4e6b7f),
        "mpv" | "ffmpeg" | "vlc" => command_of(Play, 0x7c4a9a),
        "cmus" | "ncmpcpp" | "ncspot" | "spotify_player" | "cava" => command_of(Music, 0x3f8f5a),
        "magick" | "chafa" | "imv" => command_of(Image, 0x9b4f8a),
        "mutt" | "neomutt" | "aerc" | "himalaya" => command_of(Mail, 0x3b6fae),
        "irssi" | "weechat" | "gurk" => command_of(Message, 0x5a55c4),
        "newsboat" => known("Newsboat", Document, 0xc77f28),
        "adb" | "scrcpy" => command_of(Phone, 0x4f8a3c),
        "bc" | "qalc" | "dc" => command_of(Calculator, 0x5b6470),
        "tree" | "eza" | "ls" => command_of(Tree, 0x3f7f5a),
        "nethack" | "2048" | "bastet" => command_of(Game, 0xa34a7a),
        "w3m" | "lynx" => command_of(Globe, 0x3b71a3),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_by_any_of_its_commands() {
        let name = |command| find(command).unwrap().name;
        assert_eq!(name("grok-build"), Some("Grok"));
        assert_eq!(name("delta"), Some("Git"));
        assert_eq!(name("DotNet"), Some(".NET"));
        assert_eq!(name("cursor-agent"), Some("Cursor"));
        assert_eq!(name("btop"), None);
        assert_eq!(find("something-else"), None);
    }
}
