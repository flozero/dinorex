//! Size, theme and input of a terminal.

use serde_json::json;

use crate::Result;
use crate::ids::*;
use crate::input::Input;
use crate::rex::Rex;
use crate::shared::lock;
use crate::spec::{TermSize, Theme};

impl Rex {
    /// Makes these blocks follow our size and theme.
    pub fn own_blocks(&self, session: &SessionId, blocks: &[BlockId]) -> Result<()> {
        let payload = json!({"session_id": session, "block_ids": blocks, "mode": "take"});
        self.act(session, None, "session.own_block", payload)
    }

    /// Gives these blocks back to the client that had them before.
    pub fn disown_blocks(&self, session: &SessionId, blocks: &[BlockId]) -> Result<()> {
        let payload = json!({"session_id": session, "block_ids": blocks});
        self.act(session, None, "session.disown_block", payload)
    }

    /// Asks for a size. It counts while we own the block, and the server keeps it for later.
    /// Resize the drawn terminal only when its stream says so.
    pub fn resize_terminal(
        &self,
        session: &SessionId,
        block: &BlockId,
        size: TermSize,
    ) -> Result<()> {
        self.shared.link()?;
        let block = self.known(block);
        let mut wishes = lock(&self.shared.wishes);
        let wish = wishes.entry(block.clone()).or_default();
        if wish.size == Some(size) {
            return Ok(());
        }
        wish.size = Some(size);
        drop(wishes);
        self.shared.send_size(session, &block, size);
        Ok(())
    }

    /// Asks for default colors, with the same rules as the size. The same ones are asked once.
    pub fn set_theme(&self, session: &SessionId, block: &BlockId, theme: &Theme) -> Result<()> {
        self.shared.link()?;
        let block = self.known(block);
        let mut wishes = lock(&self.shared.wishes);
        let wish = wishes.entry(block.clone()).or_default();
        if wish.theme.as_ref() == Some(theme) {
            return Ok(());
        }
        wish.theme = Some(theme.clone());
        drop(wishes);
        self.shared.send_theme(session, &block, theme);
        Ok(())
    }

    /// Sends what the user typed or did with the mouse. Inputs reach the program in the order of
    /// the calls, also between other actions.
    pub fn input(&self, session: &SessionId, block: &BlockId, input: &Input) -> Result<()> {
        let payload = json!({
            "session_id": session, "block_id": block, "event": input.to_event(),
        });
        self.act(session, None, "block.event", payload)
    }
}
