//! JNI bridge to `moe.kopuz.kopuz.MaterialExpressive` (dynamic color, haptics, edge-to-edge bars, live system config).

use gpui_mobile::android::jni as jni_helpers;
use jni::objects::JValue;
use theme::mobile::Haptic;
use theme::{ANDROID_ROLE_COUNT, AndroidPalette, M3Colors};

const CLASS: &str = "moe.kopuz.kopuz.MaterialExpressive";

/// Live system accessibility and typography state read from Android's `Configuration` and `Settings`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemConfig {
    pub font_scale: f32,
    pub contrast: f32,
    pub reduce_motion: bool,
    pub dark: bool,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            contrast: 0.0,
            reduce_motion: false,
            dark: true,
        }
    }
}

/// Monotonic `(config_gen, insets_gen)` counters bumped by `GpuiInputActivity` callbacks.
pub fn generations() -> (i32, i32) {
    let packed = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let value = env
            .call_static_method(
                &class,
                jni::jni_str!("generations"),
                jni::jni_sig!("()J"),
                &[],
            )
            .and_then(|v| v.j())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
        Ok(value)
    })
    .unwrap_or(0);
    ((packed >> 32) as i32, packed as i32)
}

/// Read true edge-to-edge system bar + display cutout insets in logical dp from Android's `WindowInsets`.
pub fn read_safe_insets() -> Option<theme::mobile::Insets> {
    let raw = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        let value = env
            .call_static_method(
                &class,
                jni::jni_str!("readSafeInsetsDp"),
                jni::jni_sig!("(Landroid/app/Activity;)Ljava/lang/String;"),
                &[JValue::Object(&act)],
            )
            .and_then(|v| v.l())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
        Ok(jni_helpers::get_string(env, &value))
    })
    .ok()?;
    parse_safe_insets(&raw)
}

fn parse_safe_insets(raw: &str) -> Option<theme::mobile::Insets> {
    if raw.is_empty() {
        return None;
    }
    let mut parts = raw.split(',');
    let next = |parts: &mut std::str::Split<'_, char>| {
        parts
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(gpui::px)
    };
    Some(theme::mobile::Insets {
        top: next(&mut parts)?,
        bottom: next(&mut parts)?,
        left: next(&mut parts)?,
        right: next(&mut parts)?,
    })
}

/// Ask Android's `ConnectivityManager` whether the active network has OS-validated internet.
pub fn has_validated_internet() -> Option<bool> {
    let code = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        let value = env
            .call_static_method(
                &class,
                jni::jni_str!("hasValidatedInternet"),
                jni::jni_sig!("(Landroid/content/Context;)I"),
                &[JValue::Object(&act)],
            )
            .and_then(|v| v.i())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
        Ok(value)
    })
    .ok()?;
    match code {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Read Android's current font scale, contrast level, reduce-motion flag, and night mode.
pub fn read_system_config() -> SystemConfig {
    let raw = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        let value = env
            .call_static_method(
                &class,
                jni::jni_str!("readSystemConfigString"),
                jni::jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
                &[JValue::Object(&act)],
            )
            .and_then(|v| v.l())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
        Ok(jni_helpers::get_string(env, &value))
    })
    .unwrap_or_default();
    parse_system_config(&raw)
}

/// Read Android 12+/14+ Material You dark and light dynamic palettes plus system contrast.
pub fn read_palette(contrast: f32) -> AndroidPalette {
    AndroidPalette {
        dark: read_mode_palette(true),
        light: read_mode_palette(false),
        contrast,
    }
}

fn read_mode_palette(dark: bool) -> Option<M3Colors> {
    let raw = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        let value = env
            .call_static_method(
                &class,
                jni::jni_str!("readSystemPaletteHex"),
                jni::jni_sig!("(Landroid/content/Context;Z)Ljava/lang/String;"),
                &[JValue::Object(&act), JValue::Bool(dark)],
            )
            .and_then(|v| v.l())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
        Ok(jni_helpers::get_string(env, &value))
    })
    .ok()?;
    parse_palette_hex(&raw, dark)
}

/// Dispatch a Material 3 Expressive semantic haptic event on the Android host view.
pub fn perform_haptic(kind: Haptic) {
    let code = match kind {
        Haptic::Click => 0,
        Haptic::ToggleOn => 1,
        Haptic::ToggleOff => 2,
        Haptic::SegmentTick => 3,
        Haptic::SliderTick => 4,
        Haptic::Confirm => 5,
        Haptic::LongPress => 6,
        Haptic::Reject => 7,
    };
    let _ = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        env.call_static_method(
            &class,
            jni::jni_str!("performHaptic"),
            jni::jni_sig!("(Landroid/app/Activity;I)V"),
            &[JValue::Object(&act), JValue::Int(code)],
        )
        .map_err(|error| {
            env.exception_clear();
            error.to_string()
        })?;
        Ok(())
    });
}

/// Sync Android edge-to-edge status and navigation bar icon contrast and window background.
pub fn update_system_bars(dark: bool, surface_argb: u32, nav_argb: u32) {
    let _ = jni_helpers::with_env(|env| {
        let class = jni_helpers::find_app_class(env, CLASS)?;
        let act = jni_helpers::activity(env)?;
        env.call_static_method(
            &class,
            jni::jni_str!("updateSystemBars"),
            jni::jni_sig!("(Landroid/app/Activity;ZII)V"),
            &[
                JValue::Object(&act),
                JValue::Bool(dark),
                JValue::Int(surface_argb as i32),
                JValue::Int(nav_argb as i32),
            ],
        )
        .map_err(|error| {
            env.exception_clear();
            error.to_string()
        })?;
        Ok(())
    });
}

fn parse_system_config(raw: &str) -> SystemConfig {
    let mut parts = raw.split(',');
    let font_scale = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(1.0);
    let contrast = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let reduce_motion = parts.next().is_some_and(|s| s == "1");
    let dark = parts.next().is_none_or(|s| s != "0");
    SystemConfig {
        font_scale,
        contrast,
        reduce_motion,
        dark,
    }
}

fn parse_palette_hex(raw: &str, dark: bool) -> Option<M3Colors> {
    if raw.is_empty() {
        return None;
    }
    let roles: Vec<u32> = raw
        .split(',')
        .filter_map(|hex| u32::from_str_radix(hex.trim(), 16).ok())
        .collect();
    if roles.len() < ANDROID_ROLE_COUNT {
        return None;
    }
    M3Colors::from_android_argb(&roles, dark)
}
