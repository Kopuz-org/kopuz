use std::collections::{HashSet, VecDeque};

use api::{ApiError, ApiEvent, QueueContext, QueueEdit, QueueSnapshot, TrackInfo};
use futures::channel::oneshot;
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

/// What the queue adds up to: "3/57 • 3:41:02" without folding every row per frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueSummary {
    /// One-based place of the current row; zero when nothing is current.
    pub position: usize,
    pub count: usize,
    /// What the known durations add up to; `None` when no row has one.
    pub total_ms: Option<u64>,
}

/// A point between two rows, kept by the tracks around it so it can be found after the queue has moved.
#[derive(Debug, Clone)]
pub struct QueuePlace {
    uids: Vec<String>,
    at: usize,
}

/// Rows taken out of the queue in one go, with what it held before, for an undo.
#[derive(Debug, Clone)]
pub struct Removal {
    before: Vec<String>,
    rows: Vec<(usize, TrackInfo)>,
}

impl Removal {
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// The track removed, when it was just the one.
    pub fn only(&self) -> Option<&TrackInfo> {
        match self.rows.as_slice() {
            [(_, track)] => Some(track),
            _ => None,
        }
    }
}

/// An edit on its way to the daemon, and who waits to hear how many rows it added.
struct Unsent {
    edit: QueueEdit,
    added: Option<oneshot::Sender<u32>>,
}

/// The whole queue in play order, refetched whenever its revision moves.
pub struct QueueModel {
    snapshot: QueueSnapshot,
    summary: QueueSummary,
    generation: u64,
    /// Edits the snapshot already shows and the daemon has yet to be sent, oldest first.
    unsent: VecDeque<Unsent>,
    sending: bool,
    _fetch: Option<Task<()>>,
    _subscription: Subscription,
}

impl QueueModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let connection = Link::connection(cx);
        let subscription = cx.subscribe(&connection, |this, _, event: &ApiEvent, cx| match event {
            // The daemon is part way through our edits; the queue is read again after the last one.
            _ if this.sending => {}
            ApiEvent::QueueChanged { rev, .. } if *rev != this.snapshot.rev => this.refetch(cx),
            // The rows are still right, only the playhead moved: take it without a round trip.
            ApiEvent::PlayerState(state)
                if state.queue.rev == this.snapshot.rev
                    && state.queue.index != this.snapshot.position =>
            {
                this.snapshot.position = state.queue.index;
                this.resummarize();
                crate::notify(cx);
            }
            ApiEvent::Resync => this.refetch(cx),
            _ => {}
        });
        Self {
            snapshot: QueueSnapshot::default(),
            summary: QueueSummary::default(),
            generation: 0,
            unsent: VecDeque::new(),
            sending: false,
            _fetch: None,
            _subscription: subscription,
        }
    }

    /// Recomputed where the queue changes, which is rarely; reading it is what happens per frame.
    fn resummarize(&mut self) {
        let total_ms = api::total_duration_secs(&self.snapshot.items).map(|secs| secs * 1000);
        self.summary = QueueSummary {
            position: self.snapshot.position.map_or(0, |at| at as usize + 1),
            count: self.snapshot.items.len(),
            total_ms,
        };
    }

    pub fn summary(&self) -> QueueSummary {
        self.summary
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let call = Link::global(cx).call(|api| async move { api.queue_snapshot().await });
        self._fetch = Some(cx.spawn(async move |this, cx| {
            let Ok(snapshot) = call.await else { return };
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.snapshot = snapshot;
                    this.resummarize();
                    crate::notify(cx);
                }
            })
            .ok();
        }));
    }

    /// Rows in play order: index 0 plays first.
    pub fn items(&self) -> &[TrackInfo] {
        &self.snapshot.items
    }

    /// Play-order index of the current row.
    pub fn position(&self) -> Option<u32> {
        self.snapshot.position
    }

    pub fn current(&self) -> Option<&TrackInfo> {
        self.snapshot
            .position
            .and_then(|position| self.snapshot.items.get(position as usize))
    }

    pub fn len(&self) -> usize {
        self.snapshot.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshot.items.is_empty()
    }

    pub fn shuffle(&self) -> bool {
        self.snapshot.shuffle
    }

    pub fn rev(&self) -> u64 {
        self.snapshot.rev
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.snapshot.items.iter().any(|item| item.key == key)
    }

    /// Whether the daemon built the queue from `context` and it is still `len` long, as a windowed listing checks.
    pub fn built_from(&self, context: &QueueContext, len: usize) -> bool {
        built_from(&self.snapshot, context, len)
    }

    /// The key at unshuffled index `index`, the row `JumpPhysical` lands on.
    pub fn physical_key(&self, index: usize) -> Option<&str> {
        physical_key(&self.snapshot, index)
    }

    /// Whether the queue is exactly `keys`, in the listing's own order however shuffle has played it.
    pub fn holds(&self, keys: &[String]) -> bool {
        holds_by(&self.snapshot, keys.len(), |at| {
            keys.get(at).map(String::as_str)
        })
    }

    /// The same for a list of rows.
    pub fn holds_tracks(&self, rows: &[TrackInfo]) -> bool {
        holds_by(&self.snapshot, rows.len(), |at| {
            rows.get(at).map(|row| row.key.as_str())
        })
    }

    /// Play the row at `index` of the unshuffled queue; under shuffle the rest re-pins around it.
    pub fn jump_physical(&mut self, index: u32, cx: &mut Context<Self>) {
        let order = &self.snapshot.shuffle_order;
        let position = match order.is_empty() {
            true => Some(index),
            false => order.iter().position(|at| *at == index).map(|at| at as u32),
        };
        if position.is_some() {
            self.snapshot.position = position;
            self.resummarize();
            crate::notify(cx);
        }
        self.commit(vec![QueueEdit::JumpPhysical { index }], cx);
    }

    pub fn jump(&mut self, index: u32, cx: &mut Context<Self>) {
        self.snapshot.position = Some(index);
        self.settle(vec![QueueEdit::Jump { index }], cx);
    }

    /// Move a row, locally first; a daemon that refuses puts the queue back where it was.
    pub fn move_item(&mut self, from: u32, to: u32, cx: &mut Context<Self>) {
        let count = self.snapshot.items.len() as u32;
        if from >= count || to >= count || from == to {
            return;
        }
        self.apply(vec![QueueEdit::Move { from, to }], cx);
    }

    /// Move rows together, in queue order, to the insertion point `at`.
    pub fn move_rows(&mut self, rows: &[u32], at: u32, cx: &mut Context<Self>) {
        self.apply(move_edits(rows, at, self.len() as u32), cx);
    }

    /// Drop rows, locally first, and say which went; the daemon never lets go of the playing one.
    pub fn remove_rows(&mut self, rows: &[u32], cx: &mut Context<Self>) -> Option<Removal> {
        let playing = self.position();
        let mut rows: Vec<u32> = rows
            .iter()
            .copied()
            .filter(|&at| (at as usize) < self.len())
            .collect();
        rows.sort_unstable();
        rows.dedup();
        if let [only] = rows[..]
            && Some(only) == playing
        {
            // Sent as it is, so the daemon says why it will not go.
            self.commit(vec![QueueEdit::Remove { index: only }], cx);
            return None;
        }
        rows.retain(|&at| Some(at) != playing);
        if rows.is_empty() {
            return None;
        }
        let removal = Removal {
            before: self.uids(),
            rows: rows
                .iter()
                .map(|&at| (at as usize, self.snapshot.items[at as usize].clone()))
                .collect(),
        };
        let edits = rows
            .iter()
            .rev()
            .map(|&index| QueueEdit::Remove { index })
            .collect();
        self.apply(edits, cx);
        Some(removal)
    }

    /// Put removed rows back beside the neighbours they had, wherever those are now.
    pub fn restore(&mut self, removal: &Removal, cx: &mut Context<Self>) {
        for (index, tracks) in restore_runs(removal, self.uids()) {
            self.insert_tracks(index, tracks, None, cx);
        }
    }

    /// Remember the insertion point `at`, for tracks that are not ready to go in yet.
    pub fn place(&self, at: u32) -> QueuePlace {
        QueuePlace {
            uids: self.uids(),
            at: (at as usize).min(self.len()),
        }
    }

    /// Put `tracks` at a remembered place, locally first. Answers how many the daemon took, or not at all if it refused.
    pub fn insert_at_place(
        &mut self,
        place: &QueuePlace,
        tracks: Vec<TrackInfo>,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<u32> {
        let index = match place.at < place.uids.len() {
            true => find_place(&place.uids, place.at, place.at, &self.uids()),
            false => self.len(),
        };
        let (added, answer) = oneshot::channel();
        self.insert_tracks(index as u32, tracks, Some(added), cx);
        answer
    }

    fn insert_tracks(
        &mut self,
        index: u32,
        tracks: Vec<TrackInfo>,
        added: Option<oneshot::Sender<u32>>,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        // A drop is aimed at the rows last drawn, and the queue can have shrunk since.
        let index = index.min(self.len() as u32);
        let keys = tracks.iter().map(|track| track.key.clone()).collect();
        insert_rows(&mut self.snapshot, index as usize, tracks);
        self.resummarize();
        crate::notify(cx);
        let edit = QueueEdit::Insert { index, keys };
        self.send([Unsent { edit, added }], cx);
    }

    pub fn insert(&mut self, index: u32, keys: Vec<String>, cx: &mut Context<Self>) {
        // Blank until the daemon answers, so an edit made meanwhile still counts these rows.
        let tracks = keys
            .into_iter()
            .map(|key| TrackInfo {
                uid: key.clone(),
                key,
                ..TrackInfo::default()
            })
            .collect();
        self.insert_tracks(index, tracks, None, cx);
    }

    fn uids(&self) -> Vec<String> {
        let items = self.snapshot.items.iter();
        items.map(|item| item.uid.clone()).collect()
    }

    /// The rows after the one playing, in play order.
    pub fn upcoming(&self) -> &[TrackInfo] {
        let from = self.snapshot.position.map_or(0, |at| at as usize + 1);
        self.snapshot.items.get(from..).unwrap_or_default()
    }

    /// Drop everything after the current row, locally first, in one daemon edit.
    pub fn clear_upcoming(&mut self, cx: &mut Context<Self>) {
        if self.upcoming().is_empty() {
            return;
        }
        let first = self.snapshot.position.map_or(0, |at| at as usize + 1);
        self.snapshot.items.truncate(first);
        self.settle(vec![QueueEdit::ClearUpcoming], cx);
    }

    /// Replace everything after the current row with `keys`, in one daemon edit; empty clears it.
    pub fn replace_upcoming(&mut self, keys: Vec<String>, cx: &mut Context<Self>) {
        if keys.is_empty() {
            self.clear_upcoming(cx);
            return;
        }
        // Rows not already held arrive with the daemon's snapshot; the ones held move now.
        let first = self.snapshot.position.map_or(0, |at| at as usize + 1);
        let held: Vec<TrackInfo> = self.snapshot.items.drain(first.min(self.len())..).collect();
        for key in &keys {
            if let Some(track) = held.iter().find(|track| &track.key == key) {
                self.snapshot.items.push(track.clone());
            }
        }
        self.settle(vec![QueueEdit::ReplaceUpcoming { keys }], cx);
    }

    /// Randomise what plays after the current row; the daemon draws the order.
    pub fn shuffle_upcoming(&mut self, cx: &mut Context<Self>) {
        if self.upcoming().len() < 2 {
            return;
        }
        self.commit(vec![QueueEdit::ShuffleUpcoming], cx);
    }

    /// Take moves and removals into the snapshot, then send them.
    fn apply(&mut self, edits: Vec<QueueEdit>, cx: &mut Context<Self>) {
        if edits.is_empty() {
            return;
        }
        for edit in &edits {
            apply_edit(&mut self.snapshot, edit);
        }
        self.settle(edits, cx);
    }

    /// Show a changed snapshot and send the edits that made it.
    fn settle(&mut self, edits: Vec<QueueEdit>, cx: &mut Context<Self>) {
        self.resummarize();
        crate::notify(cx);
        self.commit(edits, cx);
    }

    fn commit(&mut self, edits: Vec<QueueEdit>, cx: &mut Context<Self>) {
        let unsent = |edit| Unsent { edit, added: None };
        self.send(edits.into_iter().map(unsent), cx);
    }

    /// Queue edits the local snapshot has already taken. An index only means the right row after every
    /// edit before it, so they go one at a time.
    fn send(&mut self, edits: impl IntoIterator<Item = Unsent>, cx: &mut Context<Self>) {
        // An answer already on its way was read before these edits.
        self.generation += 1;
        self.unsent.extend(edits);
        if self.sending {
            return;
        }
        self.sending = true;
        cx.spawn(async move |this, cx| {
            while let Ok(Some(call)) = this.update(cx, |this, cx| this.send_next(cx)) {
                let Err(error) = call.await else { continue };
                // What is left was counted from rows the daemon does not have.
                this.update(cx, |this, _| this.unsent.clear()).ok();
                cx.update(|cx| crate::Notices::failed(&error, cx));
            }
        })
        .detach();
    }

    /// Everything unsent as one call, or a fresh look at the daemon's queue once there is nothing.
    fn send_next(&mut self, cx: &mut Context<Self>) -> Option<link::Call<()>> {
        if self.unsent.is_empty() {
            self.sending = false;
            self.refetch(cx);
            return None;
        }
        let edits = std::mem::take(&mut self.unsent);
        Some(Link::global(cx).call(move |api| async move {
            for Unsent { edit, added } in edits {
                let Some(added) = added else {
                    api.queue_edit(edit).await?;
                    continue;
                };
                // The daemon leaves out tracks the playback filters refuse, without saying which.
                let before = api.player_state().await?.queue.length;
                api.queue_edit(edit).await?;
                let after = api.player_state().await?.queue.length;
                let _ = added.send(after.saturating_sub(before));
            }
            Ok::<(), ApiError>(())
        }))
    }
}

/// Moves that gather `rows` at the insertion point `at`, each index counted after the moves before it.
fn move_edits(rows: &[u32], at: u32, count: u32) -> Vec<QueueEdit> {
    if at > count {
        return Vec::new();
    }
    let mut rows: Vec<u32> = rows.iter().copied().filter(|&row| row < count).collect();
    rows.sort_unstable();
    rows.dedup();
    let (above, below): (Vec<u32>, Vec<u32>) = rows.into_iter().partition(|&row| row < at);
    let down = above.iter().rev().zip((0..at).rev());
    down.chain(below.iter().zip(at..))
        .filter(|(from, to)| **from != *to)
        .map(|(&from, to)| QueueEdit::Move { from, to })
        .collect()
}

/// What a move or a removal does to the queue; the daemon does the same.
fn apply_edit(snapshot: &mut QueueSnapshot, edit: &QueueEdit) {
    match *edit {
        QueueEdit::Move { from, to } => {
            let item = snapshot.items.remove(from as usize);
            snapshot.items.insert(to as usize, item);
            snapshot.position = snapshot.position.map(|at| reindex(at, from, to));
        }
        QueueEdit::Remove { index } => {
            snapshot.items.remove(index as usize);
            snapshot.position = snapshot.position.map(|at| at - u32::from(index < at));
        }
        _ => {}
    }
}

fn insert_rows(snapshot: &mut QueueSnapshot, index: usize, tracks: Vec<TrackInfo>) {
    let count = tracks.len() as u32;
    let was_empty = snapshot.items.is_empty();
    snapshot.items.splice(index..index, tracks);
    snapshot.position = match snapshot.position {
        Some(at) if index <= at as usize && !was_empty => Some(at + count),
        position => position,
    };
}

/// Where the point between `above` and `below` of the queue `then` lies in the queue `now`: under the nearest
/// row above it that is still there, else over the nearest one below, else at the same number.
fn find_place(then: &[String], above: usize, below: usize, now: &[String]) -> usize {
    let held: HashSet<&String> = now.iter().collect();
    // A track queued twice is the copy nearest to where this one was.
    let nearest = |uid: &String, near: usize| {
        let copies = now.iter().enumerate().filter(|(_, held)| *held == uid);
        copies
            .map(|(at, _)| at)
            .min_by_key(|at| at.abs_diff(near))
            .unwrap_or(near)
    };
    if let Some(at) = (0..above).rev().find(|&at| held.contains(&then[at])) {
        return nearest(&then[at], at) + 1;
    }
    match (below..then.len()).find(|&at| held.contains(&then[at])) {
        Some(at) => nearest(&then[at], at),
        None => above.min(now.len()),
    }
}

/// Runs of neighbouring rows to insert, in order, that put `removal` back into the queue `now`.
fn restore_runs(removal: &Removal, mut now: Vec<String>) -> Vec<(u32, Vec<TrackInfo>)> {
    let copies = |uids: &[String], uid: &String| uids.iter().filter(|held| *held == uid).count();
    let mut runs: Vec<(usize, Vec<TrackInfo>)> = Vec::new();
    let mut last = None;
    for (row, track) in &removal.rows {
        // A row the daemon refused to let go is still there.
        if copies(&now, &track.uid) >= copies(&removal.before, &track.uid) {
            continue;
        }
        let follows = last.replace(*row).is_some_and(|last| last + 1 == *row);
        match runs.last_mut().filter(|_| follows) {
            Some((at, run)) => {
                now.insert(*at + run.len(), track.uid.clone());
                run.push(track.clone());
            }
            None => {
                let at = find_place(&removal.before, *row, *row + 1, &now);
                now.insert(at, track.uid.clone());
                runs.push((at, vec![track.clone()]));
            }
        }
    }
    let run = |(at, run)| (at as u32, run);
    runs.into_iter().map(run).collect()
}

/// Where the current row lands once the row at `from` has been moved to `to`.
fn reindex(at: u32, from: u32, to: u32) -> u32 {
    if at == from {
        to
    } else if from < at && at <= to {
        at - 1
    } else if to <= at && at < from {
        at + 1
    } else {
        at
    }
}

fn built_from(snapshot: &QueueSnapshot, context: &QueueContext, len: usize) -> bool {
    snapshot.context.as_ref() == Some(context) && snapshot.items.len() == len
}

fn physical_key(snapshot: &QueueSnapshot, index: usize) -> Option<&str> {
    let order = &snapshot.shuffle_order;
    let at = match order.len() == snapshot.items.len() && !order.is_empty() {
        true => order.iter().position(|at| *at as usize == index)?,
        false => index,
    };
    snapshot.items.get(at).map(|item| item.key.as_str())
}

fn holds_by<'a>(
    snapshot: &QueueSnapshot,
    len: usize,
    key_at: impl Fn(usize) -> Option<&'a str>,
) -> bool {
    let items = &snapshot.items;
    if items.is_empty() || items.len() != len {
        return false;
    }
    let order = &snapshot.shuffle_order;
    match order.len() == items.len() {
        true => items
            .iter()
            .zip(order)
            .all(|(item, at)| key_at(*at as usize) == Some(item.key.as_str())),
        false => items
            .iter()
            .enumerate()
            .all(|(at, item)| key_at(at) == Some(item.key.as_str())),
    }
}

#[cfg(test)]
mod tests {
    use api::{QueueContext, TrackFilter};

    use super::{
        QueueSnapshot, Removal, TrackInfo, apply_edit, built_from, find_place, holds_by,
        insert_rows, move_edits, physical_key, reindex, restore_runs,
    };

    fn snapshot(keys: &[&str], shuffle_order: Vec<u32>) -> QueueSnapshot {
        QueueSnapshot {
            items: keys
                .iter()
                .map(|key| TrackInfo {
                    key: key.to_string(),
                    ..TrackInfo::default()
                })
                .collect(),
            shuffle_order,
            ..QueueSnapshot::default()
        }
    }

    fn holds(snapshot: &QueueSnapshot, keys: &[&str]) -> bool {
        holds_by(snapshot, keys.len(), |at| keys.get(at).copied())
    }

    #[test]
    fn a_queue_holds_the_listing_it_was_built_from() {
        let queue = snapshot(&["a", "b", "c"], Vec::new());
        assert!(holds(&queue, &["a", "b", "c"]));
        assert!(!holds(&queue, &["a", "c", "b"]));
        assert!(!holds(&queue, &["a", "b"]));
    }

    #[test]
    fn a_shuffled_queue_still_holds_its_listing() {
        // Play order c, a, b: positions map back to unshuffled indices 2, 0, 1.
        let queue = snapshot(&["c", "a", "b"], vec![2, 0, 1]);
        assert!(holds(&queue, &["a", "b", "c"]));
        assert!(!holds(&queue, &["c", "a", "b"]));
    }

    #[test]
    fn a_physical_index_names_the_row_jump_physical_plays() {
        let straight = snapshot(&["a", "b", "c"], Vec::new());
        assert_eq!(physical_key(&straight, 1), Some("b"));
        // Play order c, a, b: unshuffled index 0 is a, which plays second.
        let shuffled = snapshot(&["c", "a", "b"], vec![2, 0, 1]);
        assert_eq!(physical_key(&shuffled, 0), Some("a"));
        assert_eq!(physical_key(&shuffled, 2), Some("c"));
        assert_eq!(physical_key(&shuffled, 3), None);
    }

    #[test]
    fn two_filters_with_the_same_count_are_different_listings() {
        let filter = |genre: &str| QueueContext::Filter {
            filter: TrackFilter {
                genre: Some(genre.into()),
                ..TrackFilter::default()
            },
        };
        let queue = QueueSnapshot {
            context: Some(filter("Rock")),
            ..snapshot(&["a", "b"], Vec::new())
        };
        assert!(built_from(&queue, &filter("Rock"), 2));
        assert!(!built_from(&queue, &filter("Jazz"), 2));
        assert!(!built_from(&queue, &filter("Rock"), 3));
    }

    #[test]
    fn a_reordered_queue_no_longer_names_the_listing_row() {
        // The listing has a, b, c; dragging c to the top leaves the same context and length.
        let reordered = snapshot(&["c", "a", "b"], Vec::new());
        assert_eq!(physical_key(&reordered, 0), Some("c"));
        assert_ne!(physical_key(&reordered, 0), Some("a"));
    }

    #[test]
    fn an_empty_queue_holds_nothing() {
        assert!(!holds(&snapshot(&[], Vec::new()), &[]));
    }

    #[test]
    fn the_moved_row_carries_the_playhead_with_it() {
        assert_eq!(reindex(3, 3, 7), 7);
    }

    #[test]
    fn a_row_moved_past_the_playhead_shifts_it_back() {
        assert_eq!(reindex(4, 2, 6), 3);
    }

    #[test]
    fn a_row_moved_in_front_of_the_playhead_shifts_it_on() {
        assert_eq!(reindex(4, 8, 2), 5);
    }

    #[test]
    fn a_move_on_the_far_side_leaves_the_playhead_alone() {
        assert_eq!(reindex(2, 5, 8), 2);
    }

    fn uids(rows: &str) -> Vec<String> {
        rows.chars().map(String::from).collect()
    }

    fn track(uid: char) -> TrackInfo {
        TrackInfo {
            uid: uid.into(),
            key: uid.into(),
            ..TrackInfo::default()
        }
    }

    fn queue(rows: &str, position: u32) -> QueueSnapshot {
        QueueSnapshot {
            items: rows.chars().map(track).collect(),
            position: Some(position),
            ..QueueSnapshot::default()
        }
    }

    fn rows(queue: &QueueSnapshot) -> String {
        queue.items.iter().map(|item| item.uid.as_str()).collect()
    }

    /// The queue after the rows are moved, and the uid still playing.
    fn moved(from: &[u32], at: u32) -> (String, String) {
        let mut queue = queue("abcdefgh", 2);
        for edit in move_edits(from, at, 8) {
            apply_edit(&mut queue, &edit);
        }
        let playing = queue.items[queue.position.unwrap() as usize].uid.clone();
        (rows(&queue), playing)
    }

    #[test]
    fn rows_moved_together_land_in_queue_order_at_the_insertion_point() {
        let playing = String::from("c");
        assert_eq!(moved(&[5, 7], 1), ("afhbcdeg".into(), playing.clone()));
        assert_eq!(moved(&[0, 2], 6), ("bdefacgh".into(), playing.clone()));
        assert_eq!(moved(&[1, 6, 3], 4), ("acbdgefh".into(), playing.clone()));
        assert_eq!(moved(&[0, 1], 8), ("cdefghab".into(), playing.clone()));
        assert_eq!(moved(&[3, 4], 4), ("abcdefgh".into(), playing));
    }

    fn removal(before: &str, gone: &[usize]) -> Removal {
        let held: Vec<char> = before.chars().collect();
        Removal {
            before: uids(before),
            rows: gone.iter().map(|&at| (at, track(held[at]))).collect(),
        }
    }

    fn restored(removal: &Removal, now: &str) -> String {
        let mut queue = queue(now, 0);
        for (at, tracks) in restore_runs(removal, uids(now)) {
            insert_rows(&mut queue, at as usize, tracks);
        }
        rows(&queue)
    }

    #[test]
    fn an_undo_puts_removed_rows_back_where_they_were() {
        assert_eq!(
            restored(&removal("abcdefgh", &[1, 3, 5, 7]), "aceg"),
            "abcdefgh"
        );
        assert_eq!(
            restored(&removal("abcdefgh", &[0, 1, 2]), "defgh"),
            "abcdefgh"
        );
        assert_eq!(restored(&removal("abab", &[2]), "abb"), "abab");
    }

    #[test]
    fn an_undo_follows_the_neighbours_when_the_queue_has_moved_on() {
        let gone = removal("abcdefgh", &[5, 6]);
        assert_eq!(restored(&gone, "adeh"), "adefgh");
        assert_eq!(restored(&gone, "abcdehxyz"), "abcdefghxyz");
        assert_eq!(restored(&gone, "xy"), "xyfg");
        assert_eq!(restored(&gone, ""), "fg");
    }

    #[test]
    fn an_undo_does_not_double_a_row_that_never_left() {
        assert_eq!(restored(&removal("abcd", &[1, 2]), "abd"), "abcd");
    }

    #[test]
    fn a_place_moves_with_the_row_above_it() {
        assert_eq!(find_place(&uids("abcd"), 2, 2, &uids("bcd")), 1);
        assert_eq!(find_place(&uids("abcd"), 0, 0, &uids("xabcd")), 1);
        assert_eq!(find_place(&uids("abcd"), 3, 3, &uids("xyz")), 3);
        assert_eq!(find_place(&uids("abcd"), 3, 3, &uids("x")), 1);
    }

    #[test]
    fn rows_put_in_at_or_above_the_playhead_push_it_down() {
        let mut held = queue("abc", 1);
        insert_rows(&mut held, 1, vec![track('x'), track('y')]);
        assert_eq!((rows(&held).as_str(), held.position), ("axybc", Some(3)));
        insert_rows(&mut held, 4, vec![track('z')]);
        assert_eq!(held.position, Some(3));
    }
}
