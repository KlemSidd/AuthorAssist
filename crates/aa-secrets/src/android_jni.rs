//! JNI bridge to `io.authorassist.desktop.SecretStore` (Android Keystore).

use jni::objects::{JObject, JString, JValue};
use jni::{jni_sig, jni_str, JavaVM};

use super::{Error, Result};

/// `attach_current_thread` turns a pending Java exception into `jni::Error`.
/// This wrapper lets the closure return either that or our own `Error`.
struct AttachFail(String);

impl From<jni::errors::Error> for AttachFail {
    fn from(err: jni::errors::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<Error> for AttachFail {
    fn from(err: Error) -> Self {
        Self(err.to_string())
    }
}

fn platform(err: impl ToString) -> Error {
    Error::Platform(err.to_string())
}

fn with_jni<T>(f: impl FnOnce(&mut jni::Env, &JObject) -> Result<T>) -> Result<T> {
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let context_ptr = ctx.context();
    if vm_ptr.is_null() || context_ptr.is_null() {
        return Err(Error::Platform("Android context is not ready".into()));
    }
    // SAFETY: Tauri installs one JavaVM for the process before Rust commands
    // run. `from_raw` records that pointer once and returns it after that.
    #[allow(unsafe_code)]
    let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) };
    vm.attach_current_thread(|env| -> std::result::Result<T, AttachFail> {
        // SAFETY: Tauri's Context is a process-lifetime global ref. `JObject`
        // does not delete its referent on drop, so this does not release it.
        #[allow(unsafe_code)]
        let activity = unsafe { JObject::from_raw(env, context_ptr.cast()) };
        f(env, &activity).map_err(AttachFail::from)
    })
    .map_err(|err| Error::Platform(err.0))
}

pub fn put(slot: &str, blob: &str) -> Result<()> {
    with_jni(|env, activity| {
        let jslot = JString::from_str(env, slot).map_err(platform)?;
        let jblob = JString::from_str(env, blob).map_err(platform)?;
        env.call_static_method(
            jni_str!("io/authorassist/desktop/SecretStore"),
            jni_str!("put"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::from(activity),
                JValue::from(&jslot),
                JValue::from(&jblob),
            ],
        )
        .map_err(platform)?;
        Ok(())
    })
}

pub fn get(slot: &str) -> Result<Option<String>> {
    with_jni(|env, activity| {
        let jslot = JString::from_str(env, slot).map_err(platform)?;
        let value = env
            .call_static_method(
                jni_str!("io/authorassist/desktop/SecretStore"),
                jni_str!("get"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
                &[JValue::from(activity), JValue::from(&jslot)],
            )
            .map_err(platform)?;
        let obj = value.l().map_err(platform)?;
        if obj.is_null() {
            return Ok(None);
        }
        let js = JString::cast_local(env, obj).map_err(platform)?;
        let rust = js.try_to_string(env).map_err(platform)?;
        if rust.is_empty() {
            Ok(None)
        } else {
            Ok(Some(rust))
        }
    })
}

pub fn delete(slot: &str) -> Result<()> {
    with_jni(|env, activity| {
        let jslot = JString::from_str(env, slot).map_err(platform)?;
        env.call_static_method(
            jni_str!("io/authorassist/desktop/SecretStore"),
            jni_str!("delete"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::from(activity), JValue::from(&jslot)],
        )
        .map_err(platform)?;
        Ok(())
    })
}
