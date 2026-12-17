use super::paxsenix::{best_itunes_song, paxsenix_apple_to_lyrics};
use super::*;

#[test]
fn a_run_is_conclusive_until_a_provider_cannot_be_reached() {
    let reach = ProviderReach::default();
    assert!(reach.every_provider_answered());

    reach.unreachable();

    assert!(!reach.every_provider_answered());
}

#[test]
fn parses_regular_lrc_lines() {
    let lines = parse_lrc("[00:01.00]Hello\n[00:02.50]World");

    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].start_time, 1.0);
    assert_eq!(lines[0].text, "Hello");
    assert!(lines[0].chunks.is_empty());
    assert_eq!(lines[1].start_time, 2.5);
    assert_eq!(lines[1].text, "World");
}

#[test]
fn parses_enhanced_lrc_word_timestamps() {
    let lines = parse_lrc("[00:10.00]<00:10.10>Hello <00:10.60>world");

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].start_time, 10.0);
    assert_eq!(lines[0].text, "Hello world");
    assert_eq!(lines[0].chunks.len(), 2);
    assert_eq!(lines[0].chunks[0].start_time, 10.1);
    assert_eq!(lines[0].chunks[0].text, "Hello ");
    assert_eq!(lines[0].chunks[1].start_time, 10.6);
    assert_eq!(lines[0].chunks[1].text, "world");
}

#[test]
fn duplicate_lrc_timestamps_preserve_chunks() {
    let lines = parse_lrc("[00:10.00]Translation\n[00:10.00]<00:10.10>Hello <00:10.60>world");

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "Translation\n(Hello world)");
    assert_eq!(lines[0].chunks.len(), 2);
    assert_eq!(lines[0].chunks[0].start_time, 10.1);
    assert_eq!(lines[0].chunks[0].text, "Hello ");
    assert_eq!(lines[0].chunks[1].start_time, 10.6);
    assert_eq!(lines[0].chunks[1].text, "world");
}

#[test]
fn detects_word_timed_lyrics() {
    let line_only = Lyrics::Synced(parse_lrc("[00:01.00]Hello"));
    let single_chunk = Lyrics::Synced(parse_lrc("[00:01.00]<00:01.10>Hello"));
    let word_timed = Lyrics::Synced(parse_lrc("[00:01.00]<00:01.10>Hello <00:01.50>world"));

    assert!(!has_word_timestamps(&line_only));
    assert!(!has_word_timestamps(&single_chunk));
    assert!(has_word_timestamps(&word_timed));
}

#[test]
fn lyrics_log_key_is_hashed() {
    let key = "/Users/someone/Music/private-library/song.flac";
    let logged = log_lyrics_key_hash(key);

    assert_eq!(logged.len(), 16);
    assert!(logged.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!logged.contains("/Users"));
    assert_ne!(logged, key);
}

#[test]
fn a_plugin_answer_reads_as_synced_plain_or_nothing() {
    let synced = from_lrc("[00:01.00]Hello\n[00:02.50]World").expect("words");
    assert!(matches!(synced, Lyrics::Synced(lines) if lines.len() == 2));
    assert_eq!(
        from_lrc("[00:00.00]First\n[00:00.00]Second"),
        Some(Lyrics::Plain("First\nSecond".into()))
    );
    assert_eq!(
        from_lrc("No timing here\n"),
        Some(Lyrics::Plain("No timing here".into()))
    );
    assert_eq!(from_lrc("  \n"), None);
    assert_eq!(
        from_lrc("[ar:Someone]\nI <3 you\n[Chorus]"),
        Some(Lyrics::Plain("I <3 you\n[Chorus]".into())),
        "only LRC's own tags are taken out"
    );
    assert_eq!(
        from_lrc("[ar:Someone]\n[ti:Song]\n"),
        None,
        "metadata alone is no lyrics"
    );
}

#[test]
fn rejects_multi_line_lrc_without_progressing_timestamps() {
    assert!(lrc_has_usable_timing("[00:00.00]Only line"));
    assert!(lrc_has_usable_timing("[00:00.00]First\n[00:01.00]Second"));
    assert!(!lrc_has_usable_timing("[00:00.00]First\n[00:00.00]Second"));
}

#[test]
fn lrclib_falls_back_to_plain_when_synced_lrc_has_no_progressing_timestamps() {
    let response = LrcLibResponse {
        synced_lyrics: Some("[00:00.00]First\n[00:00.00]Second".to_string()),
        plain_lyrics: Some("First\nSecond".to_string()),
    };

    let lyrics = extract_from_lrclib_response(&response).expect("plain lyrics should convert");
    assert_eq!(lyrics, Lyrics::Plain("First\nSecond".to_string()));
}

/// A streamed track has no `.lrc` beside it, so taking one for a file would
/// end the search early whenever local lyrics are preferred.
#[test]
fn every_streaming_service_counts_as_remote() {
    for path in [
        "ytmusic:r9jGBwgzEzA",
        "spotify:4uLU6hMCjMI75M1A2tKUQC",
        "soundcloud:123",
        "nextcloud:files/song.mp3",
        "jellyfin:abc",
    ] {
        assert!(super::is_remote_track(path), "{path}");
    }
    assert!(!super::is_remote_track("/music/song.flac"));
    assert!(!super::is_remote_track(r"C:\Music\song.flac"));
}

#[test]
fn converts_paxsenix_apple_syllable_lyrics() {
    let response = PaxsenixAppleLyricsResponse {
        content: vec![PaxsenixAppleLyricLine {
            text: vec![
                PaxsenixAppleLyricPart {
                    text: "Hel".to_string(),
                    timestamp: Some(10100),
                    part: true,
                },
                PaxsenixAppleLyricPart {
                    text: "lo".to_string(),
                    timestamp: Some(10300),
                    part: false,
                },
                PaxsenixAppleLyricPart {
                    text: "world".to_string(),
                    timestamp: Some(10600),
                    part: false,
                },
            ],
            background_text: Vec::new(),
            timestamp: 10000,
            endtime: Some(11000),
            background: false,
            opposite_turn: false,
        }],
        lrc: None,
        plain: None,
    };

    let Lyrics::Synced(lines) = paxsenix_apple_to_lyrics(response).expect("lyrics should convert")
    else {
        panic!("apple lyrics should be synced");
    };

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].start_time, 10.0);
    assert_eq!(lines[0].text, "Hello world");
    assert_eq!(lines[0].chunks.len(), 3);
    assert_eq!(lines[0].chunks[0].start_time, 10.1);
    assert_eq!(lines[0].chunks[0].text, "Hel");
    assert_eq!(lines[0].chunks[2].start_time, 10.6);
    assert_eq!(lines[0].chunks[2].text, " world");
}

#[test]
fn skips_untimed_paxsenix_apple_content() {
    let response = PaxsenixAppleLyricsResponse {
        content: vec![PaxsenixAppleLyricLine {
            text: vec![PaxsenixAppleLyricPart {
                text: "Untimed".to_string(),
                timestamp: None,
                part: false,
            }],
            background_text: Vec::new(),
            timestamp: 0,
            endtime: Some(0),
            background: false,
            opposite_turn: false,
        }],
        lrc: None,
        plain: Some("Untimed".to_string()),
    };

    let lyrics = paxsenix_apple_to_lyrics(response).expect("plain lyrics should convert");
    assert_eq!(lyrics, Lyrics::Plain("Untimed".to_string()));
}

#[test]
fn splits_paxsenix_apple_background_text() {
    let response = PaxsenixAppleLyricsResponse {
        content: vec![
            PaxsenixAppleLyricLine {
                text: vec![
                    PaxsenixAppleLyricPart {
                        text: "Looking".to_string(),
                        timestamp: Some(10000),
                        part: false,
                    },
                    PaxsenixAppleLyricPart {
                        text: "for".to_string(),
                        timestamp: Some(10500),
                        part: false,
                    },
                ],
                background_text: vec![PaxsenixAppleLyricPart {
                    text: "Echo".to_string(),
                    timestamp: Some(10800),
                    part: false,
                }],
                timestamp: 10000,
                endtime: Some(12000),
                background: true,
                opposite_turn: true,
            },
            PaxsenixAppleLyricLine {
                text: vec![PaxsenixAppleLyricPart {
                    text: "Next".to_string(),
                    timestamp: Some(10600),
                    part: false,
                }],
                background_text: Vec::new(),
                timestamp: 10600,
                endtime: Some(13000),
                background: false,
                opposite_turn: true,
            },
        ],
        lrc: None,
        plain: None,
    };

    let Lyrics::Synced(lines) = paxsenix_apple_to_lyrics(response).expect("lyrics should convert")
    else {
        panic!("apple lyrics should be synced");
    };

    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].text, "Looking for");
    assert!(!lines[0].background);
    assert!(lines[0].opposite_turn);
    assert_eq!(lines[0].parent_line_index, None);
    assert_eq!(lines[1].text, "Echo");
    assert!(lines[1].background);
    assert!(lines[1].opposite_turn);
    assert_eq!(lines[1].parent_line_index, Some(0));
    assert_eq!(lines[1].start_time, 10.8);
    assert_eq!(lines[2].text, "Next");
    assert_eq!(lines[2].parent_line_index, None);
}

#[test]
fn itunes_selector_checks_duration() {
    let songs = vec![
        ItunesSong {
            track_id: 1,
            track_name: "Somebody Told Me".to_string(),
            artist_name: "The Killers".to_string(),
            track_time_millis: Some(230_000),
        },
        ItunesSong {
            track_id: 2,
            track_name: "Somebody Told Me".to_string(),
            artist_name: "The Killers".to_string(),
            track_time_millis: Some(197_200),
        },
    ];

    let selected = best_itunes_song(&songs, "Somebody Told Me The Killers", 198)
        .expect("a duration-matched result should be selected");

    assert_eq!(selected.track_id, 2);
}
