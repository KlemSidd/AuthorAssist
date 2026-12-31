#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! The desktop app: a Tauri window over `aa-engine`. Every UI command goes to the engine's
//! registry; engine events are forwarded to the webview in the order the engine raised them.

#[cfg(target_os = "linux")]
mod linux_gpu;
mod nav;

use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use aa_engine::{Engine, Paths, Registry};
use tauri::ipc::{Invoke, InvokeBody};
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub use aa_engine::ipc;

/// WebKitGTK keeps the layout viewport at the content height while the window
/// grows. Give the webview the content box so the status bar stays on the frame.
///
/// Configure also fires when the window moves, and `size_allocate` can emit
/// another one. Stretching on an unchanged size keeps the webview reallocating.
#[cfg(target_os = "linux")]
fn pin_linux_webview(window: &tauri::WebviewWindow) {
    use std::cell::Cell;
    use std::rc::Rc;

    use gtk::prelude::*;

    let Ok(vbox) = window.default_vbox() else {
        return;
    };
    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    stretch_vbox(&vbox);
    let latest = Rc::new(Cell::new((0u32, 0u32)));
    let stretched = Rc::new(Cell::new((0u32, 0u32)));
    let pending = Rc::new(Cell::new(false));
    gtk_window.connect_configure_event(move |_, event| {
        let size = event.size();
        if size.0 == 0 || size.1 == 0 || latest.get() == size {
            return false;
        }
        latest.set(size);
        queue_stretch(
            vbox.clone(),
            Rc::clone(&pending),
            Rc::clone(&latest),
            Rc::clone(&stretched),
        );
        false
    });
}

#[cfg(target_os = "linux")]
fn queue_stretch(
    vbox: gtk::Box,
    pending: std::rc::Rc<std::cell::Cell<bool>>,
    latest: std::rc::Rc<std::cell::Cell<(u32, u32)>>,
    stretched: std::rc::Rc<std::cell::Cell<(u32, u32)>>,
) {
    if pending.replace(true) {
        return;
    }
    gtk::glib::idle_add_local_once(move || {
        pending.set(false);
        let size = latest.get();
        if size.0 == 0 || stretched.get() == size {
            return;
        }
        stretch_vbox(&vbox);
        stretched.set(size);
        if latest.get() != size {
            queue_stretch(vbox, pending, latest, stretched);
        }
    });
}

#[cfg(target_os = "linux")]
fn stretch_vbox(vbox: &gtk::Box) {
    use gtk::prelude::*;

    vbox.set_hexpand(true);
    vbox.set_vexpand(true);
    vbox.set_halign(gtk::Align::Fill);
    vbox.set_valign(gtk::Align::Fill);
    let width = vbox.allocated_width();
    let height = vbox.allocated_height();
    if width <= 0 || height <= 0 {
        return;
    }
    for child in vbox.children() {
        child.set_hexpand(true);
        child.set_vexpand(true);
        child.set_halign(gtk::Align::Fill);
        child.set_valign(gtk::Align::Fill);
        let current = child.allocation();
        if current.x() != 0
            || current.y() != 0
            || current.width() != width
            || current.height() != height
        {
            child.size_allocate(&gtk::Allocation::new(0, 0, width, height));
        }
    }
}

/// Wakes the event forwarder when the engine queues an event.
type Wake = Arc<(Mutex<bool>, Condvar)>;

/// The desktop host: opens links with the OS and wakes the event forwarder.
struct DesktopHost {
    wake: Wake,
}

impl aa_engine::Host for DesktopHost {
    fn open_url(&self, url: &str) -> Result<(), String> {
        nav::open_external(url)
    }

    fn wake(&self) {
        let (flag, ready) = &*self.wake;
        *flag.lock().unwrap_or_else(|e| e.into_inner()) = true;
        ready.notify_one();
    }
}

/// Emits queued engine events to the webview. One forwarder at a time, so events keep the
/// order the engine raised them in.
#[derive(Clone)]
struct Forwarder {
    engine: Engine,
    order: Arc<Mutex<()>>,
}

impl Forwarder {
    fn pump<R: Runtime>(&self, app: &AppHandle<R>) {
        let _order = self.order.lock().unwrap_or_else(|e| e.into_inner());
        for event in self.engine.events().drain() {
            let _ = app.emit(&event.name, event.payload);
        }
    }
}

/// Runs a registry command for an invoke and answers it. Events the command raised reach the
/// webview before its answer, as they did when commands emitted directly.
fn answer<R: Runtime>(
    registry: &Registry,
    forwarder: &Forwarder,
    app: &AppHandle<R>,
    invoke: Invoke<R>,
) {
    let command = invoke.message.command().to_owned();
    let args = match invoke.message.payload() {
        InvokeBody::Json(value) => value.clone(),
        InvokeBody::Raw(_) => serde_json::Value::Null,
    };
    let result = registry.invoke(&forwarder.engine, &command, args);
    forwarder.pump(app);
    match result {
        Ok(value) => invoke.resolver.resolve(value),
        Err(err) => invoke.resolver.reject(err),
    }
}

/// The engine for the running app: Tauri's folders for this build's identifier, Tauri's tokio
/// runtime, and the desktop host.
fn desktop_engine<R: Runtime>(app: &AppHandle<R>, wake: Wake) -> Engine {
    let resolver = app.path();
    let paths = match (
        resolver.app_config_dir(),
        resolver.app_data_dir(),
        resolver.app_local_data_dir(),
        resolver.app_log_dir(),
    ) {
        (Ok(config), Ok(data), Ok(local_data), Ok(log)) => {
            Paths::new(config, data, local_data, log)
        }
        _ => Paths::desktop(aa_engine::APP_ID),
    };
    let runtime = match tauri::async_runtime::handle() {
        tauri::async_runtime::RuntimeHandle::Tokio(handle) => aa_engine::Runtime::Handle(handle),
    };
    Engine::new(paths, DesktopHost { wake }, runtime).unwrap_or_else(|err| {
        eprintln!("AuthorAssist could not start its engine: {err}");
        std::process::exit(1);
    })
}

/// Wires a Tauri builder to an engine: setup builds the engine with `make_engine`, starts its
/// event forwarder, then runs `after_setup` (the config windows exist by then); every invoke
/// goes to the registry; closing the writing window runs the engine's teardown.
fn with_engine<R, F, G>(
    builder: tauri::Builder<R>,
    make_engine: F,
    after_setup: G,
) -> tauri::Builder<R>
where
    R: Runtime,
    F: FnOnce(&AppHandle<R>, Wake) -> Engine + Send + 'static,
    G: FnOnce(&tauri::App<R>) + Send + 'static,
{
    let registry = Arc::new(aa_engine::registry());
    let slot: Arc<OnceLock<Forwarder>> = Arc::new(OnceLock::new());
    let setup_slot = Arc::clone(&slot);
    let close_slot = Arc::clone(&slot);
    builder
        .setup(move |app| {
            let wake: Wake = Arc::new((Mutex::new(false), Condvar::new()));
            let engine = make_engine(app.handle(), Arc::clone(&wake));
            let forwarder = Forwarder {
                engine: engine.clone(),
                order: Arc::new(Mutex::new(())),
            };
            let _ = setup_slot.set(forwarder.clone());
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("aa-events".into())
                .spawn(move || loop {
                    {
                        let (flag, ready) = &*wake;
                        let guard = flag.lock().unwrap_or_else(|e| e.into_inner());
                        let (mut guard, _) = ready
                            .wait_timeout_while(guard, Duration::from_millis(500), |woken| !*woken)
                            .unwrap_or_else(|e| e.into_inner());
                        *guard = false;
                    }
                    forwarder.pump(&handle);
                })?;
            aa_engine::start(&engine);
            after_setup(app);
            Ok(())
        })
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                // Child Settings / Diagnostics / Sync windows must not drop
                // universe locks. Only the writing window teardown does.
                if window.label() != "main" {
                    return;
                }
                let app = window.app_handle();
                for label in [
                    "settings",
                    "diagnostics",
                    "sync-config",
                    "export",
                    "import",
                    "work-settings",
                ] {
                    if let Some(child) = app.get_webview_window(label) {
                        let _ = child.destroy();
                    }
                }
                if let Some(forwarder) = close_slot.get() {
                    aa_engine::window_closed(&forwarder.engine);
                }
            }
        })
        .invoke_handler(move |invoke| {
            let Some(spec) = registry.get(invoke.message.command()) else {
                return false;
            };
            let Some(forwarder) = slot.get().cloned() else {
                invoke.resolver.reject(aa_engine::InvokeError {
                    code: "starting".into(),
                    message: "AuthorAssist is still starting.".into(),
                });
                return true;
            };
            let app = invoke.message.webview().app_handle().clone();
            if spec.background {
                // Slow commands (Sync, backups, sign-in, imports, model calls) never run on
                // the UI thread.
                let registry = Arc::clone(&registry);
                tauri::async_runtime::spawn_blocking(move || {
                    answer(&registry, &forwarder, &app, invoke);
                });
            } else {
                answer(&registry, &forwarder, &app, invoke);
            }
            true
        })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before any thread exists: the env var must be set while the process is
    // still single-threaded, and WebKit reads it when the first view starts.
    #[cfg(target_os = "linux")]
    linux_gpu::apply_webkit_workaround();
    aa_engine::block_stop_signals();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(crate::nav::plugin());
    with_engine(builder, desktop_engine, |_app| {
        #[cfg(target_os = "linux")]
        if let Some(window) = _app.get_webview_window("main") {
            pin_linux_webview(&window);
        }
    })
    .run(app_context())
    .unwrap_or_else(|err| {
        eprintln!("error while running AuthorAssist: {err}");
        std::process::exit(1);
    });
}

pub fn run_shutdown_probe() {
    aa_engine::run_shutdown_probe();
}

/// The generated context with this build's identifier (`aa_engine::APP_ID`).
///
/// Tauri derives every app folder from the identifier: config, data, the
/// webview's storage, cache, and logs. A debug build therefore never opens the
/// universes, settings, or keys of the installed app on the same machine, and
/// its window title says it is a dev build.
fn app_context() -> tauri::Context<tauri::Wry> {
    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    if config.identifier != aa_engine::APP_ID {
        config.identifier = aa_engine::APP_ID.to_string();
        for window in &mut config.app.windows {
            window.title = format!("{} (dev)", window.title);
        }
    }
    context
}

// `App::run_iteration`, which starts the mock app, is desktop-only.
#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod adapter_tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{json, Value};
    use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
    use tauri::webview::InvokeRequest;
    use tauri::{Listener, WebviewWindowBuilder};

    use super::*;

    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn invoke<W: AsRef<tauri::Webview<tauri::test::MockRuntime>>>(
        webview: &W,
        cmd: &str,
        body: Value,
    ) -> Result<Value, Value> {
        get_ipc_response(
            webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                // The app's own origin (Windows and Android serve it over http).
                url: if cfg!(any(windows, target_os = "android")) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }

    /// Invokes from the webview reach the engine registry on both the UI-thread and the
    /// background path, errors keep their `{code, message}` shape, and events a command raised
    /// arrive before its answer.
    #[test]
    fn invokes_reach_the_engine_and_events_come_first() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let scratch = Scratch(
            std::env::temp_dir().join(format!("aa-desktop-adapter-{}-{nanos}", std::process::id())),
        );
        let root = scratch.0.clone();
        let mut app = with_engine(
            mock_builder(),
            move |_, wake| {
                Engine::new(
                    Paths::new(
                        root.join("config"),
                        root.join("data"),
                        root.join("local"),
                        root.join("logs"),
                    ),
                    DesktopHost { wake },
                    aa_engine::Runtime::Own,
                )
                .unwrap()
            },
            |_| {},
        )
        .build(mock_context(noop_assets()))
        .unwrap();
        // Setup runs when the event loop starts; one iteration starts it.
        #[allow(deprecated)]
        app.run_iteration(|_, _| {});
        let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();

        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = Arc::clone(&seen);
        app.listen_any("run:kind", move |event| {
            sink.lock().unwrap().push(event.payload().to_owned());
        });

        // UI-thread command.
        let flags = invoke(&webview, "settings_flags_get", json!({})).unwrap();
        assert_eq!(flags["jobsEnabled"], true, "{flags}");

        // Error shape.
        let err = invoke(&webview, "universe_current", json!({})).unwrap_err();
        assert_eq!(err["code"], "no-universe-open", "{err}");
        assert!(err["message"].is_string());

        // Background command.
        let created = invoke(&webview, "universe_create", json!({"name": "Ember Sea"})).unwrap();
        assert!(created["universe"]["id"].is_string(), "{created}");
        let recents = invoke(&webview, "universe_list_recents", json!({})).unwrap();
        assert_eq!(recents.as_array().map(Vec::len), Some(1), "{recents}");

        // Sync with no remote commits locally. It claimed and released the run lock: both
        // events are delivered before the answer.
        invoke(
            &webview,
            "sync_set_identity",
            json!({"name": "Test Writer", "email": "writer@example.invalid"}),
        )
        .unwrap();
        let synced = invoke(&webview, "sync_run", json!({"mode": "sync"})).unwrap();
        assert_eq!(synced["pushed"], false, "{synced}");
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["\"sync\"".to_string(), "\"idle\"".to_string()]
        );

        // Unknown commands are not handled by the engine.
        assert!(invoke(&webview, "no_such_command", json!({})).is_err());
        let _ = invoke(&webview, "universe_close", json!({}));
    }
}
