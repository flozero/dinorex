//! What the user reads: the live screen, or in copy mode a copy of it that stands still.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rex_client::{StreamSize, StreamTheme};

use crate::Result;
use crate::copy::{CopyAction, CopyMode};
use crate::frame::Frame;
use crate::place::Toward;
use crate::router::Situation;
use crate::screen::{Screen, ScrollTo};
use crate::search::{Progress, Start};
use crate::selection::{Position, Press, cell_at};

pub(crate) struct Reader {
    pub live: Screen,
    copy: Option<CopyMode>,
    /// Kept for the next screen that is shown.
    search: Arc<str>,
}

impl Reader {
    pub fn new(live: Screen) -> Self {
        Reader {
            live,
            copy: None,
            search: Arc::default(),
        }
    }

    /// The server sent the terminal again. Copy mode goes on.
    pub fn replace(&mut self, live: Screen) -> Result<()> {
        self.live = live;
        self.live.start_search(&self.search, Start::Quiet)
    }

    pub fn shown(&self) -> &Screen {
        self.copy.as_ref().map_or(&self.live, |copy| &copy.screen)
    }

    /// Packs a part of the history. Says whether there is more to do.
    pub fn pack(&mut self) -> Result<bool> {
        let copy = self.copy.as_mut();
        let copy = copy.map_or(Ok(false), |copy| copy.screen.pack())?;
        Ok(self.live.pack()? || copy)
    }

    pub fn is_copying(&self) -> bool {
        self.copy.is_some()
    }

    pub fn enter_copy_mode(&mut self) -> Result<()> {
        if self.copy.is_none() {
            let mut copy = CopyMode::new(&self.live)?;
            copy.search(&self.search)?;
            self.copy = Some(copy);
        }
        Ok(())
    }

    /// The live screen is where it was.
    pub fn leave_copy_mode(&mut self) -> Result<()> {
        self.copy = None;
        self.live.start_search(&self.search, Start::Quiet)
    }

    pub fn copy(&mut self, action: CopyAction) -> Result<()> {
        match &mut self.copy {
            Some(copy) => copy.act(action),
            None => Ok(()),
        }
    }

    pub fn frame(&mut self) -> Result<Frame> {
        match &mut self.copy {
            Some(copy) => copy.frame(),
            None => self.live.frame(),
        }
    }

    pub fn animate(&mut self, now: Duration) -> Result<Option<Duration>> {
        match &mut self.copy {
            Some(copy) => copy.screen.animate(now),
            None => self.live.animate(now),
        }
    }

    pub fn situation(&self) -> Result<Situation> {
        match &self.copy {
            Some(copy) => copy.situation(),
            None => self.live.situation(),
        }
    }

    pub fn resize(&mut self, size: &StreamSize) -> Result<()> {
        if let Some(copy) = &mut self.copy {
            copy.resize(size)?;
        }
        self.live.resize(size)
    }

    pub fn set_theme(&mut self, theme: &StreamTheme) -> Result<()> {
        if let Some(copy) = &mut self.copy {
            copy.screen.set_theme(theme)?;
        }
        self.live.set_theme(theme)
    }

    pub fn press(&mut self, at: Position, press: Press, now: Duration) -> Result<()> {
        if let Some(copy) = &mut self.copy {
            let cell = cell_at(&copy.screen.terminal, at, copy.screen.shift())?;
            copy.point_at(cell.y, cell.x)?;
        }
        self.change_selection(|screen| screen.press(at, press, now))
    }

    /// Does something that can change the selection. The cursor of copy mode follows.
    pub fn change_selection(&mut self, act: impl FnOnce(&mut Screen) -> Result<()>) -> Result<()> {
        match &mut self.copy {
            Some(copy) => copy.with_mouse(act),
            None => act(&mut self.live),
        }
    }

    pub fn scroll(&mut self, to: ScrollTo) -> Result<()> {
        match &mut self.copy {
            Some(copy) => copy.scroll(to),
            None => self.live.scroll(to),
        }
    }

    pub fn jump_to_prompt(&mut self, toward: Toward) -> Result<()> {
        match &mut self.copy {
            Some(copy) => copy.jump_to_prompt(toward),
            None => self.live.jump_to_prompt(toward),
        }
    }

    pub fn search(&mut self, text: Arc<str>) -> Result<()> {
        self.search = text;
        match &mut self.copy {
            Some(copy) => copy.search(&self.search),
            None => self.live.search_from_selection(&self.search),
        }
    }

    pub fn go_to_match(&mut self, toward: Toward) {
        match &mut self.copy {
            Some(copy) => copy.go_to_match(toward),
            None => self.live.go_to_match(None, toward),
        }
    }

    /// Searches for about this long. Returns true when there is something new to show.
    pub fn search_more(&mut self, time: Duration) -> Result<bool> {
        let screen = match &mut self.copy {
            Some(copy) => &mut copy.screen,
            None => &mut self.live,
        };
        let Progress::Counted { go_to } = screen.search_more(time)? else {
            return Ok(false);
        };
        match (go_to, &mut self.copy) {
            (Some(found), Some(copy)) => copy.arrive(found)?,
            (Some((first, last)), None) => self.live.show_rows(first.row, last.row)?,
            (None, _) => {}
        }
        Ok(true)
    }

    pub fn search_due(&self) -> Option<Instant> {
        self.shown().search_due()
    }
}
