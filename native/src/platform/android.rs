//! JNI entry point called by `AudioBootstrap.nativeInit` before Flutter
//! starts (ADR-0001, D9). It must stay cheap: it runs on the UI thread.

use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use jni_sys::{jclass, jint, jobject, JNIEnv, JavaVM, JNI_OK};

use super::{mixer_rate_from, FALLBACK_MIXER_RATE};

static INIT: Mutex<()> = Mutex::new(());
static CONTEXT_READY: AtomicBool = AtomicBool::new(false);
static MIXER_RATE: AtomicU32 = AtomicU32::new(FALLBACK_MIXER_RATE);

/// Whether cpal can use the Android context. Without it, cpal's AAudio
/// host panics, so audio output must not be touched.
pub fn context_ready() -> bool {
    CONTEXT_READY.load(Ordering::Acquire)
}

/// The rate of the system mixer, where AAudio does not resample.
pub fn mixer_rate() -> u32 {
    MIXER_RATE.load(Ordering::Relaxed)
}

/// `AudioBootstrap.nativeInit(context: Context, mixerRate: Int)`.
///
/// Called from `Application.onCreate`, once per process. The context is
/// stored only once (ndk-context refuses a second one), and a failed
/// attempt can be retried; the mixer rate is refreshed every time.
///
/// # Safety
/// Called by the JVM with a valid `env` and a live `context` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_org_listentomenow_listen_1to_1me_1now_AudioBootstrap_nativeInit(
    env: *mut JNIEnv,
    _class: jclass,
    context: jobject,
    mixer_rate: jint,
) {
    MIXER_RATE.store(mixer_rate_from(mixer_rate), Ordering::Relaxed);
    let _once = INIT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // SAFETY: the JVM passes a valid env and context for this call.
    if !context_ready() && unsafe { store_context(env, context) } {
        CONTEXT_READY.store(true, Ordering::Release);
    }
}

/// `AudioBootstrap.nativeBecomingNoisy()`: audio is about to move to the
/// loudspeaker (headphones unplugged, Bluetooth lost). Pause, as every
/// Android player does, rather than play out loud.
///
/// # Safety
/// Called by the JVM; the arguments are not used.
#[no_mangle]
pub unsafe extern "system" fn Java_org_listentomenow_listen_1to_1me_1now_AudioBootstrap_nativeBecomingNoisy(
    _env: *mut JNIEnv,
    _class: jclass,
) {
    crate::api::player::pause_if_running();
}

/// Hands the JavaVM and a global ref to `context` to ndk-context. The
/// global ref is never released: the application context lives as long
/// as the process.
unsafe fn store_context(env: *mut JNIEnv, context: jobject) -> bool {
    if env.is_null() || context.is_null() {
        return false;
    }
    // SAFETY: `env` is the JNIEnv of the current thread, given by the JVM.
    let functions = unsafe { &**env };
    let mut vm: *mut JavaVM = ptr::null_mut();
    if unsafe { (functions.v1_1.GetJavaVM)(env, &mut vm) } != JNI_OK || vm.is_null() {
        return false;
    }
    let global = unsafe { (functions.v1_1.NewGlobalRef)(env, context) };
    if global.is_null() {
        return false;
    }
    // SAFETY: called until it succeeds once (guarded by `INIT`), with a valid VM and a
    // global ref that outlives every use.
    unsafe { ndk_context::initialize_android_context(vm.cast(), global.cast()) };
    true
}
