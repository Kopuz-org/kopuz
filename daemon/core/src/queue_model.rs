//! Queue, shuffle, and loop state.
//!
//! While shuffling, `current` and history contain logical indices into
//! `shuffle_order`; [`QueueModel::physical_index_of`] maps them to track indices.
//! The session actor commits playback decisions to the engine.

use api::LoopMode;
use reader::Track;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextOutcome {
    /// Advance to this logical position.
    Play(usize),
    /// End of queue under the current loop mode: stop, don't wrap.
    EndOfQueue,
    Empty,
}

/// `start` stays on its track when kept, else moves to the next kept one (the
/// last, when nothing after it is).
#[cfg(test)]
pub fn without_explicit(tracks: Vec<Track>, start: Option<usize>) -> (Vec<Track>, Option<usize>) {
    keep_where(tracks, start, |track| !track.explicit)
}

/// The tracks `keep` takes, with `start` kept as [`without_explicit`] keeps it.
pub fn keep_where(
    tracks: Vec<Track>,
    start: Option<usize>,
    keep: impl Fn(&Track) -> bool,
) -> (Vec<Track>, Option<usize>) {
    let start = start.map(|start| {
        tracks
            .iter()
            .take(start)
            .filter(|track| keep(track))
            .count()
    });
    let kept: Vec<Track> = tracks.into_iter().filter(|track| keep(track)).collect();
    let start = start.map(|start| start.min(kept.len().saturating_sub(1)));
    (kept, start)
}

#[derive(Debug, Clone, Default)]
pub struct QueueModel {
    items: Vec<Track>,
    history: Vec<usize>,
    shuffle: bool,
    shuffle_order: Vec<usize>,
    current: usize,
    loop_mode: LoopMode,
    rounds: u64,
}

impl QueueModel {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[Track] {
        &self.items
    }

    pub fn current_position(&self) -> usize {
        self.current
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn shuffle_order(&self) -> &[usize] {
        &self.shuffle_order
    }

    pub fn history(&self) -> &[usize] {
        &self.history
    }

    /// How many shuffle rounds have been dealt.
    pub fn rounds(&self) -> u64 {
        self.rounds
    }

    pub fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
    }

    pub fn toggle_loop(&mut self) {
        self.loop_mode = self.loop_mode.next();
    }

    /// Map a logical position to a physical index. Without shuffle, bounds
    /// checking is left to [`Self::track_at`].
    pub fn physical_index_of(&self, position: usize) -> Option<usize> {
        if self.shuffle {
            self.shuffle_order.get(position).copied()
        } else {
            Some(position)
        }
    }

    pub fn track_at(&self, position: usize) -> Option<&Track> {
        let idx = self.physical_index_of(position)?;
        self.items.get(idx)
    }

    pub(crate) fn track_at_mut(&mut self, position: usize) -> Option<&mut Track> {
        let idx = self.physical_index_of(position)?;
        self.items.get_mut(idx)
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.track_at(self.current)
    }

    /// Whether the queue is walking an album at `position`: a neighbour in play
    /// order belongs to the same album. Always false under shuffle, even when
    /// two tracks of one album land side by side: ReplayGain's auto mode
    /// should level a shuffled mix track to track.
    pub fn album_context_at(&self, position: usize, album_id: &str) -> bool {
        if self.shuffle || album_id.is_empty() {
            return false;
        }
        let shares_album = |other: usize| {
            self.track_at(other)
                .is_some_and(|track| track.album_id == album_id)
        };
        position.checked_sub(1).is_some_and(shares_album) || shares_album(position + 1)
    }

    /// Whether advancing from `idx` lands on another track. The crossfade arm
    /// and the actual advance MUST agree on this: if the arm fires when the
    /// advance would hit end-of-queue, playback pauses mid-fade and the song
    /// dies ~crossfade-seconds early. Shuffle-agnostic on purpose.
    pub fn has_following_track(idx: usize, queue_len: usize, loop_mode: LoopMode) -> bool {
        if queue_len == 0 {
            return false;
        }
        match loop_mode {
            LoopMode::Track | LoopMode::Queue => true,
            LoopMode::None => idx + 1 < queue_len,
        }
    }

    pub fn has_next_track(&self) -> bool {
        Self::has_following_track(self.current, self.items.len(), self.loop_mode)
    }

    fn push_history_dedup(&mut self) {
        if self.history.last() != Some(&self.current) {
            self.history.push(self.current);
        }
    }

    /// The Next decision without taking it: repairs the shuffle permutation so
    /// end-of-queue is measured against a permutation that still covers the
    /// queue. The current track stays current, but on the last position of a
    /// looping shuffle the next round is dealt here, moving it to position 0
    /// and clearing history, so the crossfade target and the eventual advance
    /// agree; [`Self::rounds`] tells the caller the play order changed.
    #[cfg(test)]
    pub fn peek_next(&mut self) -> NextOutcome {
        self.peek_next_where(|_| true)
    }

    /// Ends when every remaining track is refused; a looping queue comes round
    /// to the current track again.
    pub fn peek_next_where(&mut self, playable: impl Fn(&Track) -> bool) -> NextOutcome {
        let queue_len = if self.shuffle {
            self.repair_shuffle_order();
            self.shuffle_order.len()
        } else {
            self.items.len()
        };

        if queue_len == 0 {
            return NextOutcome::Empty;
        }

        if self.loop_mode == LoopMode::Track {
            return NextOutcome::Play(self.current);
        }
        if self.shuffle && self.loop_mode == LoopMode::Queue && self.current + 1 >= queue_len {
            self.start_new_round();
        }
        let mut idx = self.current;
        for _ in 0..queue_len {
            if !Self::has_following_track(idx, queue_len, self.loop_mode) {
                return NextOutcome::EndOfQueue;
            }
            idx = if idx + 1 < queue_len { idx + 1 } else { 0 };
            if self.track_at(idx).is_some_and(&playable) {
                return NextOutcome::Play(idx);
            }
        }
        NextOutcome::EndOfQueue
    }

    /// The Next decision, taken: on `Play`, history is pushed and `current`
    /// moves to the position [`Self::peek_next`] reported.
    #[cfg(test)]
    pub fn advance_next(&mut self) -> NextOutcome {
        self.advance_next_where(|_| true)
    }

    /// The tracks stepped over stay out of history.
    pub fn advance_next_where(&mut self, playable: impl Fn(&Track) -> bool) -> NextOutcome {
        let outcome = self.peek_next_where(playable);
        if let NextOutcome::Play(idx) = outcome {
            self.push_history_dedup();
            self.current = idx;
        }
        outcome
    }

    /// The Previous decision, minus the caller-owned gates (crossfade revert,
    /// rewind-then-prev). Pops history first; falls back to `position - 1`,
    /// then to the queue tail under `LoopMode::Queue`.
    pub fn previous_position(&mut self) -> Option<usize> {
        let idx = self.current;
        let queue_len = if self.shuffle {
            self.repair_shuffle_order();
            self.shuffle_order.len()
        } else {
            self.items.len()
        };

        if queue_len == 0 {
            return None;
        }

        if let Some(prev_idx) = self.history.pop() {
            self.current = prev_idx;
            return Some(prev_idx);
        }

        if idx > 0 {
            self.current = idx - 1;
            Some(idx - 1)
        } else if self.loop_mode == LoopMode::Queue {
            self.current = queue_len - 1;
            Some(queue_len - 1)
        } else {
            None
        }
    }

    /// Jump to a physical index, recording history. With shuffle, the target
    /// becomes position 0 of a fresh permutation. Returns the logical position.
    pub fn jump_to(&mut self, physical_idx: usize) -> usize {
        if self.items.is_empty() {
            self.current = 0;
            return 0;
        }
        let physical_idx = physical_idx.min(self.items.len() - 1);
        if self.shuffle {
            self.repair_shuffle_order();
            let mut physical_history: Vec<usize> = self
                .history
                .iter()
                .filter_map(|&pos| self.shuffle_order.get(pos).copied())
                .collect();
            if let Some(&prev_phys) = self.shuffle_order.get(self.current)
                && physical_history.last() != Some(&prev_phys)
            {
                physical_history.push(prev_phys);
            }
            self.current = physical_idx;
            self.rebuild_shuffle_order();
            self.history = physical_history
                .into_iter()
                .filter_map(|phys| self.shuffle_order.iter().position(|&p| p == phys))
                .collect();
        } else {
            self.push_history_dedup();
            self.current = physical_idx;
        }
        self.current
    }

    /// Explicit jump to a logical play-order position, leaving the running
    /// shuffle permutation alone (unlike [`Self::jump_to`], which rebuilds it
    /// around a physical row).
    pub fn jump_to_position(&mut self, position: usize) -> Option<usize> {
        let queue_len = if self.shuffle {
            self.repair_shuffle_order();
            self.shuffle_order.len()
        } else {
            self.items.len()
        };
        if position >= queue_len {
            return None;
        }
        self.push_history_dedup();
        self.current = position;
        Some(position)
    }

    /// Replace tracks while retaining history and permutation; callers must
    /// follow with [`Self::jump_to`]. An empty replacement resets all state.
    pub fn replace(&mut self, tracks: Vec<Track>) {
        if tracks.is_empty() {
            self.clear();
            return;
        }
        self.items = tracks;
    }

    pub fn add(&mut self, tracks: Vec<Track>) {
        let count = tracks.len();
        if count == 0 {
            return;
        }
        self.items.extend(tracks);
        if self.shuffle {
            let q_len = self.items.len();
            let start_idx = q_len - count;
            self.shuffle_order.extend(start_idx..q_len);
        }
    }

    /// Insert tracks immediately after the current position (in play order),
    /// shifting history entries so they keep pointing at the same tracks.
    pub fn insert_next(&mut self, tracks: Vec<Track>) {
        let count = tracks.len();
        if count == 0 {
            return;
        }

        if self.shuffle {
            let insert_at = if self.shuffle_order.is_empty() {
                0
            } else {
                (self.current + 1).min(self.shuffle_order.len())
            };
            let start_idx = self.items.len();
            self.items.extend(tracks);
            for offset in 0..count {
                self.shuffle_order
                    .insert(insert_at + offset, start_idx + offset);
            }
            Self::shift_indices_at_or_after(&mut self.history, insert_at, count);
        } else {
            let insert_at = if self.items.is_empty() {
                0
            } else {
                (self.current + 1).min(self.items.len())
            };
            for (offset, track) in tracks.into_iter().enumerate() {
                self.items.insert(insert_at + offset, track);
            }
            Self::shift_indices_at_or_after(&mut self.history, insert_at, count);
        }
    }

    /// Insert tracks at a play-order position (the queue view's drag-drop),
    /// keeping the current pointer and history aimed at the same tracks.
    pub fn insert_at(&mut self, position: usize, tracks: Vec<Track>) {
        let count = tracks.len();
        if count == 0 {
            return;
        }
        let was_empty = self.items.is_empty();
        if self.shuffle {
            self.repair_shuffle_order();
            let visual_insert = position.min(self.shuffle_order.len());
            let physical_insert = self
                .shuffle_order
                .get(visual_insert)
                .copied()
                .unwrap_or(self.items.len());
            for (offset, track) in tracks.into_iter().enumerate() {
                self.items.insert(physical_insert + offset, track);
            }
            for idx in &mut self.shuffle_order {
                if *idx >= physical_insert {
                    *idx += count;
                }
            }
            for offset in 0..count {
                self.shuffle_order
                    .insert(visual_insert + offset, physical_insert + offset);
            }
            if visual_insert <= self.current && !was_empty {
                self.current += count;
            }
            Self::shift_indices_at_or_after(&mut self.history, visual_insert, count);
        } else {
            let insert_at = position.min(self.items.len());
            for (offset, track) in tracks.into_iter().enumerate() {
                self.items.insert(insert_at + offset, track);
            }
            if insert_at <= self.current && !was_empty {
                self.current += count;
            }
            Self::shift_indices_at_or_after(&mut self.history, insert_at, count);
        }
    }

    /// Drop every track from play-order position `from` on, with the history entries that pointed there.
    fn drop_from(&mut self, from: usize) {
        if self.shuffle {
            self.repair_shuffle_order();
            let from = from.min(self.shuffle_order.len());
            let dropped: std::collections::HashSet<usize> =
                self.shuffle_order.drain(from..).collect();
            let mut remap = vec![0; self.items.len()];
            let mut kept = Vec::with_capacity(self.items.len() - dropped.len());
            for (idx, track) in std::mem::take(&mut self.items).into_iter().enumerate() {
                if !dropped.contains(&idx) {
                    remap[idx] = kept.len();
                    kept.push(track);
                }
            }
            self.items = kept;
            for idx in &mut self.shuffle_order {
                *idx = remap[*idx];
            }
        } else {
            self.items.truncate(from);
            let len = self.items.len();
            self.shuffle_order.retain(|&idx| idx < len);
        }
        self.history.retain(|&position| position < from);
    }

    /// Remove everything from play-order position `from` on; whether anything went.
    pub fn clear_from(&mut self, from: usize) -> bool {
        let had = self.items.len() > from;
        self.drop_from(from);
        had
    }

    /// Swap everything from play-order position `from` on for `tracks`, kept in the order given.
    pub fn replace_from(&mut self, from: usize, tracks: Vec<Track>) {
        self.drop_from(from);
        self.add(tracks);
    }

    /// Randomise play order from `from` on: the permutation tail under shuffle, the queue itself without.
    pub fn shuffle_from(&mut self, from: usize) {
        use rand::seq::SliceRandom;
        if self.shuffle {
            self.repair_shuffle_order();
        }
        let len = if self.shuffle {
            self.shuffle_order.len()
        } else {
            self.items.len()
        };
        if from + 1 >= len {
            return;
        }
        let mut order: Vec<usize> = (from..len).collect();
        order.shuffle(&mut rand::rng());
        if self.shuffle {
            let old = self.shuffle_order.clone();
            for (slot, &source) in order.iter().enumerate() {
                self.shuffle_order[from + slot] = old[source];
            }
        } else {
            let mut old: Vec<Option<Track>> = self.items.drain(from..).map(Some).collect();
            for &source in &order {
                if let Some(track) = old[source - from].take() {
                    self.items.push(track);
                }
            }
        }
        let mut new_position = vec![0; len - from];
        for (slot, &source) in order.iter().enumerate() {
            new_position[source - from] = from + slot;
        }
        for position in &mut self.history {
            if *position >= from && *position < len {
                *position = new_position[*position - from];
            }
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle != on {
            self.toggle_shuffle();
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            let physical_history = std::mem::take(&mut self.history);
            self.rebuild_shuffle_order();
            self.history = physical_history
                .into_iter()
                .filter_map(|phys| self.shuffle_order.iter().position(|&p| p == phys))
                .collect();
        } else {
            self.current = self
                .shuffle_order
                .get(self.current)
                .copied()
                .unwrap_or(self.current);
            self.history = self
                .history
                .iter()
                .filter_map(|&pos| self.shuffle_order.get(pos).copied())
                .collect();
        }
    }

    /// Rebuilds `shuffle_order` as a full permutation: the track at the
    /// physical index held in `current` stays at position 0, every other track
    /// shuffled as a single pool (issue #362), and `current` resets to 0 as
    /// the pointer into the permutation.
    pub fn rebuild_shuffle_order(&mut self) {
        use rand::seq::SliceRandom;
        let queue_len = self.items.len();

        if queue_len == 0 {
            self.shuffle_order = Vec::new();
            self.current = 0;
            return;
        }
        let current_idx = self.current.min(queue_len - 1);

        let mut order: Vec<usize> = Vec::with_capacity(queue_len);
        order.push(current_idx);
        let mut rest: Vec<usize> = (0..queue_len).filter(|&i| i != current_idx).collect();
        rest.shuffle(&mut rand::rng());
        order.extend(rest);

        self.current = 0;
        self.shuffle_order = order;
    }

    fn start_new_round(&mut self) {
        use rand::seq::SliceRandom;
        let len = self.shuffle_order.len();
        let Some(&now) = self.shuffle_order.get(self.current) else {
            return;
        };
        if len < 3 {
            return;
        }
        let keep_apart = (len / 4).clamp(1, 3);
        let recent: Vec<usize> = self.shuffle_order[len.saturating_sub(keep_apart + 1)..].to_vec();
        let mut rest: Vec<usize> = self
            .shuffle_order
            .iter()
            .copied()
            .filter(|&index| index != now)
            .collect();
        rest.shuffle(&mut rand::rng());
        for slot in 0..keep_apart.min(rest.len()) {
            if recent.contains(&rest[slot])
                && let Some(swap) = (keep_apart..rest.len()).find(|&at| !recent.contains(&rest[at]))
            {
                rest.swap(slot, swap);
            }
        }
        self.shuffle_order = std::iter::once(now).chain(rest).collect();
        self.current = 0;
        self.history.clear();
        self.rounds += 1;
    }

    /// Position of a physical index inside the running permutation, or `None`
    /// when the permutation still doesn't cover it after repair.
    pub fn shuffle_position_of(&mut self, physical_idx: usize) -> Option<usize> {
        self.repair_shuffle_order();
        self.shuffle_order
            .iter()
            .position(|&idx| idx == physical_idx)
    }

    /// Make the permutation cover the whole queue again without disturbing the
    /// order it already has: missing entries are shuffled among themselves and
    /// appended rather than triggering a full reshuffle.
    pub fn repair_shuffle_order(&mut self) {
        let queue_len = self.items.len();
        if self.shuffle_order.len() == queue_len
            && self.shuffle_order.iter().all(|&idx| idx < queue_len)
            && self
                .shuffle_order
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                == queue_len
        {
            return;
        }
        self.shuffle_order = Self::repaired_order(&self.shuffle_order, queue_len);
    }

    pub fn repaired_order(order: &[usize], queue_len: usize) -> Vec<usize> {
        use rand::seq::SliceRandom;
        let mut seen = vec![false; queue_len];
        let mut repaired: Vec<usize> = Vec::with_capacity(queue_len);
        for &idx in order {
            if idx < queue_len && !seen[idx] {
                seen[idx] = true;
                repaired.push(idx);
            }
        }
        let mut missing: Vec<usize> = (0..queue_len).filter(|&idx| !seen[idx]).collect();
        missing.shuffle(&mut rand::rng());
        repaired.extend(missing);
        repaired
    }

    /// Remap a logical position after moving one entry from `from` to `to`.
    pub fn remap_queue_index(index: usize, from: usize, to: usize) -> usize {
        if index == from {
            to
        } else if from < to && index > from && index <= to {
            index - 1
        } else if to < from && index >= to && index < from {
            index + 1
        } else {
            index
        }
    }

    pub fn shift_indices_at_or_after(indices: &mut [usize], at: usize, by: usize) {
        for idx in indices {
            if *idx >= at {
                *idx += by;
            }
        }
    }

    pub fn swap(&mut self, from: usize, to: usize) {
        let len = if self.shuffle {
            self.shuffle_order.len()
        } else {
            self.items.len()
        };
        if from >= len || to >= len || from == to {
            return;
        }

        if self.shuffle {
            self.shuffle_order.swap(from, to);
        } else {
            self.items.swap(from, to);
        }

        if self.current == from {
            self.current = to;
        } else if self.current == to {
            self.current = from;
        }

        for idx in self.history.iter_mut() {
            if *idx == from {
                *idx = to;
            } else if *idx == to {
                *idx = from;
            }
        }
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        let len = if self.shuffle {
            self.shuffle_order.len()
        } else {
            self.items.len()
        };
        if from >= len || to >= len || from == to {
            return;
        }

        if self.shuffle {
            let idx = self.shuffle_order.remove(from);
            self.shuffle_order.insert(to, idx);
        } else {
            let track = self.items.remove(from);
            self.items.insert(to, track);
        }

        self.current = Self::remap_queue_index(self.current, from, to);
        for idx in self.history.iter_mut() {
            *idx = Self::remap_queue_index(*idx, from, to);
        }
    }

    /// Remove the entry at a logical position. Physical indices above the
    /// removed track shift down, so the permutation and history are remapped;
    /// history entries pointing at the removed position are dropped. `current`
    /// keeps its logical position (now the following track), clamped to the
    /// new tail.
    pub fn remove(&mut self, position: usize) -> Option<Track> {
        let physical = self.physical_index_of(position)?;
        if physical >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(physical);

        if self.shuffle {
            if position < self.shuffle_order.len() {
                self.shuffle_order.remove(position);
            }
        } else {
            self.shuffle_order.retain(|&idx| idx != physical);
        }
        for idx in self.shuffle_order.iter_mut() {
            if *idx > physical {
                *idx -= 1;
            }
        }

        self.history.retain(|&idx| idx != position);
        for idx in self.history.iter_mut() {
            if *idx > position {
                *idx -= 1;
            }
        }

        if position < self.current {
            self.current -= 1;
        }
        let len = self.items.len();
        if len == 0 {
            self.current = 0;
        } else if self.current >= len {
            self.current = len - 1;
        }
        Some(removed)
    }

    /// Hard reset for a backend switch: queue, history, permutation, position.
    pub fn clear(&mut self) {
        self.items.clear();
        self.history.clear();
        self.shuffle_order.clear();
        self.current = 0;
    }

    /// Restore a persisted queue. Returns the clamped logical position whose
    /// track exists, or `None` when the queue is empty or the position cannot
    /// resolve (the caller then shows an empty player).
    pub fn restore(
        &mut self,
        items: Vec<Track>,
        current_position: usize,
        shuffle_order: Vec<usize>,
        shuffle_enabled: bool,
    ) -> Option<usize> {
        self.history = Vec::new();
        self.items = items;
        self.shuffle = shuffle_enabled;
        self.shuffle_order = shuffle_order;

        let queue_len = self.items.len();
        if queue_len == 0 {
            self.current = 0;
            return None;
        }

        if self.shuffle {
            self.repair_shuffle_order();
        }

        let idx = current_position.min(queue_len - 1);
        if self.track_at(idx).is_none() {
            self.current = 0;
            return None;
        }
        self.current = idx;
        Some(idx)
    }

    /// A play-order window for `GET /v1/queue`: `(logical position, track)`
    /// pairs. Repairs the permutation first so every position resolves.
    pub fn window(&mut self, offset: usize, limit: usize) -> Vec<(usize, Track)> {
        if self.shuffle {
            self.repair_shuffle_order();
        }
        let len = self.items.len();
        (offset..len.min(offset.saturating_add(limit)))
            .filter_map(|pos| self.track_at(pos).cloned().map(|t| (pos, t)))
            .collect()
    }

    /// The whole queue in play order, with the permutation behind it (empty while shuffle is off).
    pub fn play_order(&mut self) -> (Vec<Track>, Vec<usize>) {
        if !self.shuffle {
            return (self.items.clone(), Vec::new());
        }
        self.repair_shuffle_order();
        let tracks = self
            .shuffle_order
            .iter()
            .filter_map(|&idx| self.items.get(idx).cloned())
            .collect();
        (tracks, self.shuffle_order.clone())
    }
}

#[cfg(test)]
mod tests;
