//! The JavaVM and Application context every Android JNI caller in this crate shares
//! (`android_bg` now). `JNI_OnLoad` may be defined once per library, so it lives here rather
//! than with any one caller.

use jni::objects::{JClass, JObject, JValue};
use jni::{jni_sig, jni_str, Env, JavaVM};
use std::ffi::c_void;
use std::sync::OnceLock;

/// JavaVM captured at native-library load.
///
/// Tauri 2's Android backend (a Kotlin WryActivity that `loadLibrary`s
/// this `.so`) does NOT initialize the `ndk_context` crate's global —
/// tao carries its own internal glue and never calls
/// `ndk_context::initialize_android_context`. So the old
/// `ndk_context::android_context()` here always hit an uninitialized
/// global and aborted the whole app on first use ("android context was
/// not initialized"). We capture the VM ourselves in `JNI_OnLoad`
/// instead — the runtime calls it once when the library loads, before
/// any Tauri command can run, and neither wry nor tao defines it.
static JVM: OnceLock<JavaVM> = OnceLock::new();

/// Android runtime entry point, invoked on `System.loadLibrary`.
#[no_mangle]
pub extern "system" fn JNI_OnLoad(
    vm: *mut jni::sys::JavaVM,
    _reserved: *mut c_void,
) -> jni::sys::jint {
    if !vm.is_null() {
        // SAFETY: the runtime's own JavaVM, valid for as long as the process.
        let _ = JVM.set(unsafe { JavaVM::from_raw(vm) });
    }
    jni::sys::JNI_VERSION_1_6
}

fn vm() -> Result<&'static JavaVM, String> {
    JVM.get()
        .ok_or_else(|| "Android JavaVM unavailable (JNI_OnLoad not run)".to_string())
}

/// Runs `f` with this thread attached to the JavaVM (it stays attached until it ends). A pending
/// exception never outlives it: the next Java call on the thread would abort.
pub(crate) fn with_env<T>(f: impl FnOnce(&mut Env) -> Result<T, String>) -> Result<T, String> {
    let mut out = None;
    vm()?
        .attach_current_thread(|env| -> jni::errors::Result<()> {
            out = Some(f(env));
            if env.exception_check() {
                env.exception_describe();
                env.exception_clear();
            }
            Ok(())
        })
        .map_err(|e| format!("attach: {e}"))?;
    out.unwrap_or_else(|| Err("attach: nothing ran".into()))
}

/// [`with_env`] for the UI thread inside Tauri's `jni_handle().exec`, with the activity Tauri gives
/// there. Tauri has its own, older `jni`, whose types are not ours: only the raw reference crosses.
///
/// # Safety
/// `activity` is a live local reference of the calling thread (or null) for the whole call.
pub(crate) unsafe fn with_activity(
    activity: *mut c_void,
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<()>,
) -> Result<(), String> {
    with_env(|env| {
        // SAFETY: the caller's promise; a `JObject` does not delete its reference when dropped.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        f(env, &activity).map_err(|e| e.to_string())
    })
}

/// The app's Application context — a `Context` we can use for
/// `getSystemService` and `startActivity(FLAG_ACTIVITY_NEW_TASK)`.
/// Fetched via `ActivityThread.currentApplication()` so we don't need a
/// captured Activity (or the unavailable `ndk_context`).
pub(crate) fn app_context<'local>(env: &mut Env<'local>) -> Result<JObject<'local>, String> {
    let app = env
        .call_static_method(
            jni_str!("android/app/ActivityThread"),
            jni_str!("currentApplication"),
            jni_sig!("()Landroid/app/Application;"),
            &[],
        )
        .map_err(|e| format!("currentApplication: {e}"))?
        .l()
        .map_err(|e| format!("application obj: {e}"))?;
    if app.is_null() {
        return Err("currentApplication() returned null".into());
    }
    Ok(app)
}

/// One of the app's own classes (`com.phantomptr.ps4upload.…`). `FindClass` on a thread Rust
/// attached searches the system class loader, which does not have them; the context's loader
/// does. `name` is dotted (`com.example.Foo`).
pub(crate) fn app_class<'local>(
    env: &mut Env<'local>,
    context: &JObject,
    name: &str,
) -> Result<JClass<'local>, String> {
    let loader = env
        .call_method(
            context,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )
        .map_err(|e| format!("getClassLoader: {e}"))?
        .l()
        .map_err(|e| format!("loader obj: {e}"))?;
    let jname = env
        .new_string(name)
        .map_err(|e| format!("class name: {e}"))?;
    let class = env
        .call_method(
            &loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&jname)],
        )
        .map_err(|e| format!("loadClass {name}: {e}"))?
        .l()
        .map_err(|e| format!("class obj: {e}"))?;
    env.cast_local::<JClass>(class)
        .map_err(|e| format!("class {name}: {e}"))
}
