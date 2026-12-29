//! Which tab or pane made here became which one of the server.
//!
//! Only the server's answer says it. The new id can be on screen before the answer, and the server
//! can refuse one of several: a place in the layout or an order proves nothing.

use rex_client::Made;

/// The new ids of the ones in `open` that are gone. `None` when one of `wanted` can be the answer
/// to one of them, not known yet: nothing must change until then.
pub fn new_ids<Id: Clone + PartialEq>(
    open: &[Id],
    exists: impl Fn(&Id) -> bool,
    wanted: &[Id],
    made: impl Fn(&Id) -> Made<Id>,
) -> Option<Vec<(Id, Id)>> {
    let mut ids = Vec::new();
    let mut waits = false;
    for old in open.iter().filter(|id| !exists(id)) {
        match made(old) {
            Made::As(new) if new != *old => ids.push((old.clone(), new)),
            Made::Waiting => waits = true,
            _ => {}
        }
    }
    let is_open = |id: &Id| open.contains(id) || ids.iter().any(|(_, new)| new == id);
    // What the server made already has its own id.
    let unknown = |id: &Id| !is_open(id) && made(id) == Made::As(id.clone());
    if waits && wanted.iter().any(unknown) {
        return None;
    }
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::WindowId;

    fn ids(names: &[&str]) -> Vec<WindowId> {
        names.iter().map(|name| WindowId::new(name)).collect()
    }

    /// What `open` becomes when the server has `there`, shows `active` and gave these `answers`.
    fn becomes(
        open: &[&str],
        there: &[&str],
        active: &str,
        answers: &[(&str, Made<&str>)],
    ) -> Option<Vec<(WindowId, WindowId)>> {
        let there = ids(there);
        let made = |id: &WindowId| {
            let answer = answers.iter().find(|(old, _)| *old == id.as_str());
            match answer {
                Some((_, Made::As(new))) => Made::As(WindowId::new(new)),
                Some((_, Made::Refused)) => Made::Refused,
                _ if id.is_pending() => Made::Waiting,
                _ => Made::As(id.clone()),
            }
        };
        new_ids(&ids(open), |id| there.contains(id), &ids(&[active]), made)
    }

    fn pair(old: &str, new: &str) -> (WindowId, WindowId) {
        (WindowId::new(old), WindowId::new(new))
    }

    const ONE: &str = "pending:window:1";
    const TWO: &str = "pending:window:2";

    #[test]
    fn each_new_tab_takes_its_own_id() {
        let answers = [(ONE, Made::As("w1")), (TWO, Made::As("w2"))];
        let found = becomes(&["a", TWO, ONE], &["a", "w1", "w2"], "w2", &answers);
        assert_eq!(found, Some(vec![pair(TWO, "w2"), pair(ONE, "w1")]));
        // Only the first one is answered: the second one stays as it is.
        let found = becomes(&["a", TWO, ONE], &["a", "w1", TWO], TWO, &answers[..1]);
        assert_eq!(found, Some(vec![pair(ONE, "w1")]));
    }

    #[test]
    fn a_tab_that_comes_before_the_answer_waits_for_it() {
        assert_eq!(becomes(&["a", TWO, ONE], &["a", "w1"], "w1", &[]), None);
        // The one on screen was there before: nothing to wait for.
        let found = becomes(&["a", ONE], &["a", "w1"], "a", &[]);
        assert_eq!(found, Some(vec![]));
    }

    #[test]
    fn a_refused_tab_becomes_none() {
        let found = becomes(
            &[ONE],
            &["never opened"],
            "never opened",
            &[(ONE, Made::Refused)],
        );
        assert_eq!(found, Some(vec![]));
    }

    #[test]
    fn the_answer_to_a_refused_one_is_not_the_next_one() {
        let answers = [(ONE, Made::Refused), (TWO, Made::As("w2"))];
        let found = becomes(&["a", ONE, TWO], &["a", "w2"], "w2", &answers);
        assert_eq!(found, Some(vec![pair(TWO, "w2")]));
    }

    #[test]
    fn another_new_one_does_not_wait() {
        assert_eq!(becomes(&[ONE], &[TWO], TWO, &[]), Some(vec![]));
    }
}
