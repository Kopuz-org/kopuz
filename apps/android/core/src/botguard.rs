//! YouTube's BotGuard run in the app's hidden WebView, through `BotguardWebView`, so free and
//! signed-out YouTube Music streams get the playback token the desktop mints in V8.

use std::sync::OnceLock;

use jni::JNIEnv;
use jni::objects::{GlobalRef, JClass, JString, JValue};
use server::ytmusic::botguard::hosted::{self, BotguardHost};

static WEBVIEW: OnceLock<GlobalRef> = OnceLock::new();

/// Looks the class up on this Java thread, where the app's class loader can see it.
pub fn install(env: &mut JNIEnv) -> Result<(), String> {
    let class = env
        .find_class("moe/kopuz/kopuz/compose/BotguardWebView")
        .map_err(|error| format!("BotguardWebView: {error}"))?;
    let class = env
        .new_global_ref(class)
        .map_err(|error| format!("BotguardWebView ref: {error}"))?;
    let _ = WEBVIEW.set(class);
    if !hosted::start(Box::new(WebViewHost)) {
        return Err("a token minter was already registered".into());
    }
    Ok(())
}

struct WebViewHost;

impl BotguardHost for WebViewHost {
    fn eval(&mut self, body: &str) -> Result<String, String> {
        let answer = call_string("run", Some(body))?;
        match answer.split_at_checked(1) {
            Some(("+", value)) => Ok(value.to_string()),
            Some(("-", error)) => Err(error.to_string()),
            _ => Err("BotguardWebView answered nothing".into()),
        }
    }

    fn user_agent(&mut self) -> Result<String, String> {
        call_string("userAgent", None)
    }

    fn reset(&mut self) {
        if let Err(error) = with_class(|env, class| {
            env.call_static_method(class, "reset", "()V", &[])
                .map(|_| ())
                .map_err(|error| format!("reset: {error}"))
        }) {
            log::warn!("kopuz core: BotGuard WebView: {error}");
        }
    }
}

fn call_string(method: &str, argument: Option<&str>) -> Result<String, String> {
    with_class(|env, class| {
        let answer = match argument {
            Some(argument) => {
                let argument = env
                    .new_string(argument)
                    .map_err(|error| format!("{method} argument: {error}"))?;
                env.call_static_method(
                    class,
                    method,
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&argument)],
                )
            }
            None => env.call_static_method(class, method, "()Ljava/lang/String;", &[]),
        };
        let answer = answer
            .and_then(|value| value.l())
            .map_err(|error| format!("{method}: {error}"))?;
        if answer.is_null() {
            return Err(format!("{method} answered null"));
        }
        let answer = JString::from(answer);
        env.get_string(&answer)
            .map(String::from)
            .map_err(|error| format!("{method} answer: {error}"))
    })
}

fn with_class<T>(
    call: impl FnOnce(&mut JNIEnv, &JClass) -> Result<T, String>,
) -> Result<T, String> {
    let class = WEBVIEW.get().ok_or("BotguardWebView is not installed")?;
    let ctx = ndk_context::android_context();
    // SAFETY: the pointer is the process's JavaVM, handed to ndk_context at startup.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| format!("vm: {error}"))?;
    // The minter keeps one thread for its whole life, so it stays attached.
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|error| format!("attach: {error}"))?;
    // A permanently attached thread never returns to Java, so its local references (the
    // interpreter script, every token) would pile up without a frame popped per call.
    env.with_local_frame(8, |env| {
        let result = call(env, class.as_obj().into());
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
            return Ok::<_, jni::errors::Error>(Err("BotguardWebView threw".into()));
        }
        Ok(result)
    })
    .map_err(|error| format!("local frame: {error}"))?
}
