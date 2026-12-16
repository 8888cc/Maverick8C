use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct BridgeState {
    bridge: usize,
    pending_export: Option<Vec<u8>>,
    import_result: Option<Result<(Vec<u8>, String), String>>,
    export_result: Option<Result<String, String>>,
}

fn state() -> &'static Mutex<BridgeState> {
    static STATE: OnceLock<Mutex<BridgeState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BridgeState::default()))
}

#[cfg(target_os = "android")]
use miniquad::native::android::{self, ndk_sys, ndk_utils};

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_maverick_saf_SafBridge_nativeInit(
    _env: *mut ndk_sys::JNIEnv,
    _class: ndk_sys::jclass,
) {
    let env = android::attach_jni_env();
    let instance = ndk_utils::new_object!(env, "maverick/saf/SafBridge", "()V");
    if instance.is_null() { return; }
    let global = ndk_utils::new_global_ref!(env, instance);
    state().lock().unwrap().bridge = global as usize;
}

#[cfg(target_os = "android")]
pub fn open_document() -> bool {
    let bridge = state().lock().unwrap().bridge as ndk_sys::jobject;
    if bridge.is_null() { return false; }
    unsafe {
        let env = android::attach_jni_env();
        ndk_utils::call_bool_method!(env, bridge, "openDocument", "()Z") != 0
    }
}

#[cfg(not(target_os = "android"))]
pub fn open_document() -> bool { false }

#[cfg(target_os = "android")]
pub fn copy_to_clipboard(value: &str) -> bool {
    use std::ffi::CString;
    let Ok(value) = CString::new(value) else { return false; };
    let bridge = state().lock().unwrap().bridge as ndk_sys::jobject;
    if bridge.is_null() { return false; }
    unsafe {
        let env = android::attach_jni_env();
        let jvalue = (**env).NewStringUTF.unwrap()(env, value.as_ptr());
        if jvalue.is_null() { return false; }
        ndk_utils::call_bool_method!(
            env, bridge, "copyToClipboard", "(Ljava/lang/String;)Z", jvalue
        ) != 0
    }
}

#[cfg(not(target_os = "android"))]
pub fn copy_to_clipboard(_value: &str) -> bool { false }

#[cfg(target_os = "android")]
pub fn create_document(bytes: Vec<u8>, file_name: &str, mime_type: &str) -> bool {
    use std::ffi::CString;
    let bridge = {
        let mut data = state().lock().unwrap();
        data.pending_export = Some(bytes);
        data.bridge as ndk_sys::jobject
    };
    if bridge.is_null() { state().lock().unwrap().pending_export = None; return false; }

    let Ok(name) = CString::new(file_name) else { return false; };
    let Ok(mime) = CString::new(mime_type) else { return false; };
    unsafe {
        let env = android::attach_jni_env();
        let new_string = (**env).NewStringUTF.unwrap();
        let jname = new_string(env, name.as_ptr());
        let jmime = new_string(env, mime.as_ptr());
        let started = ndk_utils::call_bool_method!(
            env, bridge, "createDocument",
            "(Ljava/lang/String;Ljava/lang/String;)Z", jname, jmime
        ) != 0;
        if !started { state().lock().unwrap().pending_export = None; }
        started
    }
}

#[cfg(not(target_os = "android"))]
pub fn create_document(_bytes: Vec<u8>, _file_name: &str, _mime_type: &str) -> bool { false }

pub fn take_import_result() -> Option<Result<(Vec<u8>, String), String>> {
    state().lock().unwrap().import_result.take()
}

pub fn take_export_result() -> Option<Result<String, String>> {
    state().lock().unwrap().export_result.take()
}

#[cfg(target_os = "android")]
unsafe fn read_java_string(env: *mut ndk_sys::JNIEnv, value: ndk_sys::jstring) -> Option<String> {
    if value.is_null() { return None; }
    let get = (**env).GetStringUTFChars.unwrap();
    let release = (**env).ReleaseStringUTFChars.unwrap();
    let chars = get(env, value, std::ptr::null_mut());
    if chars.is_null() { return None; }
    let result = std::ffi::CStr::from_ptr(chars).to_string_lossy().into_owned();
    release(env, value, chars);
    Some(result)
}

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_maverick_saf_SafBridge_nativeOnImportResult(
    env: *mut ndk_sys::JNIEnv,
    _class: ndk_sys::jclass,
    content: ndk_sys::jbyteArray,
    display_name: ndk_sys::jstring,
    _mime_type: ndk_sys::jstring,
    error: ndk_sys::jstring,
) {
    let error = read_java_string(env, error);
    let name = read_java_string(env, display_name).unwrap_or_else(|| "model.obj".to_string());
    let result = if let Some(error) = error {
        Err(error)
    } else if content.is_null() {
        Err("Android returned an empty document.".to_string())
    } else {
        let length = (**env).GetArrayLength.unwrap()(env, content);
        if length < 0 || length as usize > 128 * 1024 * 1024 {
            Err("Document exceeds the 128 MiB import limit.".to_string())
        } else {
            let mut bytes = vec![0u8; length as usize];
            (**env).GetByteArrayRegion.unwrap()(
                env, content, 0, length, bytes.as_mut_ptr() as *mut ndk_sys::jbyte
            );
            Ok((bytes, name))
        }
    };
    state().lock().unwrap().import_result = Some(result);
}

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_maverick_saf_SafBridge_nativeOnExportResult(
    env: *mut ndk_sys::JNIEnv,
    _class: ndk_sys::jclass,
    display_name: ndk_sys::jstring,
    error: ndk_sys::jstring,
) {
    let name = read_java_string(env, display_name).unwrap_or_else(|| "document".to_string());
    let error = read_java_string(env, error);
    let mut data = state().lock().unwrap();
    data.pending_export = None;
    data.export_result = Some(match error {
        Some(error) => Err(error),
        None => Ok(name),
    });
}

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_maverick_saf_SafBridge_nativeGetPendingExportBytes(
    env: *mut ndk_sys::JNIEnv,
    _class: ndk_sys::jclass,
) -> ndk_sys::jbyteArray {
    let bytes = state().lock().unwrap().pending_export.clone();
    let Some(bytes) = bytes else { return std::ptr::null_mut(); };
    if bytes.len() > 128 * 1024 * 1024 { return std::ptr::null_mut(); }
    let array = (**env).NewByteArray.unwrap()(env, bytes.len() as ndk_sys::jsize);
    if array.is_null() { return std::ptr::null_mut(); }
    (**env).SetByteArrayRegion.unwrap()(
        env, array, 0, bytes.len() as ndk_sys::jsize,
        bytes.as_ptr() as *const ndk_sys::jbyte
    );
    array
}
