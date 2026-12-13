//! YouTube's signature solver run in the app's WebView JavaScript sandbox, through `JsSandbox`.

use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;

use jni::JNIEnv;
use jni::objects::{GlobalRef, JClass, JString, JValue};
use server::ytmusic::decipher::JsEngine;

static SANDBOX: OnceLock<GlobalRef> = OnceLock::new();

/// Looks the class up on this Java thread, where the app's class loader can see it.
pub fn install(env: &mut JNIEnv) -> Result<(), String> {
    let class = env
        .find_class("moe/kopuz/kopuz/compose/JsSandbox")
        .map_err(|error| format!("JsSandbox: {error}"))?;
    let bootstrap = env
        .new_string(server::ytmusic::decipher::solver_bootstrap())
        .map_err(|error| format!("bootstrap: {error}"))?;
    env.call_static_method(
        &class,
        "setBootstrap",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&bootstrap)],
    )
    .map_err(|error| format!("setBootstrap: {error}"))?;
    let class = env
        .new_global_ref(class)
        .map_err(|error| format!("JsSandbox ref: {error}"))?;
    let _ = SANDBOX.set(class);
    if !server::ytmusic::decipher::set_engine(Box::new(SandboxEngine)) {
        return Err("an engine was already in use".into());
    }
    Ok(())
}

struct SandboxEngine;

impl JsEngine for SandboxEngine {
    fn run<'a>(
        &'a self,
        program: String,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || evaluate(program))
                .await
                .map_err(|error| format!("solver thread: {error}"))?
        })
    }

    fn is_persistent(&self) -> bool {
        true
    }
}

fn evaluate(program: String) -> Result<String, String> {
    let class = SANDBOX.get().ok_or("JsSandbox is not installed")?;
    let ctx = ndk_context::android_context();
    // SAFETY: the pointer is the process's JavaVM, handed to ndk_context at startup.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| format!("vm: {error}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| format!("attach: {error}"))?;
    let program = env
        .new_string(program)
        .map_err(|error| format!("program: {error}"))?;
    let class: &JClass = class.as_obj().into();
    let answer = env.call_static_method(
        class,
        "run",
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&program)],
    );
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err("JsSandbox threw".into());
    }
    let answer = answer
        .and_then(|value| value.l())
        .map_err(|error| format!("run: {error}"))?;
    if answer.is_null() {
        return Err("the sandbox could not run the solver".into());
    }
    let answer = JString::from(answer);
    env.get_string(&answer)
        .map(String::from)
        .map_err(|error| format!("answer: {error}"))
}
