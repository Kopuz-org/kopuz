//! OS media-key integration for the daemon process: MPRIS (Linux), SMTC
//! (Windows), MPRemoteCommandCenter (macOS) and the Android media session
//! (notification, lock screen, Android Auto) commands flow into the session;
//! shuffle/repeat modes flow back out where the platform shows them.
//!
//! Now-playing metadata itself is pushed by the player engine
//! (`Player::push_now_playing`), so this module only handles the command
//! direction plus mode mirroring. On macOS the callbacks require the process
//! main thread to run a CFRunLoop; the kopuzd binary parks its main thread
//! there via `player::systemint::park_main_loop_until`.

#[cfg(any(target_os = "linux", target_os = "android"))]
use api::LoopMode;
use api::PlayerCommand;

use crate::session::SessionHandle;

async fn command(session: &SessionHandle, command: PlayerCommand) {
    if let Err(error) = session.player_command(command).await {
        tracing::debug!(%error, "media key command rejected");
    }
}

fn seek_command(seconds: f64) -> PlayerCommand {
    PlayerCommand::Seek {
        position_ms: (seconds.max(0.0) * 1000.0) as u64,
        expected_token: None,
    }
}

/// Whether the machine must stay awake for what the player is doing, wherever the sound comes
/// out: AirPlay and Cast are fed from here, and an external player still needs its queue advanced.
/// A stall keeps the phase at playing, and a load between two tracks counts, so neither lets go.
#[cfg(any(target_os = "macos", test))]
fn needs_awake(state: &api::PlayerState) -> bool {
    match state.phase {
        api::Phase::Playing => true,
        api::Phase::Paused => false,
        api::Phase::Idle | api::Phase::Ended => matches!(state.intent, api::Intent::Loading { .. }),
    }
}

#[cfg(target_os = "macos")]
fn spawn_sleep_guard(session: &SessionHandle) {
    use tokio::sync::broadcast::error::RecvError;
    let session = session.clone();
    let mut events = session.subscribe();
    tokio::spawn(async move {
        player::systemint::set_playing(needs_awake(&session.state()));
        loop {
            match events.recv().await {
                Ok(api::ApiEvent::PlayerState(state)) => {
                    player::systemint::set_playing(needs_awake(&state));
                }
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => {
                    player::systemint::set_playing(needs_awake(&session.state()));
                }
                Err(RecvError::Closed) => {
                    player::systemint::set_playing(false);
                    return;
                }
            }
        }
    });
}

#[cfg(target_os = "macos")]
pub fn spawn(session: &SessionHandle) {
    use player::systemint::SystemEvent;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SystemEvent>();
    player::systemint::set_background_handler(move |event| {
        let _ = tx.send(event);
    });
    spawn_sleep_guard(session);
    let session = session.clone();
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            let mapped = match event {
                SystemEvent::Play => PlayerCommand::Play,
                SystemEvent::Pause => PlayerCommand::Pause,
                SystemEvent::Toggle => PlayerCommand::Toggle,
                SystemEvent::Next => PlayerCommand::Next,
                SystemEvent::Prev => PlayerCommand::Previous,
                SystemEvent::Seek(seconds) => seek_command(seconds),
            };
            command(&session, mapped).await;
        }
    });
}

#[cfg(target_os = "linux")]
pub fn spawn(session: &SessionHandle) {
    use api::ApiEvent;
    use player::systemint::{RepeatMode, SystemEvent};

    let session = session.clone();
    let mut events = session.subscribe();
    tokio::spawn(async move {
        let mut last_modes: Option<(bool, LoopMode)> = None;
        let mut last_volume: Option<f64> = None;
        let sync_state = |state: &api::PlayerState,
                          last_modes: &mut Option<(bool, LoopMode)>,
                          last_volume: &mut Option<f64>| {
            let modes = (state.queue.shuffle, state.queue.loop_mode);
            if *last_modes != Some(modes) {
                *last_modes = Some(modes);
                player::systemint::update_modes(
                    modes.0,
                    match modes.1 {
                        LoopMode::None => RepeatMode::Off,
                        LoopMode::Queue => RepeatMode::Playlist,
                        LoopMode::Track => RepeatMode::Track,
                    },
                );
            }
            let volume = if state.muted {
                0.0
            } else {
                f64::from(state.volume)
            };
            if *last_volume != Some(volume) {
                *last_volume = Some(volume);
                player::systemint::update_volume(volume);
            }
        };
        sync_state(&session.state(), &mut last_modes, &mut last_volume);
        loop {
            tokio::select! {


                event = player::systemint::wait_event() => {



                    let Some(event) = event else {
                        tracing::warn!("media key channel closed; media keys are off for this process");
                        return;
                    };
                    let mapped = match event {
                        SystemEvent::Play => PlayerCommand::Play,
                        SystemEvent::Pause => PlayerCommand::Pause,
                        SystemEvent::Toggle => PlayerCommand::Toggle,
                        SystemEvent::Next => PlayerCommand::Next,
                        SystemEvent::Prev => PlayerCommand::Previous,
                        SystemEvent::Seek(seconds) => seek_command(seconds),
                        SystemEvent::SetShuffle(on) => PlayerCommand::SetMode {
                            shuffle: Some(on),
                            loop_mode: None,
                        },
                        SystemEvent::SetRepeat(mode) => PlayerCommand::SetMode {
                            shuffle: None,
                            loop_mode: Some(match mode {
                                RepeatMode::Off => LoopMode::None,
                                RepeatMode::Playlist => LoopMode::Queue,
                                RepeatMode::Track => LoopMode::Track,
                            }),
                        },
                        SystemEvent::SetVolume(volume) => PlayerCommand::SetVolume {
                            volume: volume as f32,
                        },
                    };
                    command(&session, mapped).await;
                }
                received = events.recv() => {
                    match received {
                        Ok(ApiEvent::PlayerState(state)) => {
                            sync_state(&state, &mut last_modes, &mut last_volume);
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            sync_state(&session.state(), &mut last_modes, &mut last_volume);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    }
                }
            }
        }
    });
}

#[cfg(target_os = "windows")]
pub fn spawn(session: &SessionHandle) {
    use player::systemint::SystemEvent;
    player::systemint::init();
    let session = session.clone();
    tokio::spawn(async move {
        loop {
            let Some(event) = player::systemint::wait_event().await else {
                return;
            };
            let mapped = match event {
                SystemEvent::Play => PlayerCommand::Play,
                SystemEvent::Pause => PlayerCommand::Pause,
                SystemEvent::Toggle => PlayerCommand::Toggle,
                SystemEvent::Next => PlayerCommand::Next,
                SystemEvent::Prev => PlayerCommand::Previous,
                SystemEvent::Seek(seconds) => seek_command(seconds),
            };
            command(&session, mapped).await;
        }
    });
}

/// Commands land here straight from the JNI callback, on the core's own
/// runtime, so they are answered at once even while the UI is asleep in the
/// background (a phone in a car mount, screen off).
#[cfg(target_os = "android")]
pub fn spawn(session: &SessionHandle) {
    use api::ApiEvent;
    use player::systemint::{RepeatMode, SystemEvent};

    fn repeat_mode(mode: LoopMode) -> RepeatMode {
        match mode {
            LoopMode::None => RepeatMode::Off,
            LoopMode::Queue => RepeatMode::Playlist,
            LoopMode::Track => RepeatMode::Track,
        }
    }

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SystemEvent>();
    player::systemint::set_background_handler(move |event| {
        let _ = tx.send(event);
    });

    let commands = session.clone();
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            let mapped = match event {
                SystemEvent::Play => PlayerCommand::Play,
                SystemEvent::Pause | SystemEvent::Stop => PlayerCommand::Pause,
                SystemEvent::Toggle => PlayerCommand::Toggle,
                SystemEvent::Next => PlayerCommand::Next,
                SystemEvent::Prev => PlayerCommand::Previous,
                SystemEvent::Seek(seconds) => seek_command(seconds),
                // The notification has no authority over the modes, so a tap
                // flips whatever the queue holds now.
                SystemEvent::ToggleShuffle => PlayerCommand::SetMode {
                    shuffle: Some(!commands.state().queue.shuffle),
                    loop_mode: None,
                },
                SystemEvent::CycleRepeat => PlayerCommand::SetMode {
                    shuffle: None,
                    loop_mode: Some(commands.state().queue.loop_mode.next()),
                },
            };
            command(&commands, mapped).await;
        }
    });

    let mut events = session.subscribe();
    let mirror = session.clone();
    let initial = mirror.state();
    tokio::spawn(async move {
        let mut last = (initial.queue.shuffle, initial.queue.loop_mode);
        player::systemint::update_modes(last.0, repeat_mode(last.1));
        loop {
            match events.recv().await {
                Ok(ApiEvent::PlayerState(state)) => {
                    let modes = (state.queue.shuffle, state.queue.loop_mode);
                    if modes != last {
                        last = modes;
                        player::systemint::update_modes(modes.0, repeat_mode(modes.1));
                    }
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let state = mirror.state();
                    let modes = (state.queue.shuffle, state.queue.loop_mode);
                    if modes != last {
                        last = modes;
                        player::systemint::update_modes(modes.0, repeat_mode(modes.1));
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::needs_awake;
    use api::{Intent, Phase, PlayerState};

    fn awake(phase: Phase, intent: Intent) -> bool {
        needs_awake(&PlayerState {
            phase,
            intent,
            ..PlayerState::default()
        })
    }

    #[test]
    fn only_playback_keeps_the_machine_awake() {
        let committed = Intent::Committed { token: 1 };
        assert!(awake(Phase::Playing, committed));
        assert!(!awake(Phase::Paused, committed));
        assert!(!awake(Phase::Ended, Intent::Stopped));
        assert!(!awake(Phase::Idle, Intent::Stopped));
    }

    #[test]
    fn a_track_change_does_not_let_the_machine_sleep() {
        let loading = Intent::Loading {
            token: 2,
            from_token: Some(1),
        };
        assert!(awake(Phase::Playing, loading));
        assert!(awake(Phase::Ended, loading));
        assert!(awake(Phase::Idle, loading));
        assert!(!awake(Phase::Paused, loading));
    }
}
