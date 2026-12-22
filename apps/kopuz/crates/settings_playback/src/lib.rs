//! Settings: offline downloads, metadata, the player and the tools category.

mod equalizer;
mod logs;
mod replay_gain;

use api::schema::FieldSpec;
use components::format::{t, t_with};
use components::settings::{
    Choice, SettingRow, SliderRow, Toggle, on_slider_change, section, set_slider, slider_state,
    toggle_row,
};
use components::{
    Callout, CalloutTone, EmptyState, FieldChanged, Loading, Lockable as _, SchemaForm, icons,
    phone, style,
};
use config::{
    AUDIO_BUFFER_FRAMES_OPTIONS, ChannelMode, DEFAULT_LYRICS_PROVIDERS, DeviceChangeBehavior,
    FIXED_SAMPLE_RATES, LYRICS_OFFSET_LIMIT_MS, LibraryEdit, LyricsEdit, OfflineQuality,
    PlaybackEdit, ReplayGainMode, RomanizeScripts, SampleRateMode, SettingsEdit, StreamQuality,
    SystemEdit,
};
use equalizer::Equalizer;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::SliderState;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled, Subscription, Window, div,
};
use link::Link;
use store::{ConfigModel, Notices, PlayerModel, Query, SourcesModel};

const CROSSFADE_MAX_SECONDS: f32 = 12.0;
const VOLUME_STEP_MIN_PERCENT: f32 = 1.0;
const VOLUME_STEP_MAX_PERCENT: f32 = 50.0;
const LYRICS_OFFSET_STEP_MS: f32 = 50.0;

pub struct PlaybackSettings {
    artwork: Entity<SchemaForm>,
    artwork_settings: Entity<Query<Vec<FieldSpec>>>,
    output_devices: Entity<Query<Vec<api::OutputDevice>>>,
    crossfade: Entity<SliderState>,
    volume_scroll: Entity<SliderState>,
    lyrics_offset: Entity<SliderState>,
    equalizer: Entity<Equalizer>,
    preamp: Entity<SliderState>,
    fallback_gain: Entity<SliderState>,
    log_collection_url: Entity<InputState>,
    last_log_url: String,
    section: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl PlaybackSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = ConfigModel::global(cx);
        let (crossfade_seconds, volume_step, lyrics_offset_ms, gain, initial_log_url) = {
            let current = config.read(cx).config();
            (
                current.playback.crossfade_seconds,
                current.playback.volume_scroll_step,
                current.lyrics.lyrics_offset_ms,
                current.playback.replay_gain,
                current.system.log_collection_url.clone(),
            )
        };
        let log_collection_url = cx.new(|cx| {
            let mut input =
                InputState::new(window, cx).placeholder(config::DEFAULT_LOG_COLLECTION_URL);
            input.set_value(initial_log_url.clone(), window, cx);
            input
        });
        let crossfade =
            cx.new(|_| slider_state(0.0, CROSSFADE_MAX_SECONDS, 1.0, crossfade_seconds as f32));
        let volume_scroll = cx.new(|_| {
            slider_state(
                VOLUME_STEP_MIN_PERCENT,
                VOLUME_STEP_MAX_PERCENT,
                1.0,
                volume_percent(volume_step),
            )
        });
        let limit = LYRICS_OFFSET_LIMIT_MS as f32;
        let lyrics_offset = cx.new(|_| {
            slider_state(
                -limit,
                limit,
                LYRICS_OFFSET_STEP_MS,
                lyrics_offset_ms as f32,
            )
        });

        let artwork = cx.new(|cx| SchemaForm::new(Vec::new(), window, cx));
        let artwork_settings =
            cx.new(|cx| Query::new(&[], |api| async move { api.artwork_settings().await }, cx));
        let output_devices =
            cx.new(|cx| Query::new(&[], |api| async move { api.output_devices().await }, cx));
        let equalizer = cx.new(|cx| Equalizer::new(window, cx));
        let (preamp, preamp_moved) =
            replay_gain::gain_slider(gain.preamp_db, |gain, db| gain.preamp_db = db, cx);
        let (fallback_gain, fallback_moved) = replay_gain::gain_slider(
            gain.fallback_gain_db,
            |gain, db| gain.fallback_gain_db = db,
            cx,
        );

        let player = PlayerModel::global(cx);
        let subscriptions = vec![
            cx.observe_in(&config, window, |this, _, window, cx| this.sync(window, cx)),
            // The auto-offset row reads the engine's measured output latency.
            cx.observe(&player, |_, _, cx| cx.notify()),
            // Which player rows show is the active source's answer.
            cx.observe(&SourcesModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&output_devices, |_, _, cx| cx.notify()),
            preamp_moved,
            fallback_moved,
            cx.observe_in(&artwork_settings, window, Self::adopt_artwork),
            cx.subscribe_in(&artwork, window, Self::save_artwork),
            on_slider_change(
                &crossfade,
                cx,
                ConfigModel::writer(|value: f32| {
                    SettingsEdit::Playback(PlaybackEdit::CrossfadeSeconds(
                        value.clamp(0.0, CROSSFADE_MAX_SECONDS) as u8,
                    ))
                }),
            ),
            on_slider_change(
                &volume_scroll,
                cx,
                ConfigModel::writer(|value: f32| {
                    SettingsEdit::Playback(PlaybackEdit::VolumeScrollStep(
                        value.clamp(VOLUME_STEP_MIN_PERCENT, VOLUME_STEP_MAX_PERCENT) / 100.0,
                    ))
                }),
            ),
            on_slider_change(
                &lyrics_offset,
                cx,
                ConfigModel::writer(|value: f32| {
                    SettingsEdit::Lyrics(LyricsEdit::LyricsOffsetMs(
                        (value as i32).clamp(-LYRICS_OFFSET_LIMIT_MS, LYRICS_OFFSET_LIMIT_MS),
                    ))
                }),
            ),
        ];

        Self {
            section: None,
            artwork,
            artwork_settings,
            output_devices,
            crossfade,
            volume_scroll,
            lyrics_offset,
            equalizer,
            preamp,
            fallback_gain,
            log_collection_url,
            last_log_url: initial_log_url,
            _subscriptions: subscriptions,
        }
    }

    fn save_log_collection_url(&mut self, cx: &mut Context<Self>) {
        let trimmed = self.log_collection_url.read(cx).value().trim().to_string();
        let value = if trimmed.is_empty() {
            config::DEFAULT_LOG_COLLECTION_URL.to_string()
        } else {
            trimmed
        };
        ConfigModel::edit(
            cx,
            SettingsEdit::System(SystemEdit::LogCollectionUrl(value)),
        );
    }

    /// Follow the config, so a daemon-side change or a managed file moves the sliders too.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = ConfigModel::global(cx);
        let (crossfade, volume, offset, gain, log_url) = {
            let config = model.read(cx).config();
            (
                config.playback.crossfade_seconds as f32,
                volume_percent(config.playback.volume_scroll_step),
                config.lyrics.lyrics_offset_ms as f32,
                config.playback.replay_gain,
                config.system.log_collection_url.clone(),
            )
        };
        set_slider(&self.crossfade, crossfade, window, cx);
        set_slider(&self.volume_scroll, volume, window, cx);
        set_slider(&self.lyrics_offset, offset, window, cx);
        set_slider(&self.preamp, gain.preamp_db, window, cx);
        set_slider(&self.fallback_gain, gain.fallback_gain_db, window, cx);
        if log_url != self.last_log_url {
            self.last_log_url = log_url.clone();
            self.log_collection_url
                .update(cx, |input, cx| input.set_value(log_url, window, cx));
        }
        cx.notify();
    }

    /// The daemon owns which artwork providers exist; a settled read is the whole form.
    fn adopt_artwork(
        &mut self,
        query: Entity<Query<Vec<FieldSpec>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let query = query.read(cx);
        if query.is_loading() {
            return;
        }
        let Some(specs) = query.value().cloned() else {
            return;
        };
        let locked = ConfigModel::global(cx).read(cx).locked_names();
        self.artwork
            .update(cx, |form, cx| form.sync(specs, locked, false, window, cx));
    }

    fn save_artwork(
        &mut self,
        form: &Entity<SchemaForm>,
        event: &FieldChanged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = event.0.clone();
        let key = value.key.clone();
        let form = form.downgrade();
        let call = Link::global(cx)
            .call(move |api| async move { api.set_artwork_settings(vec![value]).await });
        cx.spawn_in(window, async move |this, cx| match call.await {
            Ok(_) => {
                this.update(cx, |this, cx| {
                    this.artwork_settings
                        .update(cx, |query, cx| query.refresh(cx));
                })
                .ok();
            }
            // The form is showing an answer the daemon never took; put the held one back.
            Err(error) => {
                tracing::warn!(%error, "could not save the artwork settings");
                form.update_in(cx, |form, window, cx| {
                    form.revert(&key, window, cx);
                    Notices::failed(&error, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn offline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let quality = ConfigModel::global(cx)
            .read(cx)
            .config()
            .library
            .offline_quality;
        section(t("offline_downloads")).children(
            SettingRow::new(t("download_quality"))
                .bind("offline_quality", cx)
                .description(t("download_quality_description"))
                .setting(
                    Choice::listed(
                        "offline-quality",
                        quality,
                        OfflineQuality::ALL.iter().copied(),
                        |quality| SharedString::from(quality.label()),
                    )
                    .on_change(ConfigModel::writer(|quality| {
                        SettingsEdit::Library(LibraryEdit::OfflineQuality(quality))
                    })),
                )
                .shown(cx),
        )
    }

    fn metadata(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let model = ConfigModel::global(cx);
        let config = model.read(cx).config();
        let prefer_local = config.lyrics.prefer_local_lyrics;
        let romanize = config.lyrics.romanize_lyrics;
        let scripts = config.lyrics.romanize_scripts;
        let word_synced = config.lyrics.prefer_word_synced_lyrics;
        let providers = config.lyrics.lyrics_providers.clone();
        let auto = config.lyrics.lyrics_offset_auto;
        let latency_ms = PlayerModel::global(cx)
            .read(cx)
            .output_latency_ms()
            .unwrap_or(0);

        let artwork_query = self.artwork_settings.clone();
        let artwork_state = artwork_query.read(cx);
        let artwork_error = artwork_state.error().map(store::human);
        let artwork_pending = !artwork_state.is_settled();
        let artwork_block = match (artwork_error, artwork_pending) {
            (Some(detail), _) => EmptyState::failed(t("settings_read_failed"), move |_, _, cx| {
                artwork_query.update(cx, |query, cx| query.refresh(cx))
            })
            .detail(detail)
            .compact()
            .into_any_element(),
            (None, true) => Loading::new().compact().into_any_element(),
            (None, false) => gutter(div().py_2p5(), cx)
                .child(self.artwork.clone())
                .into_any_element(),
        };

        section(t("metadata"))
            .children(components::settings::when_unfiltered(artwork_block, cx))
            .children(
                toggle_row(
                    "prefer_local_lyrics",
                    t("prefer_local_lyrics"),
                    prefer_local,
                    ConfigModel::writer(|on| {
                        SettingsEdit::Lyrics(LyricsEdit::PreferLocalLyrics(on))
                    }),
                )
                .bind("prefer_local_lyrics", cx)
                .description(t("prefer_local_lyrics_description"))
                .shown(cx),
            )
            .children(
                toggle_row(
                    "romanize_lyrics",
                    t("romanize_lyrics"),
                    romanize,
                    ConfigModel::writer(|on| SettingsEdit::Lyrics(LyricsEdit::RomanizeLyrics(on))),
                )
                .bind("romanize_lyrics", cx)
                .description(t("romanize_lyrics_description"))
                .shown(cx),
            )
            .when(romanize, |section| {
                let script_rows = [
                    (
                        "japanese",
                        t("romanize_script_japanese"),
                        scripts.japanese,
                        (|mut s: RomanizeScripts, on| {
                            s.japanese = on;
                            s
                        }) as fn(RomanizeScripts, bool) -> RomanizeScripts,
                    ),
                    (
                        "chinese",
                        t("romanize_script_chinese"),
                        scripts.chinese,
                        |mut s, on| {
                            s.chinese = on;
                            s
                        },
                    ),
                    (
                        "korean",
                        t("romanize_script_korean"),
                        scripts.korean,
                        |mut s, on| {
                            s.korean = on;
                            s
                        },
                    ),
                    (
                        "cyrillic",
                        t("romanize_script_cyrillic"),
                        scripts.cyrillic,
                        |mut s, on| {
                            s.cyrillic = on;
                            s
                        },
                    ),
                    (
                        "greek",
                        t("romanize_script_greek"),
                        scripts.greek,
                        |mut s, on| {
                            s.greek = on;
                            s
                        },
                    ),
                    (
                        "arabic",
                        t("romanize_script_arabic"),
                        scripts.arabic,
                        |mut s, on| {
                            s.arabic = on;
                            s
                        },
                    ),
                    (
                        "other",
                        t("romanize_script_other"),
                        scripts.other,
                        |mut s, on| {
                            s.other = on;
                            s
                        },
                    ),
                ];
                section.children(
                    script_rows
                        .into_iter()
                        .filter_map(|(id, label, on, update)| {
                            toggle_row(
                                SharedString::from(format!("romanize-script-{id}")),
                                label,
                                on,
                                move |next_on, cx| {
                                    ConfigModel::edit(
                                        cx,
                                        SettingsEdit::Lyrics(LyricsEdit::RomanizeScripts(update(
                                            scripts, next_on,
                                        ))),
                                    );
                                },
                            )
                            .bind("romanize_scripts", cx)
                            .shown(cx)
                        }),
                )
            })
            .children(
                toggle_row(
                    "prefer_word_synced_lyrics",
                    t("prefer_word_synced_lyrics"),
                    word_synced,
                    ConfigModel::writer(|on| {
                        SettingsEdit::Lyrics(LyricsEdit::PreferWordSyncedLyrics(on))
                    }),
                )
                .bind("prefer_word_synced_lyrics", cx)
                .description(t("prefer_word_synced_lyrics_description"))
                .shown(cx),
            )
            .children(lyrics_provider_rows(&providers, cx))
            .children(
                toggle_row(
                    "lyrics_offset_auto",
                    t("lyrics_offset_auto"),
                    auto,
                    ConfigModel::writer(|on| {
                        SettingsEdit::Lyrics(LyricsEdit::LyricsOffsetAuto(on))
                    }),
                )
                .bind("lyrics_offset_auto", cx)
                .description(t_with(
                    "lyrics_offset_auto_description",
                    &[("latency", latency_ms.into())],
                ))
                .shown(cx),
            )
            .children(
                SettingRow::new(t("lyrics_offset"))
                    .bind("lyrics_offset_ms", cx)
                    .description(t("lyrics_offset_description"))
                    .setting(
                        SliderRow::new(&self.lyrics_offset)
                            .readout(move |value| {
                                SharedString::from(match (auto, value as i32) {
                                    (true, _) => format!("{latency_ms} ms"),
                                    (false, 0) => "0 ms".to_string(),
                                    (false, offset) => format!("{offset:+} ms"),
                                })
                            })
                            .lock(auto),
                    )
                    .shown(cx),
            )
    }

    /// A touch screen has no scroll wheel, so it lists no wheel step for the volume.
    fn player(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let model = ConfigModel::global(cx);
        let config = model.read(cx).config();
        let channel_mode = config.playback.channel_mode;
        let device_change = config.playback.device_change_behavior;
        let sample_rate = config.playback.sample_rate_mode;
        let fixed_sample_rate = config.playback.fixed_sample_rate;
        let audio_buffer_frames = config.playback.audio_buffer_frames;
        let output_device = config.playback.output_device.clone();
        let devices_failed = self.output_devices.read(cx).error().is_some();
        let listed = self
            .output_devices
            .read(cx)
            .value()
            .map_or(&[][..], Vec::as_slice);
        let devices = output_device_options(listed, output_device.as_deref());
        let exclusive = config.playback.exclusive_output;
        let spatialize_stereo = config.playback.spatialize_stereo;
        let spatialize_disabled = !spatialize_stereo && (exclusive || output_device.is_some());
        // Only a device the daemon can hold alone offers it; one left on stays so it can be turned off.
        let offers_exclusive = exclusive
            || listed.iter().any(|device| {
                device.exclusive
                    && match output_device.as_ref() {
                        Some(id) => &device.id == id,
                        None => device.is_default,
                    }
            });
        let signal_path = PlayerModel::global(cx).read(cx).state().signal_path.clone();
        let autoplay_radio = config.playback.autoplay_radio;
        let fading = config.playback.crossfade_seconds > 0;
        let smart_crossfade = config.playback.smart_crossfade;
        let skip_explicit = config.playback.skip_explicit;
        let block_ai_music = config.playback.block_ai_music;
        let stream_quality = config.playback.stream_quality;
        let pause_history = config.playback.pause_watch_history;
        let gain = config.playback.replay_gain;
        let caps = SourcesModel::global(cx).read(cx).capabilities();

        section(t("player_settings"))
            .children(
                SettingRow::new(t("crossfade"))
                    .bind("crossfade_seconds", cx)
                    .description(t("crossfade_description"))
                    .setting(SliderRow::new(&self.crossfade).readout(|seconds| {
                        match seconds as i32 {
                            0 => t("crossfade_off"),
                            seconds => SharedString::from(format!("{seconds}s")),
                        }
                    }))
                    .shown(cx),
            )
            .when(fading, |section| {
                section.children(
                    toggle_row(
                        "smart_crossfade",
                        t("smart_crossfade"),
                        smart_crossfade,
                        ConfigModel::writer(|on| {
                            SettingsEdit::Playback(PlaybackEdit::SmartCrossfade(on))
                        }),
                    )
                    .bind("smart_crossfade", cx)
                    .description(t("smart_crossfade_description"))
                    .shown(cx),
                )
            })
            .when(!components::phone::is_touch(cx), |section| {
                section.children(
                    SettingRow::new(t("volume_scroll_step"))
                        .bind("volume_scroll_step", cx)
                        .description(t("volume_scroll_step_description"))
                        .setting(
                            SliderRow::new(&self.volume_scroll).readout(|percent| {
                                SharedString::from(format!("{}%", percent as i32))
                            }),
                        )
                        .shown(cx),
                )
            })
            // Shown for every source: a radio plugin can go on where the source has no radio.
            .children(
                toggle_row(
                    "autoplay_radio",
                    t("autoplay_radio"),
                    autoplay_radio,
                    ConfigModel::writer(|on| {
                        SettingsEdit::Playback(PlaybackEdit::AutoplayRadio(on))
                    }),
                )
                .bind("autoplay_radio", cx)
                .shown(cx),
            )
            .when(caps.explicit_flags, |section| {
                section.children(
                    toggle_row(
                        "skip_explicit",
                        t("skip_explicit"),
                        skip_explicit,
                        ConfigModel::writer(|on| {
                            SettingsEdit::Playback(PlaybackEdit::SkipExplicit(on))
                        }),
                    )
                    .bind("skip_explicit", cx)
                    .shown(cx),
                )
            })
            .children(
                toggle_row(
                    "block_ai_music",
                    t("block_ai_music"),
                    block_ai_music,
                    ConfigModel::writer(|on| {
                        SettingsEdit::Playback(PlaybackEdit::BlockAiMusic(on))
                    }),
                )
                .bind("block_ai_music", cx)
                .description(t("block_ai_music_description"))
                .shown(cx),
            )
            .when(caps.stream_quality || caps.watch_history, |section| {
                section.children(group(t("settings_group_streaming"), cx))
            })
            .when(caps.stream_quality, |section| {
                section.children(
                    SettingRow::new(t("stream_quality"))
                        .bind("stream_quality", cx)
                        .setting(
                            Choice::listed(
                                "stream_quality",
                                stream_quality,
                                StreamQuality::ALL.iter().copied(),
                                |quality| t(quality.i18n_key()),
                            )
                            .on_change(ConfigModel::writer(
                                |quality| {
                                    SettingsEdit::Playback(PlaybackEdit::StreamQuality(quality))
                                },
                            )),
                        )
                        .shown(cx),
                )
            })
            .when(caps.watch_history, |section| {
                section.children(
                    toggle_row(
                        "pause_watch_history",
                        t("pause_watch_history"),
                        pause_history,
                        ConfigModel::writer(|on| {
                            SettingsEdit::Playback(PlaybackEdit::PauseWatchHistory(on))
                        }),
                    )
                    .bind("pause_watch_history", cx)
                    .shown(cx),
                )
            })
            .children(group(t("settings_group_output"), cx))
            .children(
                SettingRow::new(t("channel_mode"))
                    .bind("channel_mode", cx)
                    .description(t("channel_mode_description"))
                    .setting(
                        Choice::listed(
                            "channel_mode",
                            channel_mode,
                            ChannelMode::ALL.iter().copied(),
                            channel_mode_label,
                        )
                        .on_change(ConfigModel::writer(|mode| {
                            SettingsEdit::Playback(PlaybackEdit::ChannelMode(mode))
                        })),
                    )
                    .shown(cx),
            )
            .children(
                SettingRow::new(t("device_change_behavior"))
                    .bind("device_change_behavior", cx)
                    .description(t("device_change_behavior_description"))
                    .setting(
                        Choice::listed(
                            "device_change_behavior",
                            device_change,
                            DeviceChangeBehavior::ALL.iter().copied(),
                            device_change_label,
                        )
                        .on_change(ConfigModel::writer(|behavior| {
                            SettingsEdit::Playback(PlaybackEdit::DeviceChangeBehavior(behavior))
                        })),
                    )
                    .shown(cx),
            )
            .children(
                SettingRow::new(t("output_device"))
                    .bind("output_device", cx)
                    .description(match devices_failed {
                        true => t("settings_read_failed"),
                        false => t("output_device_description"),
                    })
                    .setting(
                        Choice::new("output_device", output_device, devices).on_change(
                            ConfigModel::writer(|device| {
                                SettingsEdit::Playback(PlaybackEdit::OutputDevice(device))
                            }),
                        ),
                    )
                    .shown(cx),
            )
            .when(offers_exclusive, |section| {
                section.children(
                    toggle_row(
                        "exclusive_output",
                        t("exclusive_output"),
                        exclusive,
                        ConfigModel::writer(|on| {
                            SettingsEdit::Playback(PlaybackEdit::ExclusiveOutput(on))
                        }),
                    )
                    .bind("exclusive_output", cx)
                    .description(t("exclusive_output_description"))
                    .shown(cx),
                )
            })
            .when(cfg!(target_os = "macos"), |section| {
                section.children(
                    SettingRow::new(t("spatialize_stereo"))
                        .bind("spatialize_stereo", cx)
                        .description(t("spatialize_stereo_description"))
                        .setting(
                            Toggle::new("spatialize_stereo")
                                .label(t("spatialize_stereo"))
                                .enabled(spatialize_stereo)
                                .disabled(spatialize_disabled)
                                .on_change(|on, _, cx| {
                                    ConfigModel::writer(|on| {
                                        SettingsEdit::Playback(PlaybackEdit::SpatializeStereo(on))
                                    })(*on, cx);
                                }),
                        )
                        .shown(cx),
                )
            })
            .children(
                SettingRow::new(t("sample_rate_mode"))
                    .bind("sample_rate_mode", cx)
                    .description(t("sample_rate_mode_description"))
                    .setting(
                        Choice::listed(
                            "sample_rate_mode",
                            sample_rate,
                            SampleRateMode::ALL.iter().copied(),
                            sample_rate_label,
                        )
                        .on_change(ConfigModel::writer(|mode| {
                            SettingsEdit::Playback(PlaybackEdit::SampleRateMode(mode))
                        })),
                    )
                    .shown(cx),
            )
            .when(sample_rate == SampleRateMode::Fixed, |section| {
                section.children(
                    SettingRow::new(t("fixed_sample_rate"))
                        .bind("fixed_sample_rate", cx)
                        .description(t("fixed_sample_rate_description"))
                        .setting(
                            Choice::listed(
                                "fixed_sample_rate",
                                fixed_sample_rate,
                                FIXED_SAMPLE_RATES.iter().copied(),
                                format_khz,
                            )
                            .on_change(ConfigModel::writer(|rate| {
                                SettingsEdit::Playback(PlaybackEdit::FixedSampleRate(rate))
                            })),
                        )
                        .shown(cx),
                )
            })
            .children(
                SettingRow::new(t("audio_buffer_frames"))
                    .bind("audio_buffer_frames", cx)
                    .description(t("audio_buffer_frames_description"))
                    .setting(
                        Choice::listed(
                            "audio_buffer_frames",
                            audio_buffer_frames,
                            AUDIO_BUFFER_FRAMES_OPTIONS.iter().copied(),
                            format_buffer_frames,
                        )
                        .on_change(ConfigModel::writer(|frames| {
                            SettingsEdit::Playback(PlaybackEdit::AudioBufferFrames(frames))
                        })),
                    )
                    .shown(cx),
            )
            .when_some(signal_path, |section, path| {
                section.children(components::settings::when_unfiltered(
                    gutter(div().py_2(), cx).child(signal_path_card(&path, cx)),
                    cx,
                ))
            })
            .children(self.replay_gain(gain, cx))
            .children(
                SettingRow::new(t("equalizer"))
                    .bind("equalizer", cx)
                    .description(t("equalizer_description"))
                    .stacked()
                    .control(self.equalizer.clone())
                    .shown(cx),
            )
    }

    /// Every row writes the whole `replay_gain` table, so each one is bound to that key.
    fn replay_gain(
        &self,
        gain: config::ReplayGainSettings,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let key = replay_gain::CONFIG_KEY;
        let mut rows: Vec<gpui_kit::AnyElement> = Vec::new();
        rows.extend(group(t("settings_group_loudness"), cx).map(IntoElement::into_any_element));
        let mode = SettingRow::new(t("replay_gain")).bind(key, cx).setting(
            Choice::listed(
                "replay_gain_mode",
                gain.mode,
                ReplayGainMode::ALL.iter().copied(),
                replay_gain::mode_label,
            )
            .on_change(|mode, cx| replay_gain::change(|gain| gain.mode = mode, true, cx)),
        );
        let loudness = toggle_row(
            "replay_gain_youtube_loudness",
            t("replay_gain_youtube_loudness"),
            gain.normalize_loudness,
            |on, cx| replay_gain::change(|gain| gain.normalize_loudness = on, true, cx),
        )
        .bind(key, cx);
        let mut shown = vec![mode, loudness];
        if gain.mode != ReplayGainMode::Off {
            shown.push(
                toggle_row(
                    "replay_gain_prevent_clipping",
                    t("replay_gain_prevent_clipping"),
                    gain.prevent_clipping,
                    |on, cx| replay_gain::change(|gain| gain.prevent_clipping = on, true, cx),
                )
                .bind(key, cx),
            );
            shown.push(
                SettingRow::new(t("replay_gain_preamp"))
                    .bind(key, cx)
                    .setting(SliderRow::new(&self.preamp).readout(replay_gain::decibels)),
            );
            shown.push(
                SettingRow::new(t("replay_gain_fallback"))
                    .bind(key, cx)
                    .setting(SliderRow::new(&self.fallback_gain).readout(replay_gain::decibels)),
            );
        }
        rows.extend(
            shown
                .into_iter()
                .filter_map(|row| row.shown(cx))
                .map(IntoElement::into_any_element),
        );
        rows
    }

    /// Android has no file browser to open the logs folder in and no save dialog to export to.
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = ConfigModel::global(cx).read(cx);
        let system = cfg.config().system.clone();
        let url_locked = cfg.is_locked("log_collection_url");
        let log_collection_row = toggle_row(
            "log_collection_enabled",
            t("log_collection"),
            system.log_collection_active(),
            ConfigModel::writer(|on| {
                SettingsEdit::System(SystemEdit::LogCollectionEnabled(Some(on)))
            }),
        )
        .bind("log_collection_enabled", cx)
        .description(t("log_collection_description"))
        .shown(cx);
        let log_url_row = SettingRow::new(t("log_collection_url"))
            .bind("log_collection_url", cx)
            .description(t("log_collection_url_description"))
            .stacked()
            .control(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.log_collection_url).disabled(url_locked)),
                    )
                    .child(components::phone::touch_height(
                        Button::new("save-log-collection-url")
                            .custom(style::soft_button(cx.theme().foreground, cx))
                            .small()
                            .disabled(url_locked)
                            .label(t("save"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_log_collection_url(cx);
                            })),
                        cx,
                    )),
            )
            .shown(cx);
        let tracing_row = toggle_row(
            "tracing_enabled",
            t("enable_tracing"),
            system.tracing_enabled,
            ConfigModel::writer(|on| SettingsEdit::System(SystemEdit::TracingEnabled(on))),
        )
        .bind("tracing_enabled", cx)
        .description(t("enable_tracing_description"))
        .shown(cx);
        let warn = tracing_row.is_some();
        section(t("logs"))
            .children(log_collection_row)
            .children(log_url_row)
            .children(tracing_row)
            .when(warn, |section| {
                section.child(
                    gutter(div().pb_3(), cx).child(
                        Callout::new(t("tracing_warning"))
                            .tone(CalloutTone::Warning)
                            .icon(icons::WARNING),
                    ),
                )
            })
            .when(!cfg!(target_os = "android"), |section| {
                section.children(logs::rows(cx))
            })
    }
}

/// How often a drag may preview: `Change` fires per pointer move, and unlike the config write a preview is not debounced.
const PREVIEW_INTERVAL: std::time::Duration = std::time::Duration::from_millis(40);

/// When the last preview went out.
#[derive(Default)]
struct LastPreview(Option<std::time::Instant>);

impl gpui_kit::Global for LastPreview {}

fn preview_due(cx: &mut App) -> bool {
    let now = std::time::Instant::now();
    let last = cx.default_global::<LastPreview>().0;
    let due = last.is_none_or(|last| now.duration_since(last) >= PREVIEW_INTERVAL);
    if due {
        cx.default_global::<LastPreview>().0 = Some(now);
    }
    due
}

impl PlaybackSettings {
    /// Which rail entry is showing; `None` stacks every section.
    pub fn show(&mut self, section: Option<SharedString>, cx: &mut Context<Self>) {
        let shows_player = section.as_deref().is_none_or(|shown| shown == "player");
        if shows_player {
            // Devices come and go with cables, so the list is read again each time the panel opens.
            self.output_devices
                .update(cx, |query, cx| query.refresh(cx));
        }
        self.section = section;
        cx.notify();
    }

    fn shows(&self, section: &str) -> bool {
        self.section.as_deref().is_none_or(|shown| shown == section)
    }
}

impl Render for PlaybackSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The settings page owns the scroll; this panel is content inside it.
        v_flex()
            .id("playback-settings")
            .w_full()
            .gap_4()
            .pb_4()
            .when(self.shows("offline"), |panel| panel.child(self.offline(cx)))
            .when(self.shows("metadata"), |panel| {
                panel.child(self.metadata(cx))
            })
            .when(self.shows("player"), |panel| panel.child(self.player(cx)))
            .when(self.shows("tools"), |panel| panel.child(self.tools(cx)))
    }
}

/// The settings rows' side gutter: the phone page's on compact, `px_5` elsewhere.
fn gutter<E: Styled>(element: E, cx: &App) -> E {
    match components::phone::is_compact(cx) {
        true => element.px(components::phone::PAGE_PAD),
        false => element.px_5(),
    }
}

/// A sub-heading inside a section; a search shows rows from anywhere, so it steps aside then.
fn group(label: SharedString, cx: &App) -> Option<impl IntoElement> {
    components::settings::when_unfiltered(
        gutter(div(), cx)
            .pt_4()
            .pb_1()
            .text_xs()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(components::style::white(
                components::style::TEXT_SECONDARY,
                cx,
            ))
            .child(label),
        cx,
    )
}

fn volume_percent(step: f32) -> f32 {
    (step * 100.0).round()
}

fn channel_mode_label(mode: ChannelMode) -> SharedString {
    t(match mode {
        ChannelMode::Stereo => "channel_mode_stereo",
        ChannelMode::Mono => "channel_mode_mono",
        ChannelMode::LeftOnly => "channel_mode_left_only",
        ChannelMode::RightOnly => "channel_mode_right_only",
        ChannelMode::SwapLeftRight => "channel_mode_swap_left_right",
    })
}

fn device_change_label(behavior: DeviceChangeBehavior) -> SharedString {
    t(match behavior {
        DeviceChangeBehavior::Resume => "device_change_resume",
        DeviceChangeBehavior::Pause => "device_change_pause",
    })
}

/// "System default" first, then every device; a chosen device that is unplugged still shows as itself.
fn output_device_options(
    devices: &[api::OutputDevice],
    current: Option<&str>,
) -> Vec<(Option<String>, SharedString)> {
    let mut options = vec![(None, t("output_device_system_default"))];
    options.extend(
        devices
            .iter()
            .map(|device| (Some(device.id.clone()), device.name.clone().into())),
    );
    if let Some(current) = current
        && !devices.iter().any(|device| device.id == current)
    {
        // The id leads with the audio host (`alsa:hw:CARD=PCH,DEV=0`); the rest names the device.
        let device = current
            .split_once(':')
            .map_or(current, |(_, device)| device);
        let label = t_with(
            "output_device_missing",
            &[("device", device.to_string().into())],
        );
        options.push((Some(current.to_string()), label));
    }
    options
}

fn sample_rate_label(mode: SampleRateMode) -> SharedString {
    t(match mode {
        SampleRateMode::System => "sample_rate_mode_system",
        SampleRateMode::Source => "sample_rate_mode_source",
        SampleRateMode::Fixed => "sample_rate_mode_fixed",
    })
}

fn format_khz(rate: u32) -> SharedString {
    if rate.is_multiple_of(1_000) {
        SharedString::from(format!("{} kHz", rate / 1_000))
    } else {
        SharedString::from(format!("{:.1} kHz", f64::from(rate) / 1_000.0))
    }
}

fn format_buffer_frames(frames: u32) -> SharedString {
    if frames == 0 {
        t("audio_buffer_auto")
    } else {
        SharedString::from(format!("{frames} frames"))
    }
}

fn output_mode_label(mode: api::OutputMode) -> SharedString {
    t(match mode {
        api::OutputMode::Shared => "output_mode_shared",
        api::OutputMode::WasapiExclusive => "output_mode_wasapi_exclusive",
        api::OutputMode::CoreAudioHog => "output_mode_coreaudio_hog",
        api::OutputMode::AlsaHardware => "output_mode_alsa_hardware",
        api::OutputMode::AndroidExclusive => "output_mode_android_exclusive",
    })
}

fn is_lossless_codec(codec: &str) -> bool {
    matches!(
        codec.to_ascii_uppercase().as_str(),
        "FLAC" | "ALAC" | "PCM" | "WAV" | "AIFF" | "DSD" | "WAVPACK" | "APE"
    )
}

fn is_signal_lossless(path: &api::SignalPath) -> bool {
    is_lossless_codec(&path.source_codec)
        && path.resampled_to.is_none()
        && !path.eq_active
        && path.replay_gain_db.is_none()
        && path.channel_mode == ChannelMode::Stereo
        && (path.speed - 1.0).abs() < 1e-3
}

fn signal_path_card(path: &api::SignalPath, cx: &App) -> impl IntoElement {
    let fg = cx.theme().foreground;
    let muted = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let surface = cx.theme().muted;
    let lossless = is_signal_lossless(path);
    let badge_color = if path.bit_perfect {
        cx.theme().success
    } else if lossless {
        cx.theme().primary
    } else {
        muted
    };
    let badge_label = if path.bit_perfect {
        t("signal_path_bit_perfect")
    } else if lossless {
        t("signal_path_lossless")
    } else {
        t("signal_path_processed")
    };

    let source_bits = path
        .source_bit_depth
        .map(|bits| format!("{bits}-bit · "))
        .unwrap_or_default();
    let source_summary = format!(
        "{} · {}{} · {} ch",
        if path.source_codec.is_empty() {
            "Audio"
        } else {
            &path.source_codec
        },
        source_bits,
        format_khz(path.source_sample_rate),
        path.source_channels.max(1)
    );

    let resampler_summary = match path.resampled_to {
        Some(target) => format!(
            "Kaiser Sinc ({} → {})",
            format_khz(path.source_sample_rate),
            format_khz(target)
        ),
        None => t("signal_path_bypassed").to_string(),
    };

    let mut dsp_parts = Vec::new();
    if path.eq_active {
        dsp_parts.push("EQ".to_string());
    }
    if let Some(db) = path.replay_gain_db {
        dsp_parts.push(format!("ReplayGain {db:+.1} dB"));
    }
    if path.channel_mode != ChannelMode::Stereo {
        dsp_parts.push(channel_mode_label(path.channel_mode).to_string());
    }
    if (path.speed - 1.0).abs() >= 1e-3 {
        dsp_parts.push(format!("{:.2}x", path.speed));
    }
    if (path.volume - 1.0).abs() >= 1e-3 {
        dsp_parts.push(format!(
            "Volume {:.0}%",
            (path.volume * 100.0).clamp(0.0, 100.0)
        ));
    }
    let dsp_summary = if dsp_parts.is_empty() {
        t("signal_path_bypassed").to_string()
    } else {
        dsp_parts.join(" · ")
    };

    let mut out_parts = Vec::new();
    if !path.output_device.is_empty() {
        out_parts.push(path.output_device.clone());
    }
    out_parts.push(output_mode_label(path.output_mode).to_string());
    if !path.output_format.is_empty() {
        out_parts.push(path.output_format.clone());
    }
    if path.output_sample_rate > 0 {
        out_parts.push(format_khz(path.output_sample_rate).to_string());
    }
    if path.buffer_frames > 0 {
        out_parts.push(format!("{} frames", path.buffer_frames));
    }
    let output_summary = out_parts.join(" · ");

    let stage = |label: SharedString, value: String| {
        h_flex()
            .w_full()
            .justify_between()
            .gap_3()
            .child(div().text_xs().text_color(muted).child(label))
            .child(div().text_xs().text_color(fg).truncate().child(value))
    };

    v_flex()
        .w_full()
        .gap_1p5()
        .p_3()
        .rounded_lg()
        .bg(surface.opacity(0.4))
        .border_1()
        .border_color(border)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .child(t("signal_path")),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .bg(badge_color.opacity(0.16))
                        .text_xs()
                        .font_semibold()
                        .text_color(badge_color)
                        .child(badge_label),
                ),
        )
        .child(stage(t("signal_path_source"), source_summary))
        .child(stage(t("signal_path_resampler"), resampler_summary))
        .child(stage(t("signal_path_dsp"), dsp_summary))
        .child(stage(t("signal_path_output"), output_summary))
}

fn lyrics_provider_label(id: &str) -> SharedString {
    match id {
        "paxsenix" => t("lyrics_provider_paxsenix"),
        "unison" => t("lyrics_provider_unison"),
        "netease" => t("lyrics_provider_netease"),
        "kugou" => t("lyrics_provider_kugou"),
        "lrclib" => t("lyrics_provider_lrclib"),
        "genius" => t("lyrics_provider_genius"),
        other => SharedString::from(other.to_string()),
    }
}

fn lyrics_provider_rows(enabled: &[String], cx: &App) -> Vec<gpui_kit::AnyElement> {
    use gpui_kit::IntoElement as _;

    let locked = ConfigModel::global(cx)
        .read(cx)
        .locked_names()
        .iter()
        .any(|key| key == "lyrics_providers");
    let mut normalized_enabled: Vec<String> = Vec::new();
    for entry in enabled {
        let id = entry.trim().to_ascii_lowercase();
        if DEFAULT_LYRICS_PROVIDERS.contains(&id.as_str()) && !normalized_enabled.contains(&id) {
            normalized_enabled.push(id);
        }
    }
    let mut ordered: Vec<&str> = normalized_enabled
        .iter()
        .filter_map(|id| {
            DEFAULT_LYRICS_PROVIDERS
                .iter()
                .copied()
                .find(|&known| known == id)
        })
        .collect();
    for &known in &DEFAULT_LYRICS_PROVIDERS {
        if !ordered.contains(&known) {
            ordered.push(known);
        }
    }
    let enabled = &normalized_enabled;

    let mut rows: Vec<gpui_kit::AnyElement> = Vec::with_capacity(ordered.len() + 1);
    if let Some(heading) = group(t("lyrics_providers_heading"), cx) {
        rows.push(heading.into_any_element());
    }

    for id in ordered {
        let is_on = enabled.iter().any(|entry| entry == id);
        let at = enabled.iter().position(|entry| entry == id);
        let can_up = !locked && is_on && at.is_some_and(|i| i > 0);
        let can_down = !locked && is_on && at.is_some_and(|i| i + 1 < enabled.len());

        let enabled_up = enabled.to_vec();
        let enabled_down = enabled.to_vec();
        let enabled_toggle = enabled.to_vec();
        let id_str = id.to_string();

        let step = |delta: isize, glyph: &'static str, allow: bool, list: Vec<String>| {
            let id_move = id_str.clone();
            phone::touch_height(
                Button::new(SharedString::from(format!(
                    "lyrics-provider-move-{id}-{delta}"
                )))
                .small()
                .custom(style::quiet_button(style::slate_400(cx), cx))
                .icon(icons::icon(glyph))
                .disabled(!allow)
                .on_click(move |_, _, cx| {
                    let mut next = list.clone();
                    if let Some(pos) = next.iter().position(|entry| entry == &id_move)
                        && let Some(target) = pos.checked_add_signed(delta)
                        && target < next.len()
                    {
                        next.swap(pos, target);
                        ConfigModel::edit(
                            cx,
                            SettingsEdit::Lyrics(LyricsEdit::LyricsProviders(next)),
                        );
                    }
                }),
                cx,
            )
        };

        let id_toggle = id_str.clone();
        let row = SettingRow::new(lyrics_provider_label(id))
            .bind("lyrics_providers", cx)
            .control(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(step(-1, icons::CHEVRON_UP, can_up, enabled_up))
                    .child(step(1, icons::CHEVRON_DOWN, can_down, enabled_down))
                    .child(
                        Toggle::new(SharedString::from(format!("lyrics-provider-on-{id}")))
                            .enabled(is_on)
                            .lock(locked)
                            .on_change(move |on, _, cx| {
                                let mut next = enabled_toggle.clone();
                                if *on {
                                    if !next.iter().any(|entry| entry == &id_toggle) {
                                        next.push(id_toggle.clone());
                                    }
                                } else {
                                    next.retain(|entry| entry != &id_toggle);
                                }
                                ConfigModel::edit(
                                    cx,
                                    SettingsEdit::Lyrics(LyricsEdit::LyricsProviders(next)),
                                );
                            }),
                    ),
            )
            .shown(cx);
        if let Some(row) = row {
            rows.push(row.into_any_element());
        }
    }
    rows
}
