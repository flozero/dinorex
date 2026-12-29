//! Jumps between the prompts of a shell that marks them (OSC 133).

use ghostty_vt::Terminal;
use ghostty_vt::screen::RowSemanticPrompt;

use crate::Result;
use crate::place::{Place, Toward};

/// The row of the first prompt above or below a row.
pub(crate) fn next_prompt(terminal: &Terminal, row: u32, toward: Toward) -> Result<Option<u32>> {
    let total = terminal.total_rows()? as u32;
    let mut rows: Box<dyn Iterator<Item = u32>> = match toward {
        Toward::Older => Box::new((0..row.min(total)).rev()),
        Toward::Newer => Box::new(row.saturating_add(1)..total),
    };
    rows.find(|row| starts_prompt(terminal, *row).unwrap_or(false))
        .map_or(Ok(None), |row| Ok(Some(row)))
}

fn starts_prompt(terminal: &Terminal, row: u32) -> Result<bool> {
    let row = Place::new(row, 0).cell(terminal)?.row()?;
    // A long prompt goes on in the next row.
    Ok(row.semantic_prompt()? == RowSemanticPrompt::Prompt && !row.is_wrap_continuation()?)
}
