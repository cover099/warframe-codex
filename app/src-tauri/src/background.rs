//! Running in the background: the tray icon, start on login, and the overlay key.
//!
//! On Linux the overlay key is registered through the desktop's global-shortcuts portal (KDE asks
//! once to confirm it and lists it under System Settings → Shortcuts), and start on login is an
//! XDG autostart file. On Windows the key is a system hotkey (the global-shortcut plugin) and start
//! on login is the per-user `Run` registry entry; there Settings rebinds the key to one of a few
//! presets and the choice is saved with the other preferences. Either way the key is a desktop
//! shortcut only:
//! nothing is sent to or read from the game. `tennoscope-local --toggle` does the same thing, for
//! binding by hand.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{
    AppHandle,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::overlay_window::{show_main_window, toggle_main_overlay};

#[cfg(target_os = "linux")]
const APP_ID: &str = "local.tennoscope-local";
#[cfg(target_os = "linux")]
const SHORTCUT_ID: &str = "toggle-overlay";
#[cfg(target_os = "linux")]
const PREFERRED_KEY: &str = "ALT+O";

#[derive(Clone, Debug, Default, Serialize)]
pub struct OverlayStatus {
    /// The key as the desktop describes it, once bound.
    shortcut: Option<String>,
    /// Why the key could not be set up, if it could not.
    problem: Option<String>,
    autostart: bool,
    /// How to change the key on this system, as a sentence for Settings.
    rebind_hint: &'static str,
    /// Whether Settings may rebind the key itself (`set_overlay_hotkey`). Only on Windows: on
    /// Linux the desktop's shortcut settings own the key.
    can_rebind: bool,
    /// The keys `set_overlay_hotkey` accepts, empty where the app cannot rebind.
    hotkey_options: &'static [&'static str],
}

static STATUS: Mutex<OverlayStatus> = Mutex::new(OverlayStatus {
    shortcut: None,
    problem: None,
    autostart: false,
    rebind_hint: "",
    can_rebind: false,
    hotkey_options: &[],
});

#[cfg(target_os = "linux")]
const REBIND_HINT: &str =
    "Change the key in System Settings → Keyboard → Shortcuts → TennoScope Local.";
#[cfg(windows)]
const REBIND_HINT: &str = "Pick another key below if another app uses this one.";
#[cfg(not(any(target_os = "linux", windows)))]
const REBIND_HINT: &str = "";

const CAN_REBIND: bool = cfg!(windows);
#[cfg(windows)]
const HOTKEY_OPTIONS: &[&str] = crate::preferences::WINDOWS_HOTKEY_OPTIONS;
#[cfg(not(windows))]
const HOTKEY_OPTIONS: &[&str] = &[];

// ---------- start on login ----------

#[cfg(target_os = "linux")]
fn autostart_file() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("autostart").join(format!("{APP_ID}.desktop")))
}

#[cfg(target_os = "linux")]
fn autostart_enabled() -> bool {
    autostart_file().is_some_and(|path| path.exists())
}

#[cfg(target_os = "linux")]
fn set_autostart_file(on: bool) -> Result<(), String> {
    use std::fs;
    let path = autostart_file().ok_or("no home folder")?;
    if on {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        fs::write(
            &path,
            format!(
                "[Desktop Entry]\nType=Application\nName=TennoScope Local\nExec={} --background\nIcon=tennoscope-local\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            ),
        )
        .map_err(|error| error.to_string())
    } else if path.exists() {
        fs::remove_file(&path).map_err(|error| error.to_string())
    } else {
        Ok(())
    }
}

/// The per-user `Run` key: what Task Manager's Startup tab lists and switches.
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "TennoScope Local";

/// `reg.exe`, without the console window it would otherwise flash up.
#[cfg(windows)]
fn reg(args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
}

#[cfg(windows)]
fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE]).is_ok_and(|status| status.success())
}

#[cfg(windows)]
fn set_autostart_file(on: bool) -> Result<(), String> {
    let result = if on {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let command = format!("\"{}\" --background", exe.display());
        reg(&[
            "add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &command, "/f",
        ])
    } else if autostart_enabled() {
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
    } else {
        return Ok(());
    };
    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err("the startup entry could not be changed".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn autostart_enabled() -> bool {
    false
}

#[cfg(not(any(target_os = "linux", windows)))]
fn set_autostart_file(_on: bool) -> Result<(), String> {
    Err("start on login is not supported on this system".to_owned())
}

#[tauri::command]
pub fn overlay_status() -> OverlayStatus {
    let mut status = STATUS
        .lock()
        .map(|status| status.clone())
        .unwrap_or_default();
    status.autostart = autostart_enabled();
    status.rebind_hint = REBIND_HINT;
    status.can_rebind = CAN_REBIND;
    status.hotkey_options = HOTKEY_OPTIONS;
    status
}

/// Binds the overlay key to another preset and saves the choice (Windows). The previous key stays
/// bound until the new one is registered, and comes back if the new one is refused, so a key
/// another app already holds never leaves the player without one.
#[tauri::command]
pub async fn set_overlay_hotkey(
    app: AppHandle,
    state: tauri::State<'_, crate::SharedRuntime>,
    hotkey: String,
) -> Result<OverlayStatus, String> {
    let shared = std::sync::Arc::clone(state.inner());
    // Registering waits on the main thread, so this runs on a blocking worker rather than on it.
    tauri::async_runtime::spawn_blocking(move || rebind_overlay_key(&app, &shared, &hotkey))
        .await
        .map_err(|_| "the overlay key task failed".to_owned())?
}

#[cfg(windows)]
fn rebind_overlay_key(
    app: &AppHandle,
    shared: &crate::SharedRuntime,
    hotkey: &str,
) -> Result<OverlayStatus, String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let next = crate::preferences::normalize_overlay_hotkey(hotkey)?;
    // One rebind at a time. STATUS itself is not held across a registration: that waits on the
    // main thread, which may itself be waiting on STATUS to answer `overlay_status`.
    let _rebinding = REBINDING
        .lock()
        .map_err(|_| "the overlay key is unavailable".to_owned())?;
    let current = STATUS
        .lock()
        .map_err(|_| "the overlay key is unavailable".to_owned())?
        .shortcut
        .clone();
    let shortcuts = app.global_shortcut();
    let outcome = rebind(
        current.as_deref(),
        next,
        |key| shortcuts.unregister(key).map_err(|error| error.to_string()),
        |key| shortcuts.register(key).map_err(|error| error.to_string()),
        |key| {
            let mut runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            crate::save_overlay_hotkey(&mut runtime, key)
        },
    );
    let mut status = STATUS
        .lock()
        .map_err(|_| "the overlay key is unavailable".to_owned())?;
    match outcome {
        Ok(()) => {
            log::info!("overlay key: rebound as {next}");
            status.shortcut = Some(next.to_owned());
            status.problem = None;
        }
        Err(failure) => {
            log::warn!("overlay key: {}", failure.message);
            if !failure.previous_restored {
                status.shortcut = None;
                status.problem = Some(failure.message.clone());
            }
            return Err(failure.message);
        }
    }
    drop(status);
    Ok(overlay_status())
}

#[cfg(not(windows))]
fn rebind_overlay_key(
    _app: &AppHandle,
    _shared: &crate::SharedRuntime,
    _hotkey: &str,
) -> Result<OverlayStatus, String> {
    Err("rebind the overlay key in your desktop's keyboard shortcut settings".to_owned())
}

#[cfg(windows)]
static REBINDING: Mutex<()> = Mutex::new(());

/// Why a rebind failed, and whether the key that was bound before it is bound again.
#[derive(Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct RebindFailure {
    message: String,
    previous_restored: bool,
}

/// The order a rebind happens in, apart from the plugin so it can be tested anywhere: release the
/// current key, bind the next one, then save it. A refused key or a failed save puts the current
/// key back, so the bound key and the saved key never disagree.
#[cfg_attr(not(windows), allow(dead_code))]
fn rebind(
    current: Option<&str>,
    next: &str,
    mut unregister: impl FnMut(&str) -> Result<(), String>,
    mut register: impl FnMut(&str) -> Result<(), String>,
    save: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), RebindFailure> {
    if current == Some(next) {
        // Already bound: saving is all that is left, and a failed save changes nothing bound.
        return save(next).map_err(|message| RebindFailure {
            message,
            previous_restored: true,
        });
    }
    if let Some(current) = current {
        unregister(current).map_err(|error| RebindFailure {
            message: format!("{current} could not be released: {error}"),
            previous_restored: true,
        })?;
    }
    let bound = register(next)
        .map_err(|error| {
            format!("{next} could not be registered (another app may use it): {error}")
        })
        .and_then(|()| {
            save(next).inspect_err(|_| {
                if let Err(error) = unregister(next) {
                    log::warn!("overlay key: {next} could not be released: {error}");
                }
            })
        });
    let Err(message) = bound else {
        return Ok(());
    };
    let previous_restored = match current {
        Some(current) => match register(current) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("overlay key: {current} could not be bound again: {error}");
                false
            }
        },
        None => true,
    };
    Err(RebindFailure {
        message,
        previous_restored,
    })
}

#[tauri::command]
pub fn set_autostart(on: bool) -> Result<(), String> {
    set_autostart_file(on)
}

/// Whether this launch asked to start hidden (`--background`, used by start on login).
pub fn started_in_background() -> bool {
    std::env::args().any(|arg| arg == "--background")
}

/// A second launch: `--toggle` flips the overlay, anything else brings the window up.
pub fn second_launch(app: &AppHandle, args: &[String]) {
    if args.iter().any(|arg| arg == "--toggle") {
        toggle_main_overlay(app);
    } else if !args.iter().any(|arg| arg == "--background") {
        show_main_window(app);
    }
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open TennoScope Local", true, None::<&str>)?;
    let overlay = MenuItem::with_id(app, "overlay", "Show over the game", true, None::<&str>)?;
    let login = CheckMenuItem::with_id(
        app,
        "login",
        "Start on login",
        true,
        autostart_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &overlay,
            &PredefinedMenuItem::separator(app)?,
            &login,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("TennoScope Local")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_main_window(app),
            "overlay" => toggle_main_overlay(app),
            "login" => {
                let on = !autostart_enabled();
                if let Err(error) = set_autostart_file(on) {
                    log::warn!("autostart: {error}");
                }
                let _ = login.set_checked(autostart_enabled());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

// ---------- the overlay key ----------

/// Windows: a system-wide hotkey through the global-shortcut plugin, bound to the saved key.
#[cfg(windows)]
pub fn start_overlay_key(app: AppHandle, initial_hotkey: String) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                toggle_main_overlay(app);
            }
        })
        .build();
    if let Err(error) = app.plugin(plugin) {
        return problem(format!("could not start: {error}"));
    }
    let key = crate::preferences::normalize_overlay_hotkey(&initial_hotkey)
        .unwrap_or(crate::preferences::DEFAULT_OVERLAY_HOTKEY);
    match app.global_shortcut().register(key) {
        Ok(()) => {
            log::info!("overlay key: bound as {key}");
            if let Ok(mut status) = STATUS.lock() {
                status.shortcut = Some(key.to_owned());
                status.problem = None;
            }
        }
        Err(error) => problem(format!(
            "{key} could not be registered (another app may use it): {error}"
        )),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn start_overlay_key(_app: AppHandle, _initial_hotkey: String) {
    problem("the overlay key is not supported on this system".to_owned());
}

/// Linux: register the overlay key with the desktop and listen for it, on a thread of its own.
/// The saved key is not used: the desktop owns the binding and its own settings change it.
#[cfg(target_os = "linux")]
pub fn start_overlay_key(app: AppHandle, _initial_hotkey: String) {
    let spawned = std::thread::Builder::new()
        .name("overlay-key".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => return problem(format!("could not start: {error}")),
            };
            if let Err(error) = runtime.block_on(listen(&app)) {
                problem(error);
            }
        });
    if let Err(error) = spawned {
        problem(format!("could not start: {error}"));
    }
}

fn problem(message: String) {
    log::warn!("overlay key: {message}");
    if let Ok(mut status) = STATUS.lock() {
        status.problem = Some(message);
    }
}

#[cfg(target_os = "linux")]
async fn listen(app: &AppHandle) -> Result<(), String> {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;

    // Outside Flatpak the portal knows an app only once it says which .desktop file it is.
    if let Ok(id) = ashpd::AppID::try_from(APP_ID)
        && let Err(error) = ashpd::register_host_app(id).await
    {
        log::info!("overlay key: host registration skipped: {error}");
    }
    let portal = GlobalShortcuts::new()
        .await
        .map_err(|error| format!("this desktop has no global shortcuts: {error}"))?;
    let session = portal
        .create_session(Default::default())
        .await
        .map_err(|error| error.to_string())?;
    let shortcut = NewShortcut::new(SHORTCUT_ID, "Show or hide TennoScope Local over the game")
        .preferred_trigger(PREFERRED_KEY);
    let bound = portal
        .bind_shortcuts(&session, &[shortcut], None, Default::default())
        .await
        .and_then(|request| request.response())
        .map_err(|error| format!("the shortcut was not set up: {error}"))?;
    let key = bound
        .shortcuts()
        .iter()
        .find(|shortcut| shortcut.id() == SHORTCUT_ID)
        .map(|shortcut| shortcut.trigger_description().to_owned());
    log::info!("overlay key: bound as {key:?}");
    if let Ok(mut status) = STATUS.lock() {
        status.shortcut = key.filter(|key| !key.is_empty());
        status.problem = None;
    }
    let mut changes = portal
        .receive_shortcuts_changed()
        .await
        .map_err(|error| error.to_string())?;
    let mut presses = portal
        .receive_activated()
        .await
        .map_err(|error| error.to_string())?;
    loop {
        tokio::select! {
            Some(press) = presses.next() => {
                if press.shortcut_id() == SHORTCUT_ID {
                    toggle_main_overlay(app);
                }
            }
            Some(change) = changes.next() => {
                let key = change.shortcuts().iter().find(|shortcut| shortcut.id() == SHORTCUT_ID).map(|shortcut| shortcut.trigger_description().to_owned());
                if let Ok(mut status) = STATUS.lock() {
                    status.shortcut = key.filter(|key| !key.is_empty());
                }
            }
            else => break,
        }
    }
    // Keep the session for as long as we listen; dropping it unbinds the key.
    drop(session);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn the_status_offers_rebinding_only_on_windows() {
        let status = overlay_status();
        assert_eq!(status.rebind_hint, REBIND_HINT);
        if cfg!(windows) {
            assert!(status.can_rebind);
            assert_eq!(
                status.hotkey_options,
                crate::preferences::WINDOWS_HOTKEY_OPTIONS
            );
        } else {
            assert!(!status.can_rebind);
            assert!(status.hotkey_options.is_empty());
        }
        let json = serde_json::to_value(&status).expect("serializes");
        assert_eq!(json["can_rebind"], serde_json::json!(cfg!(windows)));
        assert!(json["hotkey_options"].is_array());
    }

    /// Records every plugin call a rebind makes, refusing the keys it is told to.
    #[derive(Default)]
    struct Plugin {
        calls: RefCell<Vec<String>>,
        refuse: Vec<&'static str>,
        fail_save: bool,
    }

    impl Plugin {
        fn run(&self, current: Option<&str>, next: &str) -> Result<(), RebindFailure> {
            rebind(
                current,
                next,
                |key| {
                    self.calls.borrow_mut().push(format!("unregister {key}"));
                    Ok(())
                },
                |key| {
                    self.calls.borrow_mut().push(format!("register {key}"));
                    if self.refuse.contains(&key) {
                        Err("hotkey already registered".to_owned())
                    } else {
                        Ok(())
                    }
                },
                |key| {
                    self.calls.borrow_mut().push(format!("save {key}"));
                    if self.fail_save {
                        Err("the overlay key could not be saved".to_owned())
                    } else {
                        Ok(())
                    }
                },
            )
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    #[test]
    fn a_free_key_replaces_the_old_one_and_is_saved() {
        let plugin = Plugin::default();
        assert_eq!(plugin.run(Some("Alt+O"), "F8"), Ok(()));
        assert_eq!(
            plugin.calls(),
            ["unregister Alt+O", "register F8", "save F8"]
        );
    }

    #[test]
    fn a_key_another_app_holds_puts_the_old_one_back_and_saves_nothing() {
        let plugin = Plugin {
            refuse: vec!["F8"],
            ..Plugin::default()
        };
        assert_eq!(
            plugin.run(Some("Alt+O"), "F8"),
            Err(RebindFailure {
                message:
                    "F8 could not be registered (another app may use it): hotkey already registered"
                        .to_owned(),
                previous_restored: true,
            })
        );
        assert_eq!(
            plugin.calls(),
            ["unregister Alt+O", "register F8", "register Alt+O"]
        );
    }

    #[test]
    fn a_failed_save_unbinds_the_new_key_and_restores_the_old_one() {
        let plugin = Plugin {
            fail_save: true,
            ..Plugin::default()
        };
        assert_eq!(
            plugin.run(Some("Alt+O"), "F8"),
            Err(RebindFailure {
                message: "the overlay key could not be saved".to_owned(),
                previous_restored: true,
            })
        );
        assert_eq!(
            plugin.calls(),
            [
                "unregister Alt+O",
                "register F8",
                "save F8",
                "unregister F8",
                "register Alt+O"
            ]
        );
    }

    #[test]
    fn an_old_key_that_cannot_come_back_is_reported() {
        let plugin = Plugin {
            refuse: vec!["F8", "Alt+O"],
            ..Plugin::default()
        };
        let failure = plugin.run(Some("Alt+O"), "F8").unwrap_err();
        assert!(!failure.previous_restored);
    }

    #[test]
    fn with_no_key_bound_yet_the_new_one_is_simply_bound() {
        let plugin = Plugin::default();
        assert_eq!(plugin.run(None, "F9"), Ok(()));
        assert_eq!(plugin.calls(), ["register F9", "save F9"]);

        let refused = Plugin {
            refuse: vec!["F9"],
            ..Plugin::default()
        };
        assert!(refused.run(None, "F9").unwrap_err().previous_restored);
        assert_eq!(refused.calls(), ["register F9"]);
    }

    #[test]
    fn choosing_the_bound_key_again_only_saves_it() {
        let plugin = Plugin::default();
        assert_eq!(plugin.run(Some("F10"), "F10"), Ok(()));
        assert_eq!(plugin.calls(), ["save F10"]);
    }

    /// Every preset must be something the plugin can parse, or startup would fail on it.
    #[cfg(windows)]
    #[test]
    fn every_preset_parses_as_a_shortcut() {
        use std::str::FromStr as _;
        for option in crate::preferences::WINDOWS_HOTKEY_OPTIONS {
            assert!(
                tauri_plugin_global_shortcut::Shortcut::from_str(option).is_ok(),
                "{option}"
            );
        }
    }
}
