//! What the caller asks for.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::ids::*;
use crate::layout::Anchor;
use crate::view::{Block, Direction, SHELL_FLAVOR, Side};

/// A block to create.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockSpec {
    /// Such as `com.superlogical.terminal.shell`. The server lists them: `block_creator.list`.
    pub flavor: String,
    /// The options of that flavor.
    pub options: Map<String, Value>,
    pub label: Option<String>,
    /// The id of a [`crate::KnownHost`]. `None`: the computer of the server.
    pub host: Option<String>,
}

impl BlockSpec {
    pub fn new(flavor: &str) -> Self {
        BlockSpec {
            flavor: flavor.to_owned(),
            options: Map::new(),
            label: None,
            host: None,
        }
    }

    /// The user's shell.
    pub fn shell() -> Self {
        Self::new(SHELL_FLAVOR)
    }

    /// The user's shell, running one command.
    pub fn command(command: &[&str]) -> Self {
        let mut spec = Self::shell();
        spec.options.insert("command".into(), json!(command));
        spec
    }

    /// Where the shell starts.
    pub fn in_folder(mut self, folder: &str) -> Self {
        self.options.insert("cwd".into(), folder.into());
        self
    }

    /// Runs it on another computer, while it stays in the session.
    pub fn on_host(mut self, host: &str) -> Self {
        self.host = Some(host.to_owned());
        self
    }

    /// Sets a variable of its environment.
    pub fn with_env(mut self, name: &str, value: &str) -> Self {
        let env = self.options.entry("env").or_insert_with(|| json!({}));
        env[name] = value.into();
        self
    }

    /// Starts the terminal at its real size, so the program does not draw twice.
    pub fn sized(mut self, size: TermSize) -> Self {
        self.options.insert("size".into(), json!(size));
        self
    }

    pub(crate) fn to_layout(&self) -> Value {
        let mut block = json!({"flavor": self.flavor});
        if !self.options.is_empty() {
            block["options"] = self.options.clone().into();
        }
        if let Some(label) = &self.label {
            block["label"] = label.as_str().into();
        }
        if let Some(host) = &self.host {
            block["host"] = host.as_str().into();
        }
        json!({ "block": block })
    }

    /// The block to show until the server sends the real one.
    pub(crate) fn stand_in(&self, id: BlockId, owner: Option<ClientId>) -> Block {
        let (creator, name) = self.flavor.rsplit_once('.').unwrap_or(("", &self.flavor));
        Block {
            id,
            label: self.label.clone().unwrap_or_else(|| name.to_owned()),
            creator: creator.to_owned(),
            flavor: self.flavor.clone(),
            host_id: None,
            host: None,
            owner,
            availability: None,
            ui: None,
            drag: false,
            drop: Vec::new(),
        }
    }
}

/// A pane to create beside another one.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSplit {
    pub anchor: Anchor,
    pub direction: Direction,
    pub side: Side,
    /// The share of the left or top part.
    pub ratio: f64,
    pub block: BlockSpec,
    pub focus: bool,
}

/// The size of a terminal, in cells, and of one cell, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TermSize {
    pub columns: u16,
    pub rows: u16,
    pub cell_width_px: u16,
    pub cell_height_px: u16,
}

/// The default colors of a terminal, each written `RRGGBB`. Empty means the built-in one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Theme {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    /// Changes to the 256 colors, each written `index=RRGGBB`.
    pub palette: Vec<String>,
    /// `light` or `dark`. Empty: the terminal decides from the background.
    pub scheme: String,
}
