//! Android side of the background watcher (`bg_activity`): drives
//! `com.phantomptr.ps4upload.TransferService`, the foreground service that keeps the process
//! (and with it the in-process engine) alive while a transfer runs with the app in the
//! background. The Kotlin class is `scripts/release/android/TransferService.kt`, put into
//! `gen/android` by `scripts/release/android-postinit-patch.sh`.
//!
//! Every call is best-effort: a failure is logged and the transfer carries on without the
//! service, as it did before it existed.

use jni::objects::{JClass, JObject, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env};
use std::sync::OnceLock;

use crate::android_jni::{app_class, app_context, with_env};

const SERVICE_CLASS: &str = "com.phantomptr.ps4upload.TransferService";

/// The service class, looked up once through the app's class loader.
static CLASS: OnceLock<Global<JClass<'static>>> = OnceLock::new();

fn with_service(
    what: &str,
    f: impl FnOnce(&mut Env, &JClass, &JObject) -> jni::errors::Result<()>,
) {
    let result = with_env(|env| {
        let context = app_context(env)?;
        let class = match CLASS.get() {
            Some(g) => g,
            None => {
                let class = app_class(env, &context, SERVICE_CLASS)?;
                let g = env
                    .new_global_ref(class)
                    .map_err(|e| format!("global ref: {e}"))?;
                CLASS.get_or_init(|| g)
            }
        };
        f(env, class, &context).map_err(|e| e.to_string())
    });
    if let Err(e) = result {
        eprintln!("[bg] TransferService.{what}: {e}");
    }
}

/// Start the foreground service with its first progress line. `percent` < 0 = indeterminate.
pub fn start(title: &str, text: &str, percent: i32, channel: &str) {
    with_service("start", |env, class, ctx| {
        let (t, x, c) = (
            env.new_string(title)?,
            env.new_string(text)?,
            env.new_string(channel)?,
        );
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V"),
            &[
                JValue::Object(ctx),
                JValue::Object(&t),
                JValue::Object(&x),
                JValue::Int(percent),
                JValue::Object(&c),
            ],
        )?;
        Ok(())
    });
}

/// Refresh the ongoing progress notification.
pub fn update(title: &str, text: &str, percent: i32) {
    with_service("update", |env, class, ctx| {
        let (t, x) = (env.new_string(title)?, env.new_string(text)?);
        env.call_static_method(
            class,
            jni_str!("update"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;I)V"),
            &[
                JValue::Object(ctx),
                JValue::Object(&t),
                JValue::Object(&x),
                JValue::Int(percent),
            ],
        )?;
        Ok(())
    });
}

/// Stop the service and remove its progress notification.
pub fn stop() {
    with_service("stop", |env, class, ctx| {
        env.call_static_method(
            class,
            jni_str!("stop"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(ctx)],
        )?;
        Ok(())
    });
}
