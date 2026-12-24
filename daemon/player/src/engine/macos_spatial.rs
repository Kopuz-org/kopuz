//! macOS AVFoundation (`AVAudioEngine` + `AVAudioSourceNode`) output stream for
//! Control Center's Spatialize Stereo.
//!
//! Raw CoreAudio HAL output units bypass macOS's AVFoundation audio graph, so
//! Control Center does not offer Spatialize Stereo for them. Routing shared
//! default-device stereo playback through `AVAudioEngine -> mainMixerNode ->
//! outputNode` lets macOS apply Spatialize Stereo (Fixed or Head Tracked) on
//! AirPods and compatible headphones when opted in.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// Whether the AVAudioEngine Spatialize Stereo path should be used for a given
/// playback configuration. Exclusive Hog Mode and explicit non-default device
/// overrides always stay on CoreAudio HAL.
pub(crate) fn should_use_spatial_engine(
    spatialize_stereo: bool,
    exclusive: bool,
    preferred_device: Option<&str>,
) -> bool {
    spatialize_stereo && !exclusive && preferred_device.is_none()
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2::runtime::Bool;
    use objc2_avf_audio::{
        AVAudioCommonFormat, AVAudioEngine, AVAudioFormat, AVAudioFrameCount, AVAudioNode,
        AVAudioSourceNode,
    };
    use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp};

    use crate::engine::sink::{DataCallback, DataCallbackFactory, SinkConfig, SinkEvent};
    use crate::output::OutputMode;

    struct CallbackState {
        cb: DataCallback,
        scratch: Vec<f32>,
        channels: usize,
    }

    type SpatialRenderBlock = RcBlock<
        dyn Fn(
            NonNull<Bool>,
            NonNull<AudioTimeStamp>,
            AVAudioFrameCount,
            NonNull<AudioBufferList>,
        ) -> i32,
    >;

    pub(crate) struct MacOsSpatialStream {
        engine: Retained<AVAudioEngine>,
        source_node: Retained<AVAudioSourceNode>,
        _render_block: SpatialRenderBlock,
        watch: Arc<RenderWatch>,
    }

    /// What the stall watchdog sees of the render thread.
    #[derive(Default)]
    struct RenderWatch {
        renders: AtomicU64,
        playing: AtomicBool,
        closed: AtomicBool,
    }

    /// AVAudioEngine stops itself when the hardware format changes under it, and says so only
    /// in a notification; a playing engine that no longer renders is the same news.
    fn spawn_stall_watchdog(
        watch: Arc<RenderWatch>,
        on_event: Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
    ) -> Result<(), String> {
        const TICK: Duration = Duration::from_millis(500);
        const STALLED_TICKS: u32 = 4;
        std::thread::Builder::new()
            .name("kopuz-spatial-watch".to_string())
            .spawn(move || {
                let mut seen = 0;
                let mut still = 0;
                while !watch.closed.load(Ordering::Acquire) {
                    std::thread::sleep(TICK);
                    let renders = watch.renders.load(Ordering::Relaxed);
                    if renders != seen || !watch.playing.load(Ordering::Acquire) {
                        seen = renders;
                        still = 0;
                        continue;
                    }
                    still += 1;
                    if still >= STALLED_TICKS {
                        if !watch.closed.load(Ordering::Acquire) {
                            on_event(SinkEvent::StreamStalled);
                        }
                        return;
                    }
                }
            })
            .map(|_| ())
            .map_err(|error| format!("could not watch the audio engine: {error}"))
    }

    // SAFETY: `CpalSink` owns `MacOsSpatialStream` exclusively on the single
    // playback engine actor thread; all mutations (`play`, `pause`, `drop`) are
    // serialized there, and the render callback synchronizes its own state via
    // `Arc<Mutex<CallbackState>>`.
    unsafe impl Send for MacOsSpatialStream {}

    impl MacOsSpatialStream {
        pub(crate) fn open(
            desired_sample_rate: Option<u32>,
            make_cb: DataCallbackFactory,
            on_event: Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
            latency_micros: Arc<AtomicU64>,
        ) -> Result<(Self, SinkConfig), String> {
            unsafe {
                let engine = AVAudioEngine::init(AVAudioEngine::alloc());
                let output_node = engine.outputNode();
                let output_format = output_node.outputFormatForBus(0);
                let hw_rate = output_format.sampleRate().round() as u32;
                let sample_rate = if hw_rate > 0 {
                    hw_rate
                } else {
                    desired_sample_rate.unwrap_or(48_000)
                };
                // Spatialize Stereo operates on stereo input routed into AVAudioEngine's mixer.
                let channels = 2usize;

                let format = AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
                    AVAudioFormat::alloc(),
                    AVAudioCommonFormat::PCMFormatFloat32,
                    f64::from(sample_rate),
                    channels as u32,
                    false,
                )
                .ok_or_else(|| "AVAudioFormat creation failed".to_string())?;

                let config = SinkConfig {
                    channels,
                    sample_rate,
                    bit_depth: Some(32),
                    sample_format: "AVAudioEngine F32",
                    buffer_frames: 0,
                    mode: OutputMode::Shared,
                };

                let cb = make_cb(config);
                let state = Arc::new(Mutex::new(CallbackState {
                    cb,
                    scratch: vec![0.0; 4096 * channels],
                    channels,
                }));

                let watch = Arc::new(RenderWatch::default());
                let render_watch = Arc::clone(&watch);
                let render_state = Arc::clone(&state);
                let render_block = RcBlock::new(
                    move |is_silence: NonNull<Bool>,
                          _timestamp: NonNull<AudioTimeStamp>,
                          frame_count: AVAudioFrameCount,
                          output_data: NonNull<AudioBufferList>|
                          -> i32 {
                        render_watch.renders.fetch_add(1, Ordering::Relaxed);
                        let frames = frame_count as usize;
                        let abl = output_data.as_ptr();
                        let num_buffers = (*abl).mNumberBuffers as usize;
                        if frames == 0 || num_buffers == 0 {
                            return 0;
                        }
                        let buffers_ptr: *mut AudioBuffer =
                            std::ptr::addr_of_mut!((*abl).mBuffers).cast::<AudioBuffer>();
                        let buffers = std::slice::from_raw_parts_mut(buffers_ptr, num_buffers);

                        let Ok(mut guard) = render_state.try_lock() else {
                            // Never block the real-time audio render thread.
                            for buf in buffers.iter_mut() {
                                if !buf.mData.is_null() {
                                    let max_samples = buf.mDataByteSize as usize / size_of::<f32>();
                                    let count = (frames * buf.mNumberChannels.max(1) as usize)
                                        .min(max_samples);
                                    std::slice::from_raw_parts_mut(buf.mData.cast::<f32>(), count)
                                        .fill(0.0);
                                }
                            }
                            *is_silence.as_ptr() = Bool::YES;
                            return 0;
                        };

                        let ch = guard.channels;
                        let needed = frames * ch;
                        if guard.scratch.len() < needed {
                            guard.scratch.resize(needed, 0.0);
                        }
                        let CallbackState { cb, scratch, .. } = &mut *guard;
                        let interleaved = &mut scratch[..needed];
                        cb(interleaved);

                        if num_buffers == 1 && buffers[0].mNumberChannels as usize == ch {
                            if !buffers[0].mData.is_null() {
                                let max_samples =
                                    buffers[0].mDataByteSize as usize / size_of::<f32>();
                                let count = needed.min(max_samples);
                                let dst = std::slice::from_raw_parts_mut(
                                    buffers[0].mData.cast::<f32>(),
                                    count,
                                );
                                dst.copy_from_slice(&interleaved[..count]);
                                buffers[0].mDataByteSize = (count * size_of::<f32>()) as u32;
                            }
                        } else {
                            // Zero-allocation planar deinterleave directly into CoreAudio buffers.
                            let mut plane_idx = 0usize;
                            for buf in buffers.iter_mut() {
                                if buf.mData.is_null() {
                                    continue;
                                }
                                let max_frames = buf.mDataByteSize as usize / size_of::<f32>();
                                let count = frames.min(max_frames);
                                let dst =
                                    std::slice::from_raw_parts_mut(buf.mData.cast::<f32>(), count);
                                let src_ch = plane_idx.min(ch.saturating_sub(1));
                                for (f, slot) in dst.iter_mut().enumerate() {
                                    *slot = interleaved[f * ch + src_ch];
                                }
                                buf.mDataByteSize = (count * size_of::<f32>()) as u32;
                                plane_idx += 1;
                            }
                        }

                        *is_silence.as_ptr() = Bool::NO;
                        0
                    },
                );

                let block_ptr = RcBlock::as_ptr(&render_block);
                let source_node = AVAudioSourceNode::initWithFormat_renderBlock(
                    AVAudioSourceNode::alloc(),
                    &format,
                    block_ptr,
                );
                let source_as_node: &AVAudioNode = &source_node;
                let mixer = engine.mainMixerNode();
                let mixer_as_node: &AVAudioNode = &mixer;

                engine.attachNode(source_as_node);
                engine.connect_to_format(source_as_node, mixer_as_node, Some(&format));
                engine.prepare();
                engine
                    .startAndReturnError()
                    .map_err(|err| format!("AVAudioEngine start failed: {err:?}"))?;
                latency_micros.store(
                    (output_node.presentationLatency() * 1_000_000.0) as u64,
                    Ordering::Relaxed,
                );
                watch.playing.store(true, Ordering::Release);
                spawn_stall_watchdog(Arc::clone(&watch), on_event)?;

                Ok((
                    Self {
                        engine,
                        source_node,
                        _render_block: render_block,
                        watch,
                    },
                    config,
                ))
            }
        }

        pub(crate) fn play(&self) -> Result<(), String> {
            unsafe {
                if !self.engine.isRunning() {
                    self.engine
                        .startAndReturnError()
                        .map_err(|err| format!("AVAudioEngine resume failed: {err:?}"))?;
                }
            }
            self.watch.playing.store(true, Ordering::Release);
            Ok(())
        }

        pub(crate) fn pause(&self) {
            self.watch.playing.store(false, Ordering::Release);
            unsafe {
                self.engine.pause();
            }
        }
    }

    impl Drop for MacOsSpatialStream {
        fn drop(&mut self) {
            self.watch.closed.store(true, Ordering::Release);
            unsafe {
                self.engine.stop();
                let source_as_node: &AVAudioNode = &self.source_node;
                self.engine.detachNode(source_as_node);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use platform::MacOsSpatialStream;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_engine_requires_non_exclusive_default_device() {
        assert!(should_use_spatial_engine(true, false, None));
        assert!(!should_use_spatial_engine(false, false, None));
        assert!(!should_use_spatial_engine(true, true, None));
        assert!(!should_use_spatial_engine(
            true,
            false,
            Some("coreaudio:dac")
        ));
    }
}
