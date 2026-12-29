use super::*;
use crate::picker::Kind;
use gpui::px;

fn items(names: &[&'static str]) -> Vec<Item> {
    let items = names.iter().map(|name| Item::new(*name, *name));
    items.collect()
}

fn page(names: &[&'static str]) -> Page {
    Page::new("page", "Search…", vec![Section::new(items(names))])
}

fn open(page: Page) -> PageState {
    PageState::new(page, Kind::Palette.sizes())
}

fn selected(state: &PageState) -> &str {
    state.selected_item().map_or("", |item| &item.id)
}

#[test]
fn new_items_keep_the_selection() {
    let mut state = open(page(&["a", "b", "c"]));
    state.move_by(Move::Down, px(100.));
    state.set_sections(vec![Section::new(items(&["x", "y", "b"]))]);
    assert_eq!(selected(&state), "b");
    // Its item goes away: the row that takes its place is selected.
    state.set_sections(vec![Section::new(items(&["x", "y", "z", "t"]))]);
    assert_eq!(selected(&state), "z");
    state.set_sections(Vec::new());
    assert_eq!(state.selected, None);
    state.set_sections(vec![Section::new(items(&["late"]))]);
    assert_eq!(selected(&state), "late");
}

#[test]
fn a_page_can_lose_items() {
    let mut state = open(page(&["a", "b", "c"]));
    state.move_by(Move::Last, px(100.));
    state.update(page(&["a"]));
    assert_eq!(selected(&state), "a");
    state.update(page(&[]));
    assert_eq!(state.selected, None);
}

#[test]
fn the_best_match_stays_selected_until_the_user_moves() {
    let mut state = open(page(&["Unsplit"]));
    state.type_text("split".into());
    state.set_sections(vec![Section::new(items(&["Unsplit", "Split"]))]);
    assert_eq!(selected(&state), "Split");
    state.move_by(Move::Down, px(100.));
    state.set_sections(vec![Section::new(items(&["Unsplit", "Split", "Split It"]))]);
    assert_eq!(selected(&state), "Unsplit");
}

#[test]
fn typing_selects_the_first_row() {
    let mut state = open(page(&["Alpha", "Beta", "Gamma"]));
    state.move_by(Move::Last, px(100.));
    state.type_text("a".into());
    assert_eq!(selected(&state), "Alpha");
}

#[test]
fn a_page_can_start_on_the_checked_item() {
    let mut names = items(&["a", "b", "c"]);
    names[1].checked = true;
    let mut page = page(&[]);
    page.sections = vec![Section::new(names)];
    assert_eq!(selected(&open(page.clone())), "a");
    page.starts_on_checked = true;
    assert_eq!(selected(&open(page)), "b");
}

#[test]
fn typed_text_has_a_row_of_its_own() {
    let confirm = SharedString::from("Create");
    let choose = page(&["api"]).mode(Mode::OneOrText {
        confirm: confirm.clone(),
    });
    let mut state = open(choose);
    assert_eq!(state.list.rows.len(), 1);
    state.type_text("ap".into());
    assert_eq!(state.list.rows.len(), 2);
    assert_eq!(selected(&state), "api", "the item is first");
    state.type_text("docs".into());
    assert_eq!(state.list.rows[0].content, Content::Typed);
    assert_eq!(state.selected, Some(0));

    let mut with_more = page(&["api"]).mode(Mode::OneOrText {
        confirm: confirm.clone(),
    });
    let more = vec![Item::new("elsewhere", "Create on Host…")];
    with_more.sections.push(Section::with_text(more));
    let mut state = open(with_more);
    assert_eq!(state.list.rows.len(), 1, "nothing is typed");
    state.type_text("docs".into());
    assert_eq!(state.list.rows[0].content, Content::Typed);
    assert_eq!(state.list.rows[1].content, Content::Item((1, 0)));

    let text = open(page(&[]).mode(Mode::Text { confirm }));
    assert_eq!(text.list.rows[0].content, Content::Typed);
}

#[test]
fn ticks_stay_while_the_text_hides_them() {
    let confirm = "Add".into();
    let mut state = open(page(&["one", "two", "three"]).mode(Mode::Several { confirm }));
    state.toggle_tick("three".into());
    state.toggle_tick("one".into());
    state.type_text("two".into());
    assert_eq!(state.ticked(), ["one", "three"]);
    state.toggle_tick("one".into());
    assert_eq!(state.ticked(), ["three"]);
}

#[test]
fn numbers_skip_the_rows_that_do_not_show_one() {
    let mut names = items(&["a", "b", "c", "d"]);
    names[1].shortcut = Some("Ctrl+N".into());
    names[2].disabled = Some("Not now".into());
    let mut page = page(&[]);
    page.sections = vec![Section::titled("Title", names)];
    page.numbered = true;
    let state = open(page);
    assert_eq!(state.numbered(2), Some(4));
    assert_eq!(state.numbered(3), None);
    let shown: Vec<_> = (0..5).map(|index| state.number_of(index)).collect();
    assert_eq!(shown, [None, Some(1), None, None, Some(2)]);
}
