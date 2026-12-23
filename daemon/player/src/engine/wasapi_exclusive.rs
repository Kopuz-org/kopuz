//! Native Windows WASAPI Exclusive Mode output stream.
//!
//! Bypasses the Windows Audio Engine mixer (`AUDCLNT_SHAREMODE_EXCLUSIVE`),
//! negotiates the track's native sample rate and highest lossless integer PCM
//! format directly with the hardware driver, and feeds buffers from an
//! event-driven `Pro Audio` MMCSS render thread.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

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

/// Ordered candidate sample rates: exact requested rate first, then standard
/// audiophile rates sorted by proximity.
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
    let stride = format.container_bytes();
    let count = samples.len().min(dst.len() / stride);
    match format {
        PcmFormat::I16 => {
            for (i, &s) in samples[..count].iter().enumerate() {
                let clamped = if s.is_finite() {
                    s.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                let val = (f64::from(clamped) * 32_768.0)
                    .round()
                    .clamp(f64::from(i16::MIN), f64::from(i16::MAX))
                    as i16;
                dst[i * 2..i * 2 + 2].copy_from_slice(&val.to_le_bytes());
            }
        }
        PcmFormat::I24Packed => {
            const MAX_I24: i32 = 8_388_607;
            const MIN_I24: i32 = -8_388_608;
            for (i, &s) in samples[..count].iter().enumerate() {
                let clamped = if s.is_finite() {
                    f64::from(s.clamp(-1.0, 1.0))
                } else {
                    0.0
                };
                let val = (clamped * 8_388_608.0).round() as i32;
                let val = val.clamp(MIN_I24, MAX_I24);
                let bytes = val.to_le_bytes();
                dst[i * 3..i * 3 + 3].copy_from_slice(&bytes[..3]);
            }
        }
        PcmFormat::I24In32 => {
            const MAX_I24: i32 = 8_388_607;
            const MIN_I24: i32 = -8_388_608;
            for (i, &s) in samples[..count].iter().enumerate() {
                let clamped = if s.is_finite() {
                    f64::from(s.clamp(-1.0, 1.0))
                } else {
                    0.0
                };
                let val = ((clamped * 8_388_608.0).round() as i32).clamp(MIN_I24, MAX_I24) << 8;
                dst[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
        }
        PcmFormat::I32 => {
            for (i, &s) in samples[..count].iter().enumerate() {
                let clamped = if s.is_finite() {
                    f64::from(s.clamp(-1.0, 1.0))
                } else {
                    0.0
                };
                let val = (clamped * 2_147_483_648.0)
                    .round()
                    .clamp(f64::from(i32::MIN), f64::from(i32::MAX))
                    as i32;
                dst[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
        }
        PcmFormat::F32 => {
            for (i, &s) in samples[..count].iter().enumerate() {
                dst[i * 4..i * 4 + 4].copy_from_slice(&s.to_le_bytes());
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, S_OK, WAIT_OBJECT_0};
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
        AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, SetEvent,
        WaitForSingleObject,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    use super::{PcmFormat, candidate_formats, candidate_rates, pack_f32_to_pcm};
    use crate::engine::sink::{DataCallbackFactory, SinkConfig, SinkEvent};
    use crate::output::OutputMode;

    enum ThreadCmd {
        Play,
        Pause,
        Stop,
    }

    pub(crate) struct WasapiExclusiveStream {
        cmd_tx: mpsc::Sender<ThreadCmd>,
        wake: Arc<AtomicBool>,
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
        ) -> Result<(Self, SinkConfig), String> {
            let (ready_tx, ready_rx) = mpsc::channel::<Result<SinkConfig, String>>();
            let (cmd_tx, cmd_rx) = mpsc::channel::<ThreadCmd>();
            let wake = Arc::new(AtomicBool::new(false));
            let thread_wake = Arc::clone(&wake);

            let join = std::thread::Builder::new()
                .name("kopuz-wasapi-exclusive".to_string())
                .spawn(move || {
                    run_thread(
                        endpoint_id,
                        desired_rate,
                        source_bit_depth,
                        buffer_frames,
                        make_cb,
                        on_event,
                        latency_micros,
                        ready_tx,
                        cmd_rx,
                        thread_wake,
                    );
                })
                .map_err(|e| format!("failed to spawn WASAPI exclusive thread: {e}"))?;

            match ready_rx.recv() {
                Ok(Ok(config)) => Ok((
                    Self {
                        cmd_tx,
                        wake,
                        join: Some(join),
                    },
                    config,
                )),
                Ok(Err(error)) => {
                    let _ = join.join();
                    Err(error)
                }
                Err(_) => {
                    let _ = join.join();
                    Err("WASAPI exclusive thread exited before reporting status".to_string())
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
            self.wake.store(true, Ordering::Release);
            let _ = self.cmd_tx.send(ThreadCmd::Stop);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            // SAFETY: balanced with CoInitializeEx on the same thread.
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
            1 => 0x4, // SPEAKER_FRONT_CENTER
            2 => 0x3, // SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT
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
        make_cb: DataCallbackFactory,
        on_event: Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
        latency_micros: Arc<AtomicU64>,
        ready_tx: mpsc::Sender<Result<SinkConfig, String>>,
        cmd_rx: mpsc::Receiver<ThreadCmd>,
        wake: Arc<AtomicBool>,
    ) {
        // SAFETY: COM apartment is initialized and uninitialized on this thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            let _ = ready_tx.send(Err(format!("COM init failed: {hr:?}")));
            return;
        }
        let _com = ComGuard;

        let setup = (|| -> Result<
            (
                IAudioClient,
                IAudioRenderClient,
                HANDLE,
                SinkConfig,
                PcmFormat,
                u32,
            ),
            String,
        > {
            // SAFETY: standard MMDeviceEnumerator activation.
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
                        client.IsFormatSupported(
                            AUDCLNT_SHAREMODE_EXCLUSIVE,
                            &wfx.Format,
                            None,
                        )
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
                    let aligned_hns =
                        ((10_000_000.0 * f64::from(aligned_frames) / f64::from(sample_rate)) + 0.5)
                            as i64;
                    // Per WASAPI spec, release and reactivate a fresh IAudioClient before retrying Initialize.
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
            if let Err(e) = unsafe { client.SetEventHandle(event) } {
                unsafe {
                    let _ = CloseHandle(event);
                }
                return Err(format!("SetEventHandle failed: {e}"));
            }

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
            Ok((client, render, event, config, pcm_format, actual_frames))
        })();

        let (client, render, event, config, pcm_format, buffer_len_frames) = match setup {
            Ok(parts) => parts,
            Err(error) => {
                let _ = ready_tx.send(Err(error));
                return;
            }
        };

        let mut data_cb = make_cb(config);
        let mut scratch = vec![0.0_f32; buffer_len_frames as usize * config.channels];

        // Prime initial buffer with silence so hardware starts cleanly.
        unsafe {
            if let Ok(ptr) = render.GetBuffer(buffer_len_frames) {
                let byte_len =
                    buffer_len_frames as usize * config.channels * pcm_format.container_bytes();
                std::ptr::write_bytes(ptr, 0, byte_len);
                let _ = render.ReleaseBuffer(buffer_len_frames, 0);
            }
        }

        if let Err(e) = unsafe { client.Start() } {
            unsafe {
                let _ = CloseHandle(event);
            }
            let _ = ready_tx.send(Err(format!("WASAPI exclusive Start failed: {e}")));
            return;
        }

        let _ = ready_tx.send(Ok(config));

        let mut task_index = 0u32;
        let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) }.ok();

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
                        }
                    }
                    ThreadCmd::Pause => {
                        if running {
                            let _ = unsafe { client.Stop() };
                            running = false;
                        }
                    }
                    ThreadCmd::Stop => {
                        let _ = unsafe { client.Stop() };
                        if let Some(handle) = mmcss {
                            let _ = unsafe { AvRevertMmThreadCharacteristics(handle) };
                        }
                        unsafe {
                            let _ = CloseHandle(event);
                        }
                        return;
                    }
                }
            }
            if wake.load(Ordering::Acquire) {
                break;
            }

            let wait = unsafe { WaitForSingleObject(event, 100) };
            if wait != WAIT_OBJECT_0 || !running {
                continue;
            }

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

            let sample_count = buffer_len_frames as usize * config.channels;
            if scratch.len() < sample_count {
                scratch.resize(sample_count, 0.0);
            }
            let samples = &mut scratch[..sample_count];
            data_cb(samples);

            let byte_len = sample_count * pcm_format.container_bytes();
            let dst = unsafe { std::slice::from_raw_parts_mut(ptr, byte_len) };
            pack_f32_to_pcm(samples, dst, pcm_format);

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
        let _ = unsafe { SetEvent(event) };
        if let Some(handle) = mmcss {
            let _ = unsafe { AvRevertMmThreadCharacteristics(handle) };
        }
        unsafe {
            let _ = CloseHandle(event);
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
        assert_eq!(&i24_buf[0..3], &[0x00, 0x00, 0x80]); // -8388608
        assert_eq!(&i24_buf[3..6], &[0x00, 0x00, 0x00]); // 0
        assert_eq!(&i24_buf[6..9], &[0xFF, 0xFF, 0x7F]); // +8388607

        let mut i24_32_buf = [0u8; 12];
        pack_f32_to_pcm(&samples, &mut i24_32_buf, PcmFormat::I24In32);
        assert_eq!(i24_32_buf[0], 0); // LSB padded with 0 in 24-in-32 container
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
