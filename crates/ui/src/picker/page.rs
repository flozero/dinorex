//! What a caller gives to a picker: pages of plain data.

use crate::{Icon, Tile};
use gpui::SharedString;

/// What is drawn before the title of a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ItemIcon {
    Icon(Icon),
    Program(Tile),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique in its page. The selection and the ticks follow it when the items change.
    pub id: SharedString,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    /// A few words on the right, such as a state and an age.
    pub detail: Option<SharedString>,
    /// Found by the search, but not shown.
    pub keywords: SharedString,
    pub icon: Option<ItemIcon>,
    pub shortcut: Option<SharedString>,
    /// The current choice, or one that is ticked when the page opens.
    pub checked: bool,
    /// A dot after the title: something in there waits for the user.
    pub marked: bool,
    /// Shows a `>`.
    pub opens_page: bool,
    /// Why it cannot be chosen now.
    pub disabled: Option<SharedString>,
    /// What Tab writes in the field. When it starts with the typed text, the rest is shown after
    /// it.
    pub completion: Option<SharedString>,
}

impl Item {
    /// About how much its row has to show.
    pub(super) fn length(&self) -> usize {
        let length = |text: &Option<SharedString>| text.as_ref().map_or(0, |text| text.len());
        let texts = self.title.len().max(length(&self.subtitle));
        texts + length(&self.detail) + length(&self.shortcut)
    }

    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            detail: None,
            keywords: SharedString::default(),
            icon: None,
            shortcut: None,
            checked: false,
            marked: false,
            opens_page: false,
            disabled: None,
            completion: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn keywords(mut self, keywords: impl Into<SharedString>) -> Self {
        self.keywords = keywords.into();
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(ItemIcon::Icon(icon));
        self
    }

    pub fn program(mut self, tile: Tile) -> Self {
        self.icon = Some(ItemIcon::Program(tile));
        self
    }

    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn marked(mut self, marked: bool) -> Self {
        self.marked = marked;
        self
    }

    pub fn opens_page(mut self) -> Self {
        self.opens_page = true;
        self
    }

    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    pub fn completion(mut self, text: impl Into<SharedString>) -> Self {
        self.completion = Some(text.into());
        self
    }
}

/// How a section is separated from the one above it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Heading {
    #[default]
    None,
    Line,
    Text(SharedString),
    /// Under the row of the typed text, for other things to do with it: only while there is one,
    /// whatever it is.
    WithText,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub heading: Heading,
    pub items: Vec<Item>,
}

impl Section {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            heading: Heading::None,
            items,
        }
    }

    pub fn titled(title: impl Into<SharedString>, items: Vec<Item>) -> Self {
        Self {
            heading: Heading::Text(title.into()),
            items,
        }
    }

    /// See [`Heading::WithText`].
    pub fn with_text(items: Vec<Item>) -> Self {
        Self {
            heading: Heading::WithText,
            items,
        }
    }

    /// With a line above it.
    pub fn after_line(items: Vec<Item>) -> Self {
        Self {
            heading: Heading::Line,
            items,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    One,
    /// Enter ticks and Ctrl+Enter confirms. The label of the confirmation is followed by the count.
    Several { confirm: SharedString },
    /// Only text. The label is on the row that confirms it.
    Text { confirm: SharedString },
    /// An item, or the typed text, which gets a row of its own after the items.
    OneOrText { confirm: SharedString },
}

/// Something else than Enter to do with the selected item.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: SharedString,
    pub label: SharedString,
    /// As GPUI writes them, such as `ctrl-enter`. If it ends with `enter`, a click with these
    /// modifiers does the same. `backspace` only acts when nothing is typed.
    pub keys: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// Unique among the open pages. Every event says which page it is about.
    pub id: SharedString,
    /// Shown as a chip in the field.
    pub title: Option<SharedString>,
    pub placeholder: SharedString,
    pub mode: Mode,
    /// Parts of what the page can show, with a pill for each under the field. Ctrl+1 to 9 choose one.
    pub scopes: Vec<SharedString>,
    /// The one that is shown.
    pub scope: usize,
    pub sections: Vec<Section>,
    /// What the field has when the page opens. It is selected, so that typing replaces it.
    pub text: SharedString,
    /// Items are still coming.
    pub loading: bool,
    /// Shown when nothing is found.
    pub empty: Option<SharedString>,
    /// The items are already those of the typed text: the picker shows them all, in their order.
    pub searched: bool,
    /// Opens on the checked item instead of the first one.
    pub starts_on_checked: bool,
    /// Sends `Previewed` when the selection changes.
    pub previews: bool,
    /// Ctrl+1 to 9 choose an item. Those without a shortcut of their own show it.
    pub numbered: bool,
    /// What Enter does, for the footer.
    pub enter: Option<SharedString>,
    pub actions: Vec<Action>,
    /// A few words at the bottom left, such as who asks.
    pub note: Option<SharedString>,
    /// What the page is about, in whole, under the field.
    pub message: Option<SharedString>,
    /// The typed text is a password: it is never shown.
    pub secret: bool,
    /// It opens by itself, maybe while the user types something else: Enter waits for a [`CALM`](crate::CALM).
    pub unasked: bool,
    /// With `unasked`: every key waits. What was typed for a terminal must not be an answer here.
    pub guarded: bool,
}

impl Page {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        sections: Vec<Section>,
    ) -> Self {
        Self {
            id: id.into(),
            placeholder: placeholder.into(),
            sections,
            ..Default::default()
        }
    }

    pub fn titled(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    pub fn enter(mut self, label: impl Into<SharedString>) -> Self {
        self.enter = Some(label.into());
        self
    }

    pub fn action(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        keys: &'static str,
    ) -> Self {
        self.actions.push(Action {
            id: id.into(),
            label: label.into(),
            keys,
        });
        self
    }
}
