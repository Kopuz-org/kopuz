use super::*;

fn track(n: usize) -> Track {
    Track {
        id: reader::models::TrackId::Local(std::path::PathBuf::from(format!("/t/{n}.mp3"))),
        cover: None,
        album_id: String::new(),
        title: format!("t{n}"),
        artist: String::new(),
        album: String::new(),
        duration: 100,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: Vec::new(),
        artists: vec![],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

fn model(n: usize) -> QueueModel {
    let mut m = QueueModel::default();
    m.replace((0..n).map(track).collect());
    m
}

#[test]
fn a_looping_shuffle_deals_a_new_round_without_an_early_repeat() {
    let mut m = model(12);
    m.set_shuffle(true);
    m.set_loop_mode(LoopMode::Queue);
    let first: Vec<usize> = m.shuffle_order().to_vec();
    for _ in 0..11 {
        assert!(matches!(m.advance_next(), NextOutcome::Play(_)));
    }
    let closing: Vec<usize> = first[first.len() - 4..].to_vec();
    let NextOutcome::Play(next) = m.advance_next() else {
        panic!("a looping queue keeps going");
    };
    let opener = m.physical_index_of(next).expect("in range");
    assert_eq!(m.shuffle_order()[0], *first.last().expect("filled"));
    assert!(!closing.contains(&opener));
    let mut round: Vec<usize> = m.shuffle_order().to_vec();
    round.sort_unstable();
    assert_eq!(round, (0..12).collect::<Vec<_>>());
}

#[test]
fn a_crossfade_into_a_new_round_lands_where_the_advance_would() {
    let mut m = model(8);
    m.set_shuffle(true);
    m.set_loop_mode(LoopMode::Queue);
    for _ in 0..7 {
        m.advance_next();
    }
    let last = m.current_track().expect("playing").id.uid();
    let NextOutcome::Play(target) = m.peek_next() else {
        panic!("a looping queue keeps going");
    };
    assert_eq!(m.rounds(), 1);
    assert_eq!(m.current_track().expect("still playing").id.uid(), last);
    let target_uid = m.track_at(target).expect("in range").id.uid();

    let mut advanced = m.clone();
    assert_eq!(advanced.advance_next(), NextOutcome::Play(target));
    assert_eq!(advanced.rounds(), 1);
    assert_eq!(m.jump_to_position(target), Some(target));
    assert_eq!(m.current_track().expect("moved").id.uid(), target_uid);
}

#[test]
fn has_following_track_matches_end_of_queue() {
    use LoopMode::{None, Queue, Track};

    assert!(!QueueModel::has_following_track(0, 0, None));
    assert!(!QueueModel::has_following_track(0, 0, Queue));

    assert!(!QueueModel::has_following_track(0, 1, None));
    assert!(!QueueModel::has_following_track(4, 5, None));

    assert!(QueueModel::has_following_track(0, 5, None));
    assert!(QueueModel::has_following_track(3, 5, None));

    assert!(QueueModel::has_following_track(0, 1, Queue));
    assert!(QueueModel::has_following_track(4, 5, Queue));
    assert!(QueueModel::has_following_track(4, 5, Track));
}

#[test]
fn repaired_permutation_keeps_the_order_it_already_had() {
    let repaired = QueueModel::repaired_order(&[3, 0], 5);
    assert_eq!(&repaired[..2], &[3, 0]);
    assert_eq!(repaired.len(), 5);

    let mut covered = repaired;
    covered.sort_unstable();
    assert_eq!(covered, vec![0, 1, 2, 3, 4]);

    let repaired = QueueModel::repaired_order(&[2, 9, 2, 0], 3);
    assert_eq!(&repaired[..2], &[2, 0]);
    assert_eq!(repaired.len(), 3);
}

#[test]
fn insert_at_keeps_the_pointer_on_the_playing_track() {
    let mut m = model(3);
    m.jump_to(1);
    m.insert_at(0, vec![track(10), track(11)]);
    assert_eq!(m.len(), 5);
    assert_eq!(m.current_position(), 3);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t1".into())
    );
    assert_eq!(m.items()[0].title, "t10");
    assert_eq!(m.items()[1].title, "t11");

    let mut m = model(2);
    m.insert_at(99, vec![track(20)]);
    assert_eq!(m.items()[2].title, "t20");
    assert_eq!(m.current_position(), 0);
}

#[test]
fn insert_at_while_shuffling_splices_the_permutation() {
    let mut m = model(4);
    m.toggle_shuffle();
    m.insert_at(2, vec![track(30), track(31)]);
    assert_eq!(m.len(), 6);
    assert_eq!(m.shuffle_order().len(), 6);
    assert_eq!(m.track_at(2).map(|t| t.title.clone()), Some("t30".into()));
    assert_eq!(m.track_at(3).map(|t| t.title.clone()), Some("t31".into()));
    let mut covered: Vec<usize> = m.shuffle_order().to_vec();
    covered.sort_unstable();
    assert_eq!(covered, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t0".into())
    );
}

#[test]
fn advance_stops_at_end_without_loop_and_wraps_with_queue_loop() {
    let mut m = model(3);
    assert_eq!(m.advance_next(), NextOutcome::Play(1));
    assert_eq!(m.advance_next(), NextOutcome::Play(2));
    assert_eq!(m.advance_next(), NextOutcome::EndOfQueue);
    assert_eq!(m.current_position(), 2);

    m.set_loop_mode(LoopMode::Queue);
    assert_eq!(m.advance_next(), NextOutcome::Play(0));
}

#[test]
fn track_loop_replays_current_position() {
    let mut m = model(3);
    m.set_loop_mode(LoopMode::Track);
    assert_eq!(m.advance_next(), NextOutcome::Play(0));
    assert_eq!(m.current_position(), 0);
}

#[test]
fn previous_pops_history_before_falling_back() {
    let mut m = model(4);
    m.jump_to(2);
    assert_eq!(m.history(), &[0]);
    assert_eq!(m.previous_position(), Some(0));
    assert_eq!(m.previous_position(), None);

    m.set_loop_mode(LoopMode::Queue);
    assert_eq!(m.previous_position(), Some(3));
}

#[test]
fn shuffle_pins_current_track_and_collapse_restores_physical_index() {
    let mut m = model(5);
    m.jump_to(3);
    m.toggle_shuffle();
    assert!(m.shuffle());
    assert_eq!(m.current_position(), 0);
    assert_eq!(m.shuffle_order()[0], 3);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t3".into())
    );

    let mut covered = m.shuffle_order().to_vec();
    covered.sort_unstable();
    assert_eq!(covered, vec![0, 1, 2, 3, 4]);

    m.toggle_shuffle();
    assert!(!m.shuffle());
    assert_eq!(m.current_position(), 3);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t3".into())
    );
}

#[test]
fn insert_next_lands_after_current_and_shifts_history() {
    let mut m = model(3);
    m.jump_to(1);
    m.insert_next(vec![track(10), track(11)]);
    assert_eq!(m.len(), 5);
    assert_eq!(m.items()[2].title, "t10");
    assert_eq!(m.items()[3].title, "t11");
    assert_eq!(m.history(), &[0]);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t1".into())
    );

    let mut m = model(3);
    m.jump_to(0);
    m.jump_to(2);
    assert_eq!(m.history(), &[0]);
    m.insert_next(vec![track(10)]);
    assert_eq!(m.history(), &[0]);
    assert_eq!(m.items()[3].title, "t10");
}

#[test]
fn insert_next_while_shuffling_splices_the_permutation() {
    let mut m = model(4);
    m.toggle_shuffle();
    let before = m.shuffle_order().to_vec();
    m.insert_next(vec![track(10), track(11)]);
    assert_eq!(m.len(), 6);
    assert_eq!(m.shuffle_order().len(), 6);
    assert_eq!(m.shuffle_order()[1], 4);
    assert_eq!(m.shuffle_order()[2], 5);
    assert_eq!(m.shuffle_order()[0], before[0]);
    assert_eq!(m.track_at(1).map(|t| t.title.clone()), Some("t10".into()));
    assert_eq!(m.track_at(2).map(|t| t.title.clone()), Some("t11".into()));
}

#[test]
fn move_item_remaps_current_and_history() {
    let mut m = model(5);
    m.jump_to(1);
    m.jump_to(3);
    assert_eq!(m.history(), &[0, 1]);

    m.move_item(3, 0);
    assert_eq!(m.current_position(), 0);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t3".into())
    );
    assert_eq!(m.history(), &[1, 2]);

    assert_eq!(QueueModel::remap_queue_index(2, 0, 4), 1);
    assert_eq!(QueueModel::remap_queue_index(0, 0, 4), 4);
    assert_eq!(QueueModel::remap_queue_index(5, 0, 4), 5);
}

#[test]
fn swap_follows_current_and_history() {
    let mut m = model(4);
    m.jump_to(2);
    m.swap(2, 0);
    assert_eq!(m.current_position(), 0);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t2".into())
    );
    assert_eq!(m.history(), &[2]);
}

#[test]
fn remove_remaps_current_history_and_permutation() {
    let mut m = model(5);
    m.jump_to(1);
    m.jump_to(3);
    assert_eq!(m.history(), &[0, 1]);

    let removed = m.remove(1).expect("removed");
    assert_eq!(removed.title, "t1");
    assert_eq!(m.len(), 4);
    assert_eq!(m.current_position(), 2);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t3".into())
    );
    assert_eq!(m.history(), &[0]);

    let removed = m.remove(3);
    assert!(removed.is_none() || m.len() == 3);
}

#[test]
fn remove_last_position_clamps_current() {
    let mut m = model(2);
    m.jump_to(1);
    m.remove(1).expect("removed");
    assert_eq!(m.current_position(), 0);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t0".into())
    );

    m.remove(0).expect("removed");
    assert!(m.is_empty());
    assert_eq!(m.current_position(), 0);
    assert!(m.current_track().is_none());
}

#[test]
fn remove_while_shuffling_keeps_a_valid_permutation() {
    let mut m = model(5);
    m.toggle_shuffle();
    let victim_position = 2;
    let victim_title = m.track_at(victim_position).map(|t| t.title.clone());
    m.remove(victim_position).expect("removed");
    assert_eq!(m.len(), 4);
    assert_eq!(m.shuffle_order().len(), 4);
    let mut covered = m.shuffle_order().to_vec();
    covered.sort_unstable();
    assert_eq!(covered, vec![0, 1, 2, 3]);
    for pos in 0..4 {
        let title = m.track_at(pos).map(|t| t.title.clone());
        assert!(title.is_some());
        assert_ne!(title, victim_title);
    }
}

#[test]
fn empty_replace_resets_pointer_history_and_permutation() {
    let mut m = model(10);
    m.toggle_shuffle();
    m.jump_to_position(7);
    m.replace(Vec::new());
    assert!(m.is_empty());
    assert_eq!(m.current_position(), 0);
    assert!(m.history().is_empty());
    assert!(m.shuffle_order().is_empty());
    assert!(m.current_track().is_none());

    m.add(vec![track(0), track(1), track(2)]);
    assert_eq!(m.current_position(), 0);
    assert_eq!(m.shuffle_order().len(), 3);
    assert_eq!(
        m.current_track().map(|t| t.title.clone()),
        Some("t0".into())
    );
}

#[test]
fn restore_clamps_out_of_range_positions() {
    let mut m = QueueModel::default();
    let restored = m.restore((0..3).map(track).collect(), 9, vec![], false);
    assert_eq!(restored, Some(2));
    assert_eq!(m.current_position(), 2);

    let mut m = QueueModel::default();
    assert_eq!(m.restore(Vec::new(), 3, vec![], true), None);
    assert_eq!(m.current_position(), 0);
}

#[test]
fn restore_repairs_invalid_shuffle_order() {
    let mut m = QueueModel::default();
    assert_eq!(
        m.restore((0..3).map(track).collect(), 1, vec![8, 9, 10], true),
        Some(1)
    );
    let mut order = m.shuffle_order().to_vec();
    order.sort_unstable();
    assert_eq!(order, vec![0, 1, 2]);
    assert!(m.current_track().is_some());
}

#[test]
fn window_lists_play_order_and_repairs_stale_permutations() {
    let mut m = model(4);
    let win = m.window(1, 2);
    assert_eq!(win.len(), 2);
    assert_eq!(win[0].0, 1);
    assert_eq!(win[0].1.title, "t1");

    let mut m = model(4);
    m.toggle_shuffle();
    m.add(vec![track(10)]);
    let win = m.window(0, 10);
    assert_eq!(win.len(), 5);
    let mut physical: Vec<usize> = m.shuffle_order().to_vec();
    physical.sort_unstable();
    assert_eq!(physical, vec![0, 1, 2, 3, 4]);
}

fn explicit(n: usize) -> Track {
    Track {
        explicit: true,
        ..track(n)
    }
}

#[test]
fn next_steps_over_refused_tracks_and_ends_when_only_they_remain() {
    let mut m = QueueModel::default();
    m.replace(vec![track(0), explicit(1), track(2), explicit(3)]);
    m.jump_to(0);
    let clean = |t: &Track| !t.explicit;

    assert_eq!(m.advance_next_where(clean), NextOutcome::Play(2));
    assert_eq!(m.history(), &[0]);
    assert_eq!(m.peek_next_where(clean), NextOutcome::EndOfQueue);
    assert_eq!(m.advance_next_where(clean), NextOutcome::EndOfQueue);
    assert_eq!(m.current_position(), 2);
    assert_eq!(
        m.peek_next(),
        NextOutcome::Play(3),
        "the plain decision is unchanged"
    );

    m.set_loop_mode(LoopMode::Queue);
    assert_eq!(m.peek_next_where(clean), NextOutcome::Play(0));
}

#[test]
fn without_explicit_keeps_the_start_on_the_track_it_named() {
    let tracks = vec![explicit(0), track(1), explicit(2), track(3)];
    let (kept, start) = without_explicit(tracks.clone(), Some(3));
    assert_eq!(
        kept.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["t1", "t3"]
    );
    assert_eq!(start, Some(1));
    // An explicit start moves to the next kept track.
    assert_eq!(without_explicit(tracks.clone(), Some(2)).1, Some(1));
    assert_eq!(without_explicit(tracks.clone(), Some(0)).1, Some(0));
    assert_eq!(without_explicit(tracks, None).1, None);
    let (kept, _) = without_explicit(vec![explicit(0)], Some(0));
    assert!(kept.is_empty());
}

fn titles(m: &mut QueueModel) -> Vec<String> {
    m.play_order().0.into_iter().map(|t| t.title).collect()
}

#[test]
fn clear_from_drops_the_tail_and_the_history_that_pointed_into_it() {
    for shuffle in [false, true] {
        let mut m = model(6);
        m.set_shuffle(shuffle);
        m.jump_to_position(4);
        m.jump_to_position(1);
        assert_eq!(m.history().len(), 2);
        let before = titles(&mut m);

        assert!(m.clear_from(2));
        assert_eq!(titles(&mut m), before[..2].to_vec());
        assert_eq!(m.current_position(), 1);
        assert_eq!(
            m.history().len(),
            1,
            "the entry at position 4 went with its track"
        );
        assert!(!m.clear_from(2), "nothing left to clear");
    }
}

#[test]
fn replace_from_keeps_what_was_before_it() {
    for shuffle in [false, true] {
        let mut m = model(5);
        m.set_shuffle(shuffle);
        m.jump_to_position(2);
        let before = titles(&mut m);

        m.replace_from(3, vec![track(20), track(21)]);
        let mut expected = before[..3].to_vec();
        expected.extend(["t20".to_string(), "t21".to_string()]);
        assert_eq!(titles(&mut m), expected);
        assert_eq!(m.len(), 5);
    }
}

#[test]
fn shuffle_from_moves_history_entries_with_their_tracks() {
    for shuffle in [false, true] {
        let mut m = QueueModel::default();
        m.replace((0..30).map(track).collect());
        m.set_shuffle(shuffle);
        m.jump_to_position(20);
        m.jump_to_position(1);
        let before = titles(&mut m);
        let remembered = m.history().to_vec();

        m.shuffle_from(2);
        let after = titles(&mut m);
        assert_eq!(after[..2], before[..2]);
        assert_ne!(after, before);
        for (old, new) in remembered.iter().zip(m.history()) {
            assert_eq!(before[*old], after[*new]);
        }
    }
}
