//! Finds a text in the whole terminal. Ghostty does the work: it reads through wrapped lines, and
//! small and capital letters are the same from A to Z only.
//!
//! There are two searches. The one of the rows in view is made again for each frame, so the marks
//! are always on their text. The one of everything goes on in small steps between the parts of the
//! output, and is made again from time to time while there is output.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::Terminal;
use ghostty_vt::screen::TrackedGridRef;
use ghostty_vt::search::{Search, Status};
use ghostty_vt::selection::Selection;
use ghostty_vt::terminal::{PointCoordinate, PointSpace};

use crate::Result;
use crate::frame::Line;
use crate::place::{Place, Toward, end_column};

/// How often the matches are counted again while there is output.
const COUNT_AGAIN: Duration = Duration::from_millis(50);
/// With many matches a count takes longer. It must leave the thread to the output most of the time.
const REST: u32 = 10;

/// What is known about a search, for the find bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// The text it is about: an older one while the new one is still searched.
    pub text: Arc<str>,
    pub total: usize,
    /// The match that is chosen, counted from 1, the newest. `None` without a match, or in copy
    /// mode until the user goes to one.
    pub current: Option<usize>,
}

/// A match in a line of a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub columns: Range<u16>,
    /// It is the chosen one.
    pub current: bool,
}

/// What a step of the search gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Searching,
    /// `go_to`: the first and the last cell of the match to show, if one was wanted.
    Counted {
        go_to: Option<(Place, Place)>,
    },
}

/// How a new search starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// Goes to the newest match, or to the one that is already chosen.
    AtNewest,
    /// Chooses the newest match, but leaves the view where it is.
    Quiet,
    /// Only marks the matches.
    Unchosen,
}

pub(crate) struct Searcher {
    text: Arc<str>,
    whole: Search,
    is_whole: bool,
    start: Start,
    /// Where to go once everything is searched.
    wanted: Option<(Option<Place>, Toward)>,
    current: Option<Current>,
    found: Option<Found>,
    /// There was output since the last count.
    is_old: bool,
    counted: Instant,
    /// How long it took.
    cost: Duration,
}

/// The chosen match. It follows its text through output and new sizes.
struct Current {
    start: TrackedGridRef,
    end: TrackedGridRef,
    screen: ghostty_vt::screen::Screen,
}

/// The first and the last cell of a match, in one of the spaces of Ghostty. `None` for one that is
/// before the start of the space.
type Ends = (Option<PointCoordinate>, Option<PointCoordinate>);

impl Searcher {
    pub fn new(terminal: &Terminal) -> Result<Self> {
        Ok(Searcher {
            text: Arc::default(),
            whole: Search::new(terminal)?,
            is_whole: true,
            start: Start::Unchosen,
            wanted: None,
            current: None,
            found: None,
            is_old: false,
            counted: Instant::now(),
            cost: Duration::ZERO,
        })
    }

    pub fn is_on(&self) -> bool {
        !self.text.is_empty()
    }

    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref()
    }

    /// Looks for another text, or for nothing if it is empty.
    pub fn set_text(&mut self, terminal: &Terminal, text: &Arc<str>, start: Start) -> Result<()> {
        self.start = start;
        if self.text == *text {
            self.is_old = true;
            return Ok(());
        }
        self.text = text.clone();
        self.whole.set_needle(terminal, Some(text))?;
        self.is_whole = !self.is_on();
        self.wanted = None;
        self.current = None;
        if !self.is_on() {
            self.found = None;
        }
        Ok(())
    }

    /// Makes this match the current one, before the first count.
    pub fn choose(&mut self, terminal: &Terminal, found: &Selection) -> Result<()> {
        let ends = Place::of(terminal, &found.start())?.zip(Place::of(terminal, &found.end())?);
        if let Some((start, end)) = ends {
            let ends = (start.min(end), start.max(end));
            self.current = Some(Current::new(terminal, ends)?);
        }
        Ok(())
    }

    /// The text of the terminal changed.
    pub fn output_came(&mut self) {
        self.is_old = true;
    }

    /// When to call [`Searcher::work`]. `None`: there is nothing to do.
    pub fn due(&self) -> Option<Instant> {
        if !self.is_whole || self.wanted.is_some() {
            return Some(self.counted);
        }
        let rest = COUNT_AGAIN.max(self.cost * REST);
        (self.is_on() && self.is_old).then(|| self.counted + rest)
    }

    /// Searches a bit more, for about this long, when it is [`Searcher::due`].
    pub fn work(&mut self, terminal: &Terminal, time: Duration) -> Result<Progress> {
        let start = Instant::now();
        while !self.is_whole {
            match self.whole.status()? {
                Status::Running => drop(self.whole.tick()?),
                Status::FeedRequired => self.whole.feed(terminal)?,
                Status::Complete => {
                    self.is_whole = true;
                    self.is_old = true;
                }
            }
            if start.elapsed() > time {
                return Ok(Progress::Searching);
            }
        }
        self.count(terminal)
    }

    /// Goes to the next match from a place, and around the end. Without a place it goes from the
    /// current match.
    pub fn go(&mut self, from: Option<Place>, toward: Toward) {
        if self.is_on() {
            self.wanted = Some((from, toward));
        }
    }

    fn count(&mut self, terminal: &Terminal) -> Result<Progress> {
        let start = Instant::now();
        // Without this, matches could point to rows that are gone.
        self.whole.feed(terminal)?;
        if self.whole.status()? != Status::Complete {
            // Another size: Ghostty starts over.
            self.is_whole = false;
            return Ok(Progress::Searching);
        }
        self.is_old = false;
        let matches = self.whole.matches(terminal)?;
        let list = Matches {
            terminal,
            matches: &matches,
        };
        let here = self.current_place(terminal)?;
        let (index, go) = match self.wanted.take() {
            _ if matches.is_empty() => (None, false),
            Some((from, toward)) => (Some(list.next(from.or(here), toward)?), true),
            None => match (here, self.start) {
                (Some(here), start) => (Some(list.nearest(here)?), start == Start::AtNewest),
                (None, Start::Unchosen) => (None, false),
                (None, start) => (Some(0), start == Start::AtNewest),
            },
        };
        // Only the first match of a search moves the view by itself.
        if self.start == Start::AtNewest {
            self.start = Start::Quiet;
        }
        let ends = index.map(|index| list.ends(index)).transpose()?;
        self.current = ends.map(|ends| Current::new(terminal, ends)).transpose()?;
        self.found = Some(Found {
            text: self.text.clone(),
            total: matches.len(),
            current: index.map(|index| index + 1),
        });
        self.counted = Instant::now();
        self.cost = self.counted - start;
        Ok(Progress::Counted {
            go_to: ends.filter(|_| go),
        })
    }

    fn current_place(&self, terminal: &Terminal) -> Result<Option<Place>> {
        match &self.current {
            Some(current) if current.screen == terminal.active_screen()? => {
                Ok(current.start.point(PointSpace::Screen)?.map(Place::from))
            }
            _ => Ok(None),
        }
    }

    /// Puts the matches in the lines of a frame.
    pub fn mark(&mut self, terminal: &Terminal, columns: u16, lines: &mut [Line]) -> Result<()> {
        if !self.is_on() {
            return Ok(());
        }
        // A new one that is never asked to go on only reads the pages in view. An older one would
        // also read all that was written since.
        let mut in_view = Search::new(terminal)?;
        in_view.set_needle(terminal, Some(&self.text))?;
        in_view.feed(terminal)?;
        let current = match &self.current {
            Some(current) if current.screen == terminal.active_screen()? => (
                current.start.point(PointSpace::Viewport)?,
                current.end.point(PointSpace::Viewport)?,
            ),
            _ => (None, None),
        };
        for found in in_view.viewport_matches(terminal)? {
            let ends: Ends = (
                terminal.point_from_grid_ref(&found.start(), PointSpace::Viewport)?,
                terminal.point_from_grid_ref(&found.end(), PointSpace::Viewport)?,
            );
            let Some(end) = ends.1 else {
                continue;
            };
            let start = ends.0.unwrap_or(PointCoordinate { x: 0, y: 0 });
            for row in start.y..=end.y {
                let Some(line) = lines.get_mut(row as usize) else {
                    break;
                };
                let first = if row == start.y { start.x } else { 0 };
                let last = if row == end.y {
                    end_column(&found.end(), end.x)?
                } else {
                    columns
                };
                line.matches.push(Match {
                    columns: first..last,
                    current: ends == current,
                });
            }
        }
        Ok(())
    }
}

impl Current {
    fn new(terminal: &Terminal, (start, end): (Place, Place)) -> Result<Self> {
        Ok(Current {
            start: terminal.track_grid_ref(start.point())?,
            end: terminal.track_grid_ref(end.point())?,
            screen: terminal.active_screen()?,
        })
    }
}

/// All the matches, the newest first. There is at least one.
struct Matches<'t, 'm> {
    terminal: &'t Terminal,
    matches: &'m [Selection<'t>],
}

impl Matches<'_, '_> {
    fn ends(&self, index: usize) -> Result<(Place, Place)> {
        let found = &self.matches[index];
        let start = Place::of(self.terminal, &found.start())?.unwrap_or_default();
        let end = Place::of(self.terminal, &found.end())?.unwrap_or_default();
        Ok((start, end))
    }

    /// How many matches start after a place.
    fn count_after(&self, place: Place) -> usize {
        self.matches.partition_point(|found| {
            let start = Place::of(self.terminal, &found.start());
            start.is_ok_and(|start| start > Some(place))
        })
    }

    fn starts_at(&self, index: usize, place: Place) -> Result<bool> {
        Ok(index < self.matches.len() && self.ends(index)?.0 == place)
    }

    fn next(&self, from: Option<Place>, toward: Toward) -> Result<usize> {
        let last = self.matches.len() - 1;
        let Some(from) = from else {
            return Ok(match toward {
                Toward::Older => 0,
                Toward::Newer => last,
            });
        };
        let after = self.count_after(from);
        Ok(match toward {
            Toward::Newer => after.checked_sub(1).unwrap_or(last),
            Toward::Older => {
                let older = after + usize::from(self.starts_at(after, from)?);
                if older > last { 0 } else { older }
            }
        })
    }

    /// The match at a place. If it is not there any more, the one before.
    fn nearest(&self, place: Place) -> Result<usize> {
        Ok(self.count_after(place).min(self.matches.len() - 1))
    }
}
