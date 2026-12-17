use super::*;

#[test]
fn a_cache_hit_reads_straight_through() {
    let mut t = ProgressiveTrack::ready(vec![5u8; 10]);
    let mut all = Vec::new();
    t.read_to_end(&mut all).unwrap();
    assert_eq!(all, vec![5u8; 10]);
    assert_eq!(t.total_size(), 10);
}

#[test]
fn seeking_is_free_and_absolute() {
    let mut t = ProgressiveTrack::ready((0u8..100).collect());
    assert_eq!(t.seek(SeekFrom::End(-10)).unwrap(), 90);
    assert_eq!(t.seek(SeekFrom::Start(5)).unwrap(), 5);
    assert_eq!(t.seek(SeekFrom::Current(3)).unwrap(), 8);

    assert_eq!(t.seek(SeekFrom::Start(1_000)).unwrap(), 100);
    assert!(t.seek(SeekFrom::Start(0)).is_ok());
    assert!(t.seek(SeekFrom::Current(-1)).is_err());
}

#[test]
fn reading_after_a_seek_returns_that_region() {
    let mut t = ProgressiveTrack::ready((0u8..100).collect());
    t.seek(SeekFrom::Start(90)).unwrap();
    let mut tail = Vec::new();
    t.read_to_end(&mut tail).unwrap();
    assert_eq!(tail, (90u8..100).collect::<Vec<_>>());
}

/// The seam that makes on-demand decryption cheap: a read must map to just
/// the samples it overlaps, not the whole track.
#[test]
fn a_read_touches_only_overlapping_samples() {
    let samples: Vec<cenc::EncryptedSample> = (0..10)
        .map(|i| cenc::EncryptedSample {
            start: 100 + i * 10,
            len: 10,
            iv: [0; 16],
            subs: Vec::new(),
        })
        .collect();

    let first = |start: usize| samples.partition_point(|s| s.end() <= start);
    assert_eq!(first(0), 0, "a read before any sample starts at sample 0");
    assert_eq!(first(100), 0);
    assert_eq!(first(109), 0, "mid-sample reads include that sample");
    assert_eq!(first(110), 1);
    assert_eq!(first(195), 9);
    assert_eq!(first(200), 10, "past the last sample selects none");
}

/// A chunk sink fills the buffer from the front and never past the end, so a
/// server that sends more than it promised can't overflow it.
#[test]
fn the_sink_fills_forward_and_is_bounded() {
    let (track, sink) = ProgressiveTrack::streaming(10);
    sink.push(&[1, 2, 3]);
    sink.push(&[4, 5]);
    {
        let s = track.state.lock().unwrap();
        assert_eq!(s.downloaded, 5);
        assert_eq!(&s.buf[..5], &[1, 2, 3, 4, 5]);
        assert_eq!(&s.buf[5..], &[0; 5], "the rest is padding");
    }

    sink.push(&[9; 100]);
    let s = track.state.lock().unwrap();
    assert_eq!(s.downloaded, 10);
    assert_eq!(s.buf.len(), 10);
}

/// Without this the probe's end-of-file read would block until the whole file
/// had downloaded, which is exactly the wait streaming exists to remove.
#[test]
fn a_read_in_the_probe_tail_does_not_wait() {
    let total = 64 * 1024;
    let (mut track, _sink) = ProgressiveTrack::streaming(total as u64);

    track.seek(SeekFrom::End(-160)).unwrap();
    let mut buf = [0u8; 160];
    let started = Instant::now();
    let n = track
        .read(&mut buf)
        .expect("tail reads are served from padding");
    assert_eq!(n, 160);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "tail read waited {:?}",
        started.elapsed()
    );
}

/// A read below the tail carve-out with nothing downloaded must not be served
/// from padding — silently returning zeros would be decoded as audio.
#[test]
fn a_read_below_the_tail_waits_and_then_reports_the_stall() {
    let total = 1024 * 1024;
    let (mut track, sink) = ProgressiveTrack::streaming(total as u64);

    sink.fail("connection reset".to_string());
    let mut buf = [0u8; 1024];
    let err = track
        .read(&mut buf)
        .expect_err("a failed download must error");
    assert!(err.to_string().contains("connection reset"), "{err}");
}

/// Turn a cached track back into something that indexes like the ciphertext it
/// came from.
///
/// [`cenc::relabel`] rewrites the audio sample entry's 4-byte type from `enca` to
/// `mp4a` and nothing else, so putting it back restores the `sinf`/`tenc` boxes
/// the fragment walk looks for. The sample *data* stays cleartext, which
/// indexing doesn't care about — it reads offsets, sizes and IVs.
///
/// Located structurally: `frma` holds the literal `mp4a` too, so searching for
/// it finds the wrong four bytes. An `stsd` body is
/// `[version+flags:4][entry_count:4]` then sample entry boxes, putting the
/// first entry's type at a fixed offset from `stsd`.
fn restore_enca(bytes: &mut [u8]) -> bool {
    let Some(stsd) = bytes.windows(4).position(|w| w == b"stsd") else {
        return false;
    };
    let entry_type = stsd + 16;
    if entry_type + 4 > bytes.len() || &bytes[entry_type..entry_type + 4] != b"mp4a" {
        return false;
    }
    bytes[entry_type..entry_type + 4].copy_from_slice(b"enca");
    true
}

/// Feeds a real fMP4 through the sink in chunks — the only way to exercise the
/// incremental re-walk against genuine box structure without a live download.
///
/// This is the test that caught the relabel eating the `enca` box the walk
/// needs: the first re-index lands before the first fragment is complete, so it
/// finds the init segment and no samples, and relabelling there froze the index
/// for the rest of the track.
///
/// Ignored: needs a cached Apple Music track. No CDM is involved.
#[test]
#[ignore = "needs a cached Apple Music track"]
fn the_index_grows_monotonically_as_chunks_arrive() {
    let dir =
        std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".cache/kopuz/applemusic");
    let Some(path) = std::fs::read_dir(&dir).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "m4a"))
    }) else {
        return;
    };
    let mut bytes = std::fs::read(&path).expect("read track");
    if !restore_enca(&mut bytes) {
        return;
    }
    let total = bytes.len();

    let (track, sink) = ProgressiveTrack::streaming(total as u64);
    let mut last_frontier = 0usize;
    let mut last_samples = 0usize;
    for chunk in bytes.chunks(64 * 1024) {
        sink.push(chunk);
        let mut s = track.state.lock().unwrap();
        s.reindex();
        let (frontier, samples, downloaded) = (s.frontier(), s.layout.samples.len(), s.downloaded);
        assert!(
            frontier >= last_frontier,
            "frontier went backwards: {last_frontier} -> {frontier}"
        );
        assert!(
            samples >= last_samples,
            "sample count shrank: {last_samples} -> {samples}"
        );
        assert!(
            frontier <= downloaded,
            "indexed to {frontier}, only {downloaded} downloaded"
        );
        last_frontier = frontier;
        last_samples = samples;
    }
    sink.finish();

    let s = track.state.lock().unwrap();
    assert_eq!(s.downloaded, total);
    assert!(s.patched, "the init segment should end up relabelled");
    assert!(last_samples > 0, "no samples were ever indexed");

    let shortfall = total - s.frontier();
    assert!(
        shortfall < 64 * 1024,
        "index stopped {shortfall} bytes short with {} samples",
        s.layout.samples.len()
    );
}

/// `finish` releases readers even when the body arrived short, so a truncated
/// download surfaces as a decode error rather than a hang.
#[test]
fn finishing_short_releases_waiters() {
    let (mut track, sink) = ProgressiveTrack::streaming(1024 * 1024);
    sink.push(&[0u8; 1024]);
    sink.finish();
    let mut buf = [0u8; 4096];
    let started = Instant::now();
    assert!(track.read(&mut buf).is_ok());
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// A cache hit has nothing left to decrypt, so a download of one must not
/// sit waiting for a fill that will never run.
#[test]
fn a_cache_hit_is_already_complete_for_a_download() {
    let bytes = vec![7u8; 4096];
    let track = ProgressiveTrack::ready(bytes.clone());
    track.request_all();
    let started = Instant::now();
    assert_eq!(
        track.wait_until_decrypted().expect("already decrypted"),
        bytes
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// The background fill paces itself against the playhead. A download has no
/// playhead, so without `request_all` it would decrypt one lookahead window
/// and park — this pins that the throttle is what moves.
#[test]
fn requesting_everything_moves_the_playhead_to_the_end() {
    let (track, _sink) = ProgressiveTrack::streaming(8 * 1024 * 1024);
    assert_eq!(track.read_pos.load(Ordering::Relaxed), 0);
    track.request_all();
    assert_eq!(track.read_pos.load(Ordering::Relaxed), 8 * 1024 * 1024);
}

/// The fill thread has three ways out — finished, decrypt error, and giving
/// up on fragments — and a waiting downloader has to be released on all of
/// them. This drives the one that isn't the happy path.
#[test]
fn a_failed_track_releases_a_waiting_download() {
    let (track, sink) = ProgressiveTrack::streaming(1024 * 1024);
    sink.fail("asset truncated".to_string());
    track.request_all();
    let started = Instant::now();
    let err = track.wait_until_decrypted().expect_err("the track failed");
    assert!(err.contains("truncated"), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "must not wait on a fill that never runs"
    );
}

/// The fill stops for three reasons and only one of them is success, but
/// just one records an error. A downloader that trusted the byte count
/// alone would write a part-encrypted track to the cache and keep it — so
/// every way of falling short has to be rejected here.
#[test]
fn only_a_wholly_decrypted_track_counts_as_done() {
    let whole = [true, true, true];
    assert_eq!(shortfall(1000, 1000, true, &whole), None);

    assert_eq!(shortfall(1000, 1000, true, &[]), None);

    let short = shortfall(900, 1000, true, &whole).expect("bytes missing");
    assert!(short.contains("900 of 1000"), "{short}");

    let unfinished = shortfall(1000, 1000, false, &whole).expect("never finished");
    assert!(unfinished.contains("never finished"), "{unfinished}");

    let partial =
        shortfall(1000, 1000, true, &[true, false, false]).expect("samples still encrypted");
    assert!(partial.contains("2 of 3"), "{partial}");
}
