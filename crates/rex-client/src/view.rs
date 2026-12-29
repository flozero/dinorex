//! A session as the server describes it: windows, layers, splits and blocks.

use serde::{Deserialize, Deserializer, Serialize};

use crate::ids::*;

pub const TERMINAL_CREATOR: &str = "com.superlogical.terminal";
pub const SHELL_FLAVOR: &str = "com.superlogical.terminal.shell";

/// A place in a window, as fractions of the window's width and height.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(from = "[f64; 4]", into = "[f64; 4]")]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const FULL: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };
}

impl From<[f64; 4]> for Rect {
    fn from([x, y, w, h]: [f64; 4]) -> Self {
        Rect { x, y, w, h }
    }
}

impl From<Rect> for [f64; 4] {
    fn from(rect: Rect) -> Self {
        [rect.x, rect.y, rect.w, rect.h]
    }
}

/// `Horizontal` puts the two parts side by side, `Vertical` one above the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Horizontal,
    Vertical,
}

impl<'de> Deserialize<'de> for Direction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The protocol asks to draw an unknown direction as horizontal.
        let name = String::deserialize(deserializer)?;
        Ok(match name.as_str() {
            "vertical" => Direction::Vertical,
            _ => Direction::Horizontal,
        })
    }
}

/// `Before` is left or above, `After` is right or below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Session {
    #[serde(rename = "session_id")]
    pub id: SessionId,
    #[serde(default)]
    pub label: String,
    pub revision: u64,
    #[serde(rename = "active_window_id")]
    pub active_window: Option<WindowId>,
    /// The tabs, in order.
    #[serde(default, deserialize_with = "or_default")]
    pub windows: Vec<Window>,
    /// This is what the server has, and will have. False while a change made here waits for its
    /// answer, or can still be undone because the server refuses what goes with it.
    #[serde(skip)]
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Window {
    #[serde(rename = "window_id")]
    pub id: WindowId,
    #[serde(default)]
    pub label: String,
    #[serde(rename = "focused_block_id")]
    pub focused_block: Option<BlockId>,
    /// The focused block, when it is zoomed. If it is not `tiled_zoomed_block`, it belongs to a
    /// floating layer: draw it in front of everything.
    #[serde(rename = "zoomed_block_id")]
    pub zoomed_block: Option<BlockId>,
    /// The zoomed block of the tiled layer: draw it behind the floating layers.
    #[serde(rename = "tiled_zoomed_block_id")]
    pub tiled_zoomed_block: Option<BlockId>,
    /// Back to front. The first one is the tiled layer.
    #[serde(default, deserialize_with = "or_default")]
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Layer {
    #[serde(rename = "layer_id")]
    pub id: LayerId,
    pub kind: String,
    pub bounds: Rect,
    pub state: Option<String>,
    pub layout: Option<Node>,
    #[serde(default, deserialize_with = "or_default")]
    pub blocks: Vec<Block>,
}

/// A node of a layout: one block, or a split in two.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "RawNode")]
pub struct Node {
    pub rect: Rect,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Block(BlockId),
    Split(Box<Split>),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Split {
    #[serde(rename = "split_id")]
    pub id: SplitId,
    pub direction: Direction,
    /// The share of `before`, between 0 and 1.
    pub ratio: f64,
    pub before: Node,
    pub after: Node,
}

#[derive(Deserialize)]
struct RawNode {
    rect: Rect,
    block_id: Option<BlockId>,
    split: Option<Box<Split>>,
}

impl TryFrom<RawNode> for Node {
    type Error = &'static str;

    fn try_from(raw: RawNode) -> Result<Self, Self::Error> {
        let content = match (raw.split, raw.block_id) {
            (Some(split), _) => Content::Split(split),
            (None, Some(block)) => Content::Block(block),
            (None, None) => return Err("a layout node with neither a block nor a split"),
        };
        Ok(Node {
            rect: raw.rect,
            content,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Block {
    #[serde(rename = "block_id")]
    pub id: BlockId,
    #[serde(default)]
    pub label: String,
    #[serde(default, rename = "creator_name")]
    pub creator: String,
    #[serde(default)]
    pub flavor: String,
    /// The machine the block runs on. Same as the server's: the block sees our files.
    pub host_id: Option<String>,
    pub host: Option<String>,
    /// The client whose size and theme the block follows.
    pub owner: Option<ClientId>,
    /// Set while the block cannot be used. Keep its pane and show the message.
    pub availability: Option<Availability>,
    pub ui: Option<Vec<String>>,
    #[serde(default)]
    pub drag: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub drop: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Availability {
    pub state: String,
    pub reason: String,
    #[serde(default)]
    pub message: String,
    pub retry_at: Option<String>,
}

impl Session {
    pub fn window(&self, id: &WindowId) -> Option<&Window> {
        self.windows.iter().find(|window| window.id == *id)
    }

    pub fn active(&self) -> Option<&Window> {
        self.window(self.active_window.as_ref()?)
    }

    pub fn window_of(&self, block: &BlockId) -> Option<&Window> {
        self.windows
            .iter()
            .find(|window| window.block(block).is_some())
    }

    pub fn block(&self, id: &BlockId) -> Option<&Block> {
        self.window_of(id)?.block(id)
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.windows.iter().flat_map(Window::blocks)
    }
}

impl Window {
    /// The label someone chose, or `None` for the default one, made from the window's id.
    pub fn custom_label(&self) -> Option<&str> {
        (self.label != default_label("Window", self.id.as_str())).then_some(&self.label)
    }

    pub fn tiled(&self) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.is_tiled())
    }

    pub fn block(&self, id: &BlockId) -> Option<&Block> {
        self.blocks().find(|block| block.id == *id)
    }

    /// Every block: the layout first, then the floating layers from back to front.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.layers.iter().flat_map(|layer| &layer.blocks)
    }
}

impl Layer {
    pub fn is_tiled(&self) -> bool {
        self.kind == "tiled"
    }

    pub fn is_minimized(&self) -> bool {
        self.state.as_deref() == Some(crate::layers::MINIMIZED)
    }

    pub fn contains(&self, block: &BlockId) -> bool {
        self.blocks.iter().any(|other| other.id == *block)
    }
}

impl Block {
    /// True when the block is drawn as a terminal, whatever made it.
    pub fn is_terminal(&self) -> bool {
        match &self.ui {
            Some(kinds) => kinds.iter().any(|kind| kind == "terminal"),
            // Older servers do not send `ui`.
            None => self.creator == TERMINAL_CREATOR,
        }
    }
}

/// The label the server gives when nobody chose one, such as `Window 89abcdef`.
pub(crate) fn default_label(kind: &str, id: &str) -> String {
    let start = id.len().saturating_sub(8);
    format!("{kind} {}", id.get(start..).unwrap_or(id))
}

/// The server writes an empty list as `null`.
pub(crate) fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}
