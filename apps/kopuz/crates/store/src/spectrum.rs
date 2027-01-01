//! Live audio spectrum stream from the daemon, active only while a visualizer is shown and playing.

use std::time::Duration;

use api::{ApiEvent, SpectrumFrame};
use futures::StreamExt as _;
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

use crate::layout::VisualizerStyle;
use crate::{Chrome, ConfigModel, LayoutModel, PlayerModel};

const BANDS: u32 = 32;
const FPS: u32 = 30;

/// Latest spectrum and waveform samples from `WatchSpectrum`, held only while active.
pub struct SpectrumModel {
    frame: SpectrumFrame,
    _stream: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl SpectrumModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let connection = Link::connection(cx);
        let subscriptions = vec![
            cx.observe(&PlayerModel::global(cx), |this, _, cx| this.sync(cx)),
            cx.observe(&LayoutModel::global(cx), |this, _, cx| this.sync(cx)),
            cx.observe(&ConfigModel::global(cx), |this, _, cx| this.sync(cx)),
            cx.observe(&Chrome::global(cx), |this, _, cx| this.sync(cx)),
            cx.observe(&connection, |this, _, cx| this.sync(cx)),
            cx.subscribe(&connection, |this, _, event: &ApiEvent, cx| {
                if matches!(event, ApiEvent::Resync) {
                    this.restart(cx);
                }
            }),
        ];
        Self {
            frame: SpectrumFrame::default(),
            _stream: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn frame(&self) -> &SpectrumFrame {
        &self.frame
    }

    pub fn motion_allowed(cx: &App) -> bool {
        let reduce = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .reduce_animations;
        !reduce && crate::layout(cx).motion.animates()
    }

    fn want_stream(&self, cx: &App) -> bool {
        let player_prefs = &crate::layout(cx).player;
        if player_prefs.visualizer == VisualizerStyle::Off {
            return false;
        }
        let chrome = Chrome::global(cx).read(cx);
        let visible = player_prefs.visualizer_place.on_bar()
            || chrome.is_sheet_open()
            || chrome.is_stage_open();
        visible
            && Self::motion_allowed(cx)
            && PlayerModel::global(cx).read(cx).is_playing()
            && Link::connection(cx).read(cx).is_connected()
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self._stream = None;
        self.sync(cx);
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let want = self.want_stream(cx);
        match (want, self._stream.is_some()) {
            (true, false) => {
                self._stream = Some(cx.spawn(async move |this, cx| {
                    loop {
                        let mut rx = cx.update(|cx| Link::global(cx).watch_spectrum(BANDS, FPS));
                        while let Some(frame) = rx.next().await {
                            let ok = this.update(cx, |this, cx| {
                                this.frame = frame;
                                crate::notify(cx);
                            });
                            if ok.is_err() {
                                return;
                            }
                        }
                        let retry = this
                            .update(cx, |this, cx| {
                                if this.frame.active
                                    || !this.frame.bands.is_empty()
                                    || !this.frame.waveform.is_empty()
                                {
                                    this.frame = SpectrumFrame::default();
                                    crate::notify(cx);
                                }
                                this.want_stream(cx)
                            })
                            .unwrap_or(false);
                        if !retry {
                            let _ = this.update(cx, |this, _| this._stream = None);
                            return;
                        }
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                    }
                }));
            }
            (false, true) => {
                self._stream = None;
                if self.frame.active
                    || !self.frame.bands.is_empty()
                    || !self.frame.waveform.is_empty()
                {
                    self.frame = SpectrumFrame::default();
                    crate::notify(cx);
                }
            }
            _ => {}
        }
    }
}
