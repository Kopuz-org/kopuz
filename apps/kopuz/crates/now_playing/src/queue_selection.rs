//! The rows picked in the queue, held to their tracks while the queue moves under them.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// Every row's track, in play order: what a row number is read against.
pub type Uids = Rc<Vec<String>>;

#[derive(Default)]
pub struct Selection {
    uids: Uids,
    rows: BTreeSet<usize>,
    anchor: Option<usize>,
}

impl Selection {
    /// Take the queue's rows as they are now; a picked track that has left is no longer picked.
    pub fn sync<'a>(&mut self, now: impl Iterator<Item = &'a str> + Clone) {
        if now.clone().eq(self.uids.iter().map(String::as_str)) {
            return;
        }
        let now: Uids = Rc::new(now.map(String::from).collect());
        self.rows = follow(&self.uids, self.rows.iter().copied(), &now).collect();
        self.anchor = follow(&self.uids, self.anchor, &now).next();
        self.uids = now;
    }

    pub fn uids(&self) -> &Uids {
        &self.uids
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn contains(&self, row: usize) -> bool {
        self.rows.contains(&row)
    }

    /// The picked rows, in queue order.
    pub fn rows(&self) -> Vec<u32> {
        self.rows.iter().map(|&row| row as u32).collect()
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.anchor = None;
    }

    /// Let go of the rows above `first`, which the list no longer shows.
    pub fn fold(&mut self, first: usize) {
        self.rows = self.rows.split_off(&first);
        self.anchor = self.anchor.filter(|row| *row >= first);
    }

    /// Forget the picks, and measure the next range from `row`.
    pub fn restart(&mut self, row: usize) {
        self.rows.clear();
        self.anchor = Some(row);
    }

    pub fn toggle(&mut self, row: usize) {
        if !self.rows.remove(&row) {
            self.rows.insert(row);
        }
        self.anchor = Some(row);
    }

    /// Pick everything between the anchor and `row`, beside what is picked already when `add` is set.
    pub fn extend(&mut self, row: usize, add: bool) {
        let anchor = *self.anchor.get_or_insert(row);
        if !add {
            self.rows.clear();
        }
        self.rows.extend(anchor.min(row)..=anchor.max(row));
    }
}

/// Where rows of the queue `then` are in `now`, but for a track with more or fewer copies, whose copy cannot be told.
pub fn follow<'a>(
    then: &'a [String],
    rows: impl IntoIterator<Item = usize> + 'a,
    now: &'a [String],
) -> impl Iterator<Item = usize> + 'a {
    let copies = |uids: &'a [String]| {
        let mut copies: HashMap<&'a str, Vec<usize>> = HashMap::new();
        for (row, uid) in uids.iter().enumerate() {
            copies.entry(uid).or_default().push(row);
        }
        copies
    };
    let (before, after) = (copies(then), copies(now));
    rows.into_iter().filter_map(move |row| {
        let uid = then.get(row)?.as_str();
        let (before, after) = (before.get(uid)?, after.get(uid)?);
        let copy = before.iter().position(|at| *at == row)?;
        (before.len() == after.len()).then(|| after[copy])
    })
}

#[cfg(test)]
mod tests {
    use super::Selection;

    fn picked(queue: &str, rows: &[usize]) -> Selection {
        let mut selection = Selection::default();
        sync(&mut selection, queue);
        for &row in rows {
            selection.toggle(row);
        }
        selection
    }

    fn sync(selection: &mut Selection, queue: &str) {
        selection.sync(queue.split(' '));
    }

    #[test]
    fn picks_stay_on_their_tracks_when_rows_leave_or_move() {
        let mut selection = picked("a b c d e f", &[3, 4]);
        sync(&mut selection, "a c d e f");
        assert_eq!(selection.rows(), [2, 3]);
        sync(&mut selection, "e f a c d");
        assert_eq!(selection.rows(), [0, 4]);
    }

    #[test]
    fn a_track_that_left_is_no_longer_picked() {
        let mut selection = picked("a b c", &[1, 2]);
        sync(&mut selection, "a c");
        assert_eq!(selection.rows(), [1]);
        sync(&mut selection, "x y z");
        assert!(selection.is_empty());
    }

    #[test]
    fn copies_of_a_track_are_told_apart_until_one_leaves() {
        let mut selection = picked("a b a c", &[2]);
        sync(&mut selection, "x a b a c");
        assert_eq!(selection.rows(), [3]);
        sync(&mut selection, "x b a c");
        assert!(selection.is_empty());
    }

    #[test]
    fn a_range_runs_from_the_last_row_toggled() {
        let mut selection = picked("a b c d e f g", &[4]);
        selection.extend(2, false);
        assert_eq!(selection.rows(), [2, 3, 4]);
        selection.extend(5, false);
        assert_eq!(selection.rows(), [4, 5]);
        selection.toggle(0);
        selection.extend(1, true);
        assert_eq!(selection.rows(), [0, 1, 4, 5]);
    }
}
