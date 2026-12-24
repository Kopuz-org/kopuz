//! Native macOS CoreAudio Hog Mode and hardware sample-rate switching.
//!
//! Acquires exclusive device ownership via `kAudioDevicePropertyHogMode`,
//! switches the hardware DAC directly to the track's nominal sample rate
//! (`kAudioDevicePropertyNominalSampleRate`), and releases hog mode cleanly
//! when the stream closes.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// A continuous or discrete sample-rate range reported by CoreAudio.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub(crate) struct RateRange {
    pub minimum: f64,
    pub maximum: f64,
}

/// Choose the exact desired hardware rate if supported by any range, otherwise
/// the nearest available rate.
pub(crate) fn pick_best_rate(ranges: &[RateRange], desired: u32) -> Option<f64> {
    if ranges.is_empty() || desired == 0 {
        return None;
    }
    let target = f64::from(desired);
    let mut best: Option<(f64, f64)> = None;
    for range in ranges {
        if !range.minimum.is_finite() || !range.maximum.is_finite() || range.maximum < range.minimum
        {
            continue;
        }
        let candidate = target.clamp(range.minimum, range.maximum);
        let distance = (candidate - target).abs();
        if best.is_none_or(|(_, best_dist)| distance < best_dist) {
            best = Some((candidate, distance));
        }
    }
    best.map(|(rate, _)| rate)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};

    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
        AudioObjectPropertyAddress, AudioObjectSetPropertyData,
        kAudioDevicePropertyAvailableNominalSampleRates, kAudioDevicePropertyHogMode,
        kAudioDevicePropertyNominalSampleRate, kAudioHardwarePropertyTranslateUIDToDevice,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    };
    use objc2_core_foundation::CFString;

    use super::{RateRange, pick_best_rate};

    /// RAII guard holding macOS CoreAudio Hog Mode on a hardware device.
    pub(crate) struct CoreAudioExclusiveHold {
        device: AudioObjectID,
        previous_rate: Option<f64>,
        hog_owned: bool,
    }

    impl CoreAudioExclusiveHold {
        pub(crate) fn acquire(uid: &str, desired_rate: Option<u32>) -> Result<Self, String> {
            let device = translate_uid(uid)
                .ok_or_else(|| format!("CoreAudio device UID not found: {uid}"))?;

            let our_pid = std::process::id() as i32;
            let current_hog: i32 = read_scalar(device, kAudioDevicePropertyHogMode).unwrap_or(-1);
            if current_hog != -1 && current_hog != our_pid {
                return Err(format!(
                    "CoreAudio device is held exclusively by another process (pid {current_hog})"
                ));
            }

            if current_hog != our_pid {
                write_scalar(device, kAudioDevicePropertyHogMode, &our_pid)
                    .map_err(|status| format!("failed to acquire CoreAudio hog mode ({status})"))?;
            }

            let previous_rate: Option<f64> =
                read_scalar(device, kAudioDevicePropertyNominalSampleRate);

            let mut hold = Self {
                device,
                previous_rate,
                hog_owned: true,
            };

            if let Some(desired) = desired_rate {
                let ranges = available_rates(device);
                if let Some(target_rate) = pick_best_rate(&ranges, desired)
                    && previous_rate.is_none_or(|cur| (cur - target_rate).abs() > 0.5)
                {
                    if let Err(status) =
                        write_scalar(device, kAudioDevicePropertyNominalSampleRate, &target_rate)
                    {
                        tracing::warn!(
                            status,
                            target_rate,
                            "CoreAudio device refused nominal sample rate switch"
                        );
                    } else {
                        wait_for_rate(device, target_rate);
                    }
                }
            } else {
                hold.previous_rate = None;
            }

            Ok(hold)
        }
    }

    impl Drop for CoreAudioExclusiveHold {
        fn drop(&mut self) {
            // The switch is asynchronous, and a hold taken right after this one reads the rate as the device's own.
            if let Some(prev) = self.previous_rate
                && write_scalar(self.device, kAudioDevicePropertyNominalSampleRate, &prev).is_ok()
            {
                wait_for_rate(self.device, prev);
            }
            if self.hog_owned {
                let release: i32 = -1;
                let _ = write_scalar(self.device, kAudioDevicePropertyHogMode, &release);
            }
        }
    }

    fn wait_for_rate(device: AudioObjectID, target: f64) {
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if let Some(current) = read_scalar::<f64>(device, kAudioDevicePropertyNominalSampleRate)
                && (current - target).abs() <= 0.5
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn translate_uid(uid: &str) -> Option<AudioObjectID> {
        let uid = CFString::from_str(uid);
        let uid_ref: *const CFString = &*uid;
        let address = AudioObjectPropertyAddress {
            mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let mut device: AudioObjectID = 0;
        let mut size = size_of::<AudioObjectID>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                kAudioObjectSystemObject as AudioObjectID,
                NonNull::from(&address),
                size_of::<*const CFString>() as u32,
                std::ptr::from_ref(&uid_ref).cast(),
                NonNull::from(&mut size),
                NonNull::from(&mut device).cast(),
            )
        };
        (status == 0 && device != 0).then_some(device)
    }

    fn read_scalar<T: Default>(device: AudioObjectID, selector: u32) -> Option<T> {
        let address = AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let mut value = T::default();
        let mut size = size_of::<T>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                device,
                NonNull::from(&address),
                0,
                std::ptr::null(),
                NonNull::from(&mut size),
                NonNull::from(&mut value).cast(),
            )
        };
        (status == 0).then_some(value)
    }

    fn write_scalar<T>(device: AudioObjectID, selector: u32, value: &T) -> Result<(), i32> {
        let address = AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let status = unsafe {
            AudioObjectSetPropertyData(
                device,
                NonNull::from(&address),
                0,
                std::ptr::null(),
                size_of::<T>() as u32,
                NonNull::from(value).cast(),
            )
        };
        if status == 0 { Ok(()) } else { Err(status) }
    }

    fn available_rates(device: AudioObjectID) -> Vec<RateRange> {
        let address = AudioObjectPropertyAddress {
            mSelector: kAudioDevicePropertyAvailableNominalSampleRates,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let mut size = 0u32;
        let status = unsafe {
            AudioObjectGetPropertyDataSize(
                device,
                NonNull::from(&address),
                0,
                std::ptr::null(),
                NonNull::from(&mut size),
            )
        };
        if status != 0 || size == 0 {
            return Vec::new();
        }
        let count = size as usize / size_of::<RateRange>();
        let mut ranges = vec![
            RateRange {
                minimum: 0.0,
                maximum: 0.0,
            };
            count
        ];
        let mut read_size = (count * size_of::<RateRange>()) as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                device,
                NonNull::from(&address),
                0,
                std::ptr::null(),
                NonNull::from(&mut read_size),
                NonNull::new(ranges.as_mut_ptr().cast()).expect("non-null vec"),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ranges.truncate(read_size as usize / size_of::<RateRange>());
        ranges
    }
}

#[cfg(target_os = "macos")]
pub(crate) use platform::CoreAudioExclusiveHold;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_exact_or_nearest_hardware_rate() {
        let ranges = [
            RateRange {
                minimum: 44_100.0,
                maximum: 44_100.0,
            },
            RateRange {
                minimum: 48_000.0,
                maximum: 48_000.0,
            },
            RateRange {
                minimum: 88_200.0,
                maximum: 96_000.0,
            },
            RateRange {
                minimum: 192_000.0,
                maximum: 192_000.0,
            },
        ];
        assert_eq!(pick_best_rate(&ranges, 44_100), Some(44_100.0));
        assert_eq!(pick_best_rate(&ranges, 96_000), Some(96_000.0));
        assert_eq!(pick_best_rate(&ranges, 176_400), Some(192_000.0));
        assert_eq!(pick_best_rate(&[], 48_000), None);
    }
}
