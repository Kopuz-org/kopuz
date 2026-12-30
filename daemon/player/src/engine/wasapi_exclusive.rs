//! Native Windows WASAPI Exclusive Mode output stream.
//!
//! Bypasses the Windows Audio Engine mixer (`AUDCLNT_SHAREMODE_EXCLUSIVE`),
//! negotiates the track's native sample rate and highest lossless integer PCM
//! format directly with the hardware driver, and feeds buffers from an
//! event-driven `Pro Audio` MMCSS render thread.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use super::sink::{f32_to_i16_exact, f32_to_i24_exact, f32_to_i32_exact};

/// Hardware PCM wire formats negotiated with WASAPI Exclusive endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PcmFormat {
    I32,
    /// 24 valid bits MSB-aligned inside a 32-bit little-endian container.
    I24In32,
    /// 24-bit packed 3-byte little-endian samples.
    I24Packed,
    I16,
    F32,
}

impl PcmFormat {
    pub(crate) const fn bit_depth(self) -> u32 {
        match self {
            Self::I32 | Self::F32 => 32,
            Self::I24In32 | Self::I24Packed => 24,
            Self::I16 => 16,
        }
    }

    pub(crate) const fn container_bytes(self) -> usize {
        match self {
            Self::I32 | Self::I24In32 | Self::F32 => 4,
            Self::I24Packed => 3,
            Self::I16 => 2,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::I32 => "S32",
            Self::I24In32 => "S24_32",
            Self::I24Packed => "S24",
            Self::I16 => "S16",
            Self::F32 => "F32",
        }
    }
}

/// Ordered candidate formats prioritizing lossless integer precision matching
/// or exceeding the track's bit depth.
pub(crate) fn candidate_formats(source_bit_depth: Option<u32>) -> Vec<PcmFormat> {
    match source_bit_depth {
        Some(bits) if bits <= 16 => vec![
            PcmFormat::I16,
            PcmFormat::I24In32,
            PcmFormat::I32,
            PcmFormat::I24Packed,
            PcmFormat::F32,
        ],
        Some(bits) if bits <= 24 => vec![
            PcmFormat::I24In32,
            PcmFormat::I24Packed,
            PcmFormat::I32,
            PcmFormat::F32,
            PcmFormat::I16,
        ],
        _ => vec![
            PcmFormat::I32,
            PcmFormat::I24In32,
            PcmFormat::I24Packed,
            PcmFormat::F32,
            PcmFormat::I16,
        ],
    }
}

/// Ordered candidate sample rates: exact requested rate first, then the
/// standard ones sorted by proximity.
pub(crate) fn candidate_rates(desired: Option<u32>, default_rate: u32) -> Vec<u32> {
    const STANDARD: [u32; 8] = [
        44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000,
    ];
    let target = desired.unwrap_or(default_rate).max(1);
    let mut rates = Vec::with_capacity(STANDARD.len() + 2);
    rates.push(target);
    let mut fallbacks: Vec<u32> = STANDARD
        .into_iter()
        .chain(std::iter::once(default_rate))
        .filter(|&r| r > 0 && r != target)
        .collect();
    fallbacks.sort_by_key(|&r| r.abs_diff(target));
    fallbacks.dedup();
    rates.extend(fallbacks);
    rates
}

/// Pack normalized `f32` samples (`-1.0..=1.0`) into little-endian hardware PCM bytes.
pub(crate) fn pack_f32_to_pcm(samples: &[f32], dst: &mut [u8], format: PcmFormat) {
    for (&sample, out) in samples
        .iter()
        .zip(dst.chunks_exact_mut(format.container_bytes()))
    {
        match format {
            PcmFormat::I16 => out.copy_from_slice(&f32_to_i16_exact(sample).to_le_bytes()),
            PcmFormat::I24Packed => {
                out.copy_from_slice(&f32_to_i24_exact(sample).to_le_bytes()[..3]);
            }
            PcmFormat::I24In32 => {
                out.copy_from_slice(&(f32_to_i24_exact(sample) << 8).to_le_bytes());
            }
            PcmFormat::I32 => out.copy_from_slice(&f32_to_i32_exact(sample).to_le_bytes()),
            PcmFormat::F32 => out.copy_from_slice(&sample.to_le_bytes()),
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HANDLE, S_OK, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Media::Audio::{
        AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_INVALIDATED,
        AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, IAudioClient,
        IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, eConsole, eRender,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows::Win32::System::Threading::{
        AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
        WaitForSingleObject,
    };
    use windows::core::{HSTRING, Owned, PCWSTR, w};

    use super::{PcmFormat, candidate_formats, candidate_rates, pack_f32_to_pcm};
    use crate::engine::sink::{DataCallbackFactory, SinkConfig, SinkEvent};
    use crate::output::OutputMode;

    enum ThreadCmd {
        Play,
        Pause,
        Stop,
    }

    type OpenReply = Result<SinkConfig, (String, DataCallbackFactory)>;

    struct ExclusiveSetup {
        client: IAudioClient,
        render: IAudioRenderClient,
        event: Owned<HANDLE>,
        config: SinkConfig,
        pcm_format: PcmFormat,
        buffer_len_frames: u32,
    }

    pub(crate) struct WasapiExclusiveStream {
        cmd_tx: mpsc::Sender<ThreadCmd>,
        join: Option<std::thread::JoinHandle<()>>,
    }

    impl WasapiExclusiveStream {
        pub(crate) fn open(
            endpoint_id: Option<String>,
            desired_rate: Option<u32>,
            source_bit_depth: Option<u32>,
            buffer_frames: u32,
            make_cb: DataCallbackFactory,
            on_event: Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
            latency_micros: Arc<AtomicU64>,
        ) -> Result<(Self, SinkConfig), (String, Option<DataCallbackFactory>)> {
            let (ready_tx, ready_rx) = mpsc::channel::<OpenReply>();
            let (cb_tx, cb_rx) = mpsc::channel::<DataCallbackFactory>();
            let (cmd_tx, cmd_rx) = mpsc::channel::<ThreadCmd>();

            let join = match std::thread::Builder::new()
                .name("kopuz-wasapi-exclusive".to_string())
                .spawn(move || {
                    run_thread(
                        endpoint_id,
                        desired_rate,
                        source_bit_depth,
                        buffer_frames,
                        cb_rx,
                        on_event,
                        latency_micros,
                        ready_tx,
                        cmd_rx,
                    );
                }) {
                Ok(join) => join,
                Err(e) => {
                    return Err((
                        format!("failed to spawn WASAPI exclusive thread: {e}"),
                        Some(make_cb),
                    ));
                }
            };

            if let Err(mpsc::SendError(make_cb)) = cb_tx.send(make_cb) {
                let _ = join.join();
                return Err((
                    "WASAPI exclusive thread exited before receiving callback".to_string(),
                    Some(make_cb),
                ));
            }

            match ready_rx.recv() {
                Ok(Ok(config)) => Ok((
                    Self {
                        cmd_tx,
                        join: Some(join),
                    },
                    config,
                )),
                Ok(Err((error, make_cb))) => {
                    let _ = join.join();
                    Err((error, Some(make_cb)))
                }
                Err(_) => {
                    let _ = join.join();
                    Err((
                        "WASAPI exclusive thread exited before reporting status".to_string(),
                        None,
                    ))
                }
            }
        }

        pub(crate) fn play(&self) -> Result<(), String> {
            self.cmd_tx
                .send(ThreadCmd::Play)
                .map_err(|_| "WASAPI exclusive stream closed".to_string())
        }

        pub(crate) fn pause(&self) {
            let _ = self.cmd_tx.send(ThreadCmd::Pause);
        }
    }

    impl Drop for WasapiExclusiveStream {
        fn drop(&mut self) {
            let _ = self.cmd_tx.send(ThreadCmd::Stop);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    fn build_wave_format(
        channels: u16,
        sample_rate: u32,
        format: PcmFormat,
    ) -> WAVEFORMATEXTENSIBLE {
        let bits_per_container = (format.container_bytes() * 8) as u16;
        let block_align = channels * format.container_bytes() as u16;
        let avg_bytes_per_sec = sample_rate * u32::from(block_align);
        let channel_mask = match channels {
            1 => 0x4,
            2 => 0x3,
            _ => (1u32 << channels.min(18)) - 1,
        };
        let sub_format = match format {
            PcmFormat::F32 => KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            _ => KSDATAFORMAT_SUBTYPE_PCM,
        };
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: channels,
                nSamplesPerSec: sample_rate,
                nAvgBytesPerSec: avg_bytes_per_sec,
                nBlockAlign: block_align,
                wBitsPerSample: bits_per_container,
                cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: format.bit_depth() as u16,
            },
            dwChannelMask: channel_mask,
            SubFormat: sub_format,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_thread(
        endpoint_id: Option<String>,
        desired_rate: Option<u32>,
        source_bit_depth: Option<u32>,
        buffer_frames: u32,
        cb_rx: mpsc::Receiver<DataCallbackFactory>,
        on_event: Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
        latency_micros: Arc<AtomicU64>,
        ready_tx: mpsc::Sender<OpenReply>,
        cmd_rx: mpsc::Receiver<ThreadCmd>,
    ) {
        let Ok(make_cb) = cb_rx.recv() else {
            return;
        };
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            let _ = ready_tx.send(Err((format!("COM init failed: {hr:?}"), make_cb)));
            return;
        }
        let _com = ComGuard;

        let setup = (|| -> Result<ExclusiveSetup, String> {
            let enumerator: IMMDeviceEnumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                    .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;

            let device: IMMDevice = match endpoint_id.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => {
                    let wide = HSTRING::from(id);
                    unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }
                        .map_err(|e| format!("WASAPI endpoint not found: {e}"))?
                }
                None => unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
                    .map_err(|e| format!("default WASAPI endpoint unavailable: {e}"))?,
            };

            let mut client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
                .map_err(|e| format!("IAudioClient activation failed: {e}"))?;

            let mix_ptr = unsafe { client.GetMixFormat() }
                .map_err(|e| format!("GetMixFormat failed: {e}"))?;
            let (default_channels, default_rate) = unsafe {
                let mix = &*mix_ptr;
                let ch = mix.nChannels.max(1);
                let rate = mix.nSamplesPerSec.max(44_100);
                CoTaskMemFree(Some(mix_ptr.cast()));
                (ch, rate)
            };

            let rates = candidate_rates(desired_rate, default_rate);
            let formats = candidate_formats(source_bit_depth);
            let mut chosen = None;
            'search: for rate in rates {
                for &fmt in &formats {
                    let wfx = build_wave_format(default_channels, rate, fmt);
                    let supported = unsafe {
                        client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &wfx.Format, None)
                    };
                    if supported == S_OK {
                        chosen = Some((rate, fmt, wfx));
                        break 'search;
                    }
                }
            }

            let (sample_rate, pcm_format, wfx) = chosen.ok_or_else(|| {
                "endpoint rejected all exclusive PCM formats at requested rate".to_string()
            })?;

            let mut default_period = 0i64;
            let mut min_period = 0i64;
            unsafe {
                client
                    .GetDevicePeriod(Some(&mut default_period), Some(&mut min_period))
                    .map_err(|e| format!("GetDevicePeriod failed: {e}"))?;
            }

            let requested_hns = if buffer_frames > 0 {
                let hns = (i64::from(buffer_frames) * 10_000_000) / i64::from(sample_rate);
                hns.max(min_period)
            } else {
                default_period.max(min_period)
            };

            let init = unsafe {
                client.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    requested_hns,
                    requested_hns,
                    &wfx.Format,
                    None,
                )
            };
            if let Err(err) = init {
                if err.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                    let aligned_frames = unsafe { client.GetBufferSize() }
                        .map_err(|e| format!("GetBufferSize after alignment failed: {e}"))?;
                    let aligned_hns = ((10_000_000.0 * f64::from(aligned_frames)
                        / f64::from(sample_rate))
                        + 0.5) as i64;
                    drop(client);
                    client = unsafe { device.Activate(CLSCTX_ALL, None) }
                        .map_err(|e| format!("IAudioClient reactivation failed: {e}"))?;
                    unsafe {
                        client
                            .Initialize(
                                AUDCLNT_SHAREMODE_EXCLUSIVE,
                                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                aligned_hns,
                                aligned_hns,
                                &wfx.Format,
                                None,
                            )
                            .map_err(|e| format!("WASAPI exclusive aligned init failed: {e}"))?;
                    }
                } else {
                    return Err(format!("WASAPI exclusive init failed: {err}"));
                }
            }

            let event = unsafe { CreateEventW(None, false, false, None) }
                .map_err(|e| format!("CreateEventW failed: {e}"))?;
            let event = unsafe { Owned::new(event) };
            unsafe { client.SetEventHandle(*event) }
                .map_err(|e| format!("SetEventHandle failed: {e}"))?;

            let actual_frames = unsafe { client.GetBufferSize() }
                .map_err(|e| format!("GetBufferSize failed: {e}"))?;
            let render: IAudioRenderClient = unsafe { client.GetService() }
                .map_err(|e| format!("IAudioRenderClient failed: {e}"))?;

            let stream_latency_hns = unsafe { client.GetStreamLatency() }.unwrap_or(0);
            let buffer_us = (u64::from(actual_frames) * 1_000_000) / u64::from(sample_rate);
            latency_micros.store(
                (stream_latency_hns.max(0) as u64 / 10) + buffer_us,
                Ordering::Relaxed,
            );

            let config = SinkConfig {
                channels: usize::from(default_channels),
                sample_rate,
                bit_depth: Some(pcm_format.bit_depth()),
                sample_format: pcm_format.label(),
                buffer_frames: actual_frames,
                mode: OutputMode::WasapiExclusive,
            };
            Ok(ExclusiveSetup {
                client,
                render,
                event,
                config,
                pcm_format,
                buffer_len_frames: actual_frames,
            })
        })();

        let ExclusiveSetup {
            client,
            render,
            event,
            config,
            pcm_format,
            buffer_len_frames,
        } = match setup {
            Ok(parts) => parts,
            Err(error) => {
                let _ = ready_tx.send(Err((error, make_cb)));
                return;
            }
        };

        let mut scratch = vec![0.0_f32; buffer_len_frames as usize * config.channels];
        let byte_len = scratch.len() * pcm_format.container_bytes();

        unsafe {
            if let Ok(ptr) = render.GetBuffer(buffer_len_frames) {
                std::ptr::write_bytes(ptr, 0, byte_len);
                let _ = render.ReleaseBuffer(buffer_len_frames, 0);
            }
        }

        if let Err(e) = unsafe { client.Start() } {
            let _ = ready_tx.send(Err((
                format!("WASAPI exclusive Start failed: {e}"),
                make_cb,
            )));
            return;
        }

        let mut data_cb = make_cb(config);
        let _ = ready_tx.send(Ok(config));

        let mut task_index = 0u32;
        let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) }.ok();

        let buffer_dur = Duration::from_secs_f64(
            f64::from(buffer_len_frames) / f64::from(config.sample_rate.max(1)),
        );
        let stall_timeout = Duration::from_secs(2).max(buffer_dur * 8);
        let mut last_signal = Instant::now();
        let mut running = true;
        'render: loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    ThreadCmd::Play => {
                        if !running {
                            if let Err(err) = unsafe { client.Start() } {
                                on_event(if err.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                                    SinkEvent::DeviceLost
                                } else {
                                    SinkEvent::StreamStalled
                                });
                                break 'render;
                            }
                            running = true;
                            last_signal = Instant::now();
                        }
                    }
                    ThreadCmd::Pause => {
                        if running {
                            let _ = unsafe { client.Stop() };
                            running = false;
                            last_signal = Instant::now();
                        }
                    }
                    ThreadCmd::Stop => break 'render,
                }
            }

            let wait = unsafe { WaitForSingleObject(*event, 100) };
            if !running {
                last_signal = Instant::now();
                continue;
            }
            if wait != WAIT_OBJECT_0 {
                if wait != WAIT_TIMEOUT || last_signal.elapsed() >= stall_timeout {
                    on_event(SinkEvent::StreamStalled);
                    break 'render;
                }
                continue;
            }
            last_signal = Instant::now();

            let ptr = match unsafe { render.GetBuffer(buffer_len_frames) } {
                Ok(ptr) => ptr,
                Err(err) if err.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                    on_event(SinkEvent::DeviceLost);
                    break;
                }
                Err(_) => {
                    on_event(SinkEvent::StreamStalled);
                    break;
                }
            };

            let _ = data_cb(&mut scratch[..]);

            let dst = unsafe { std::slice::from_raw_parts_mut(ptr, byte_len) };
            pack_f32_to_pcm(&scratch, dst, pcm_format);

            if let Err(err) = unsafe { render.ReleaseBuffer(buffer_len_frames, 0) } {
                if err.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                    on_event(SinkEvent::DeviceLost);
                } else {
                    on_event(SinkEvent::StreamStalled);
                }
                break;
            }
        }

        let _ = unsafe { client.Stop() };
        if let Some(handle) = mmcss {
            let _ = unsafe { AvRevertMmThreadCharacteristics(handle) };
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) use platform::WasapiExclusiveStream;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_formats_match_source_bit_depth() {
        assert_eq!(candidate_formats(Some(16))[0], PcmFormat::I16);
        assert_eq!(candidate_formats(Some(24))[0], PcmFormat::I24In32);
        assert_eq!(candidate_formats(Some(32))[0], PcmFormat::I32);
    }

    #[test]
    fn candidate_rates_try_exact_desired_first() {
        let rates = candidate_rates(Some(96_000), 48_000);
        assert_eq!(rates[0], 96_000);
        assert_eq!(rates[1], 88_200);
    }

    #[test]
    fn pack_f32_preserves_extremes_and_zero_across_integer_formats() {
        let samples = [-1.0_f32, 0.0, 1.0];

        let mut i16_buf = [0u8; 6];
        pack_f32_to_pcm(&samples, &mut i16_buf, PcmFormat::I16);
        assert_eq!(i16::from_le_bytes([i16_buf[0], i16_buf[1]]), i16::MIN);
        assert_eq!(i16::from_le_bytes([i16_buf[2], i16_buf[3]]), 0);
        assert_eq!(i16::from_le_bytes([i16_buf[4], i16_buf[5]]), i16::MAX);

        let mut i24_buf = [0u8; 9];
        pack_f32_to_pcm(&samples, &mut i24_buf, PcmFormat::I24Packed);
        assert_eq!(&i24_buf[0..3], &[0x00, 0x00, 0x80]);
        assert_eq!(&i24_buf[3..6], &[0x00, 0x00, 0x00]);
        assert_eq!(&i24_buf[6..9], &[0xFF, 0xFF, 0x7F]);

        let mut i24_32_buf = [0u8; 12];
        pack_f32_to_pcm(&samples, &mut i24_32_buf, PcmFormat::I24In32);
        assert_eq!(i24_32_buf[0], 0);
        assert_eq!(
            i32::from_le_bytes(i24_32_buf[8..12].try_into().unwrap()) >> 8,
            8_388_607
        );

        let mut i32_buf = [0u8; 12];
        pack_f32_to_pcm(&samples, &mut i32_buf, PcmFormat::I32);
        assert_eq!(
            i32::from_le_bytes(i32_buf[0..4].try_into().unwrap()),
            i32::MIN
        );
        assert_eq!(i32::from_le_bytes(i32_buf[4..8].try_into().unwrap()), 0);
        assert_eq!(
            i32::from_le_bytes(i32_buf[8..12].try_into().unwrap()),
            i32::MAX
        );
    }
}
