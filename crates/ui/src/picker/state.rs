//! An open page: what is typed in it, what is found, selected and ticked. It draws nothing.

use super::list::{Content, List, Move};
use super::search::{Marks, Place, Search};
use super::{Heading, Item, Mode, Page, Section, Sizes};
use crate::CALM;
use gpui::{Pixels, ScrollHandle, SharedString};
use std::collections::HashSet;
use std::time::Instant;

/// How to bring the selected row into view, once the height of the list is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    Nearest,
    Center,
}

pub struct PageState {
    pub page: Page,
    pub typed: SharedString,
    pub list: List,
    /// A row of the list. `None` only when no row can be selected.
    pub selected: Option<usize>,
    pub reveal: Option<Reveal>,
    pub scroll: ScrollHandle,
    /// Why the typed text cannot be confirmed.
    pub invalid: Option<SharedString>,
    ticked: HashSet<SharedString>,
    search: Search,
    sizes: Sizes,
    /// Whether the user chose the selected row, and not only typed.
    moved: bool,
    /// The last key on a page that has opened by itself, until the first [`CALM`].
    hurried: Option<Instant>,
}

/// A row by what it shows. Its index can be the one of another row when the items change.
#[derive(Clone, Debug, PartialEq)]
pub enum RowId {
    Item(SharedString),
    Typed,
}

impl PageState {
    pub fn new(page: Page, sizes: Sizes) -> Self {
        let checked = page.sections.iter().flat_map(|section| &section.items);
        let checked = checked.filter(|item| item.checked);
        let mut state = Self {
            typed: page.text.clone(),
            list: List::default(),
            selected: None,
            reveal: None,
            scroll: ScrollHandle::new(),
            invalid: None,
            ticked: checked.map(|item| item.id.clone()).collect(),
            search: Search::new(&page.sections),
            sizes,
            moved: false,
            hurried: page.unasked.then(Instant::now),
            page,
        };
        state.fill();
        state.selected = state.list.first();
        if state.page.starts_on_checked {
            state.select_checked();
        }
        state
    }

    fn select_checked(&mut self) {
        let is_checked = |content: &Content| self.item(content).is_some_and(|item| item.checked);
        let mut rows = self.list.rows.iter();
        if let Some(index) = rows.position(|row| is_checked(&row.content)) {
            self.selected = Some(index);
            self.reveal = Some(Reveal::Center);
        }
    }

    pub fn type_text(&mut self, text: SharedString) {
        self.typed = text;
        self.invalid = None;
        self.moved = false;
        self.fill();
        self.selected = self.list.first();
        self.reveal = Some(Reveal::Nearest);
    }

    pub fn update(&mut self, mut page: Page) {
        // The rows are still about the old items.
        std::mem::swap(&mut page.sections, &mut self.page.sections);
        let sections = std::mem::replace(&mut self.page, page).sections;
        self.set_sections(sections);
    }

    /// Takes new items. The selection stays on its item, except that the best match for a typed
    /// text is still the one selected until the user moves.
    pub fn set_sections(&mut self, sections: Vec<Section>) {
        let kept = self.selected.and_then(|index| self.identity(index));
        let index = self.selected.unwrap_or(0);
        self.search = Search::new(&sections);
        self.page.sections = sections;
        self.fill();

        let follows_best = !self.moved && !self.typed.trim().is_empty();
        let same = kept.filter(|_| !follows_best);
        let same = same.and_then(|kept| self.find(&kept));
        self.selected = match same {
            Some(row) => Some(row),
            None if follows_best => self.list.first(),
            None => self.list.nearest(index),
        };
        if self.selected != Some(index) {
            self.reveal = Some(Reveal::Nearest);
        }
    }

    /// Whether the search gives nothing to choose.
    pub fn is_empty(&self) -> bool {
        self.list.rows.is_empty()
    }

    fn fill(&mut self) {
        let sizes = self.sizes;
        let mut list = List::new(sizes.inset);
        let typed = if self.page.searched { "" } else { &self.typed };
        let mut section = None;
        let is_with_text = |section: &Section| section.heading == Heading::WithText;
        for place in self.search.find(typed) {
            if is_with_text(&self.page.sections[place.0]) {
                continue;
            }
            if section != Some(place.0) {
                section = Some(place.0);
                match &self.page.sections[place.0].heading {
                    Heading::Text(title) => {
                        list.push(Content::Heading(title.clone()), sizes.heading)
                    }
                    Heading::Line if !list.rows.is_empty() => list.push(Content::Line, sizes.line),
                    Heading::Line | Heading::None | Heading::WithText => {}
                }
            }
            let height = match self.item_at(place).subtitle {
                Some(_) => sizes.row_with_subtitle,
                None => sizes.row,
            };
            list.push(Content::Item(place), height);
        }
        let has_text = !self.typed.trim().is_empty();
        let confirms = match self.page.mode {
            Mode::One | Mode::Several { .. } => false,
            Mode::Text { .. } => true,
            Mode::OneOrText { .. } => has_text,
        };
        if confirms {
            list.push(Content::Typed, sizes.row);
        }
        if has_text {
            let sections = self.page.sections.iter().enumerate();
            for (place, section) in sections.filter(|(_, section)| is_with_text(section)) {
                for item in 0..section.items.len() {
                    list.push(Content::Item((place, item)), sizes.row);
                }
            }
        }
        self.list = list;
    }

    fn item_at(&self, (section, index): Place) -> &Item {
        &self.page.sections[section].items[index]
    }

    pub fn item(&self, content: &Content) -> Option<&Item> {
        match content {
            Content::Item(place) => Some(self.item_at(*place)),
            _ => None,
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.item(&self.list.rows[self.selected?].content)
    }

    fn identity(&self, index: usize) -> Option<RowId> {
        match &self.list.rows[index].content {
            Content::Typed => Some(RowId::Typed),
            content => Some(RowId::Item(self.item(content)?.id.clone())),
        }
    }

    /// Where this row is now.
    pub fn find(&self, row: &RowId) -> Option<usize> {
        let mut rows = self.list.rows.iter();
        rows.position(|other| match row {
            RowId::Item(id) => self.item(&other.content).is_some_and(|item| item.id == *id),
            RowId::Typed => other.content == Content::Typed,
        })
    }

    pub fn marks(&mut self, place: Place) -> Marks {
        if self.page.searched {
            return Marks::default();
        }
        let item = &self.page.sections[place.0].items[place.1];
        self.search.marks(place, item)
    }

    /// Call it for each key. True while the keys may still be for what the user did before the page
    /// opened by itself.
    pub fn is_hurried(&mut self) -> bool {
        let is_calm = |last: &Instant| last.elapsed() > CALM;
        self.hurried = self.hurried.filter(|last| !is_calm(last));
        self.hurried = self.hurried.map(|_| Instant::now());
        self.hurried.is_some()
    }

    pub fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.moved = true;
    }

    pub fn move_by(&mut self, by: Move, viewport: Pixels) {
        let moved = |from| self.list.moved(from, by, viewport);
        if let Some(index) = self.selected.and_then(moved) {
            self.select(index);
            self.reveal = Some(Reveal::Nearest);
        }
    }

    /// The row that Ctrl+`number` chooses: the items that show a number, in the order of the rows.
    pub fn numbered(&self, number: usize) -> Option<usize> {
        let rows = self.list.rows.iter().enumerate();
        let numbered = rows.filter(|(_, row)| self.shows_number(&row.content));
        numbered.map(|(index, _)| index).nth(number.checked_sub(1)?)
    }

    pub fn number_of(&self, index: usize) -> Option<usize> {
        let rows = &self.list.rows;
        if !self.shows_number(&rows[index].content) {
            return None;
        }
        let shown = rows.iter().take(index + 1);
        // Later rows have no number, and need no count.
        let count = shown
            .filter(|row| self.shows_number(&row.content))
            .take(10)
            .count();
        (count < 10).then_some(count)
    }

    fn shows_number(&self, content: &Content) -> bool {
        let is_free =
            |item: &Item| item.shortcut.is_none() && item.disabled.is_none() && !item.opens_page;
        self.page.numbered && self.item(content).is_some_and(is_free)
    }

    pub fn has_ticks(&self) -> bool {
        matches!(self.page.mode, Mode::Several { .. })
    }

    pub fn is_ticked(&self, item: &Item) -> bool {
        self.ticked.contains(&item.id)
    }

    pub fn toggle_tick(&mut self, id: SharedString) {
        if !self.ticked.remove(&id) {
            self.ticked.insert(id);
        }
    }

    /// The ticked items, also those that the typed text hides, in the order of the page.
    pub fn ticked(&self) -> Vec<SharedString> {
        let items = self.page.sections.iter().flat_map(|section| &section.items);
        let ticked = items.filter(|item| self.is_ticked(item));
        ticked.map(|item| item.id.clone()).collect()
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
