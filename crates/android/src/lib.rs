mod engine;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::sys::{jboolean, jlong};
use jni::{JNIEnv, JavaVM};
use tokio::runtime::Runtime;

use crate::engine::AndroidEngine;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
static ENGINE: OnceLock<Arc<AndroidEngine>> = OnceLock::new();
static JVM: OnceLock<JavaVM> = OnceLock::new();
static BRIDGE_CLASS: OnceLock<GlobalRef> = OnceLock::new();

fn call_kotlin_event(event: &str, payload_json: &str) {
    let Some(vm) = JVM.get() else { return };
    let Some(cls_ref) = BRIDGE_CLASS.get() else { return };
    if let Ok(mut env) = vm.attach_current_thread() {
        if let (Ok(j_ev), Ok(j_pl)) = (env.new_string(event), env.new_string(payload_json)) {
            let cls: &JClass = cls_ref.as_obj().into();
            let _ = env.call_static_method(
                cls,
                "onNativeEvent",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&j_ev), JValue::Object(&j_pl)],
            );
            if matches!(env.exception_check(), Ok(true)) {
                let _ = env.exception_clear();
            }
        }
    }
}

fn call_kotlin_response(req_id: i64, ok: bool, payload_json: &str) {
    let Some(vm) = JVM.get() else { return };
    let Some(cls_ref) = BRIDGE_CLASS.get() else { return };
    if let Ok(mut env) = vm.attach_current_thread() {
        if let Ok(j_pl) = env.new_string(payload_json) {
            let cls: &JClass = cls_ref.as_obj().into();
            let _ = env.call_static_method(
                cls,
                "onNativeResponse",
                "(JZLjava/lang/String;)V",
                &[
                    JValue::Long(req_id),
                    JValue::Bool(if ok { 1 } else { 0 }),
                    JValue::Object(&j_pl),
                ],
            );
            if matches!(env.exception_check(), Ok(true)) {
                let _ = env.exception_clear();
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
) -> jboolean {
    let dir_str: String = match env.get_string(&data_dir) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };

    if JVM.get().is_none() {
        if let Ok(vm) = env.get_java_vm() {
            let _ = JVM.set(vm);
        }
    }
    if BRIDGE_CLASS.get().is_none() {
        // Always look up the genuine jclass explicitly so static JNI calls never receive an instance.
        if let Ok(real_cls) = env.find_class("com/nextsam/app/RustBridge") {
            if let Ok(gref) = env.new_global_ref(real_cls) {
                let _ = BRIDGE_CLASS.set(gref);
            }
        }
        if matches!(env.exception_check(), Ok(true)) {
            let _ = env.exception_clear();
        }
    }

    let rt = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .expect("Failed to start Tokio runtime")
    });

    let _ = ENGINE.get_or_init(|| {
        let sink = Arc::new(|event: &str, payload: serde_json::Value| {
            let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
            call_kotlin_event(event, &json);
        });
        AndroidEngine::new(rt.handle().clone(), PathBuf::from(dir_str), sink)
    });

    1
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeRpc(
    mut env: JNIEnv,
    _class: JClass,
    req_id: jlong,
    method: JString,
    params_json: JString,
) {
    let method_str: String = match env.get_string(&method) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    let params_str: String = match env.get_string(&params_json) {
        Ok(s) => s.into(),
        Err(_) => "{}".into(),
    };

    let Some(rt) = RUNTIME.get() else {
        call_kotlin_response(req_id, false, "\"Runtime Rust não inicializado.\"");
        return;
    };
    let Some(engine) = ENGINE.get() else {
        call_kotlin_response(req_id, false, "\"Engine Rust não inicializada.\"");
        return;
    };

    let eng = Arc::clone(engine);
    rt.spawn(async move {
        let params: serde_json::Value =
            serde_json::from_str(&params_str).unwrap_or(serde_json::Value::Object(Default::default()));
        match eng.handle_rpc(&method_str, params).await {
            Ok(data) => {
                let json = serde_json::to_string(&data).unwrap_or_else(|_| "{}".into());
                call_kotlin_response(req_id, true, &json);
            }
            Err(err) => {
                let json = serde_json::to_string(&err).unwrap_or_else(|_| "\"Erro\"".into());
                call_kotlin_response(req_id, false, &json);
            }
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeStopAll(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Some(eng) = ENGINE.get() {
        eng.stop_all_farms();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeSetPaused(
    _env: JNIEnv,
    _class: JClass,
    paused: jboolean,
) {
    if let Some(eng) = ENGINE.get() {
        eng.set_farm_paused(paused != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeOnNetworkChanged(
    mut env: JNIEnv,
    _class: JClass,
    transport: JString,
    has_internet: jboolean,
    net_handle: jlong,
) {
    let t_str: String = env
        .get_string(&transport)
        .map(|s| s.into())
        .unwrap_or_else(|_| "Online".into());
    let online = has_internet != 0;
    let handle = net_handle as i64;
    if let (Some(rt), Some(eng)) = (RUNTIME.get(), ENGINE.get()) {
        let eng = Arc::clone(eng);
        rt.spawn(async move {
            eng.on_network_changed(&t_str, online, handle);
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nextsam_app_RustBridge_nativeRestoreIfNeeded(
    mut env: JNIEnv,
    _class: JClass,
    session_json: JString,
) {
    let s_str: String = match env.get_string(&session_json) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    if let (Some(rt), Some(eng)) = (RUNTIME.get(), ENGINE.get()) {
        let eng = Arc::clone(eng);
        rt.spawn(async move {
            eng.restore_farm_if_needed(&s_str).await;
        });
    }
}
