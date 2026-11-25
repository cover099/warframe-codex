//! Running in the background: the tray icon, start on login, and the overlay key.
//!
//! On Linux the overlay key is registered through the desktop's global-shortcuts portal (KDE asks
//! once to confirm it and lists it under System Settings → Shortcuts), and start on login is an
//! XDG autostart file. On Windows the key is a system hotkey (the global-shortcut plugin) and start
//! on login is the per-user `Run` registry entry. Either way the key is a desktop shortcut only:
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
#[cfg(windows)]
const WINDOWS_KEY: &str = "Alt+O";

#[derive(Clone, Default, Serialize)]
pub struct OverlayStatus {
    /// The key as the desktop describes it, once bound.
    shortcut: Option<String>,
    /// Why the key could not be set up, if it could not.
    problem: Option<String>,
    autostart: bool,
    /// How to change the key on this system, as a sentence for Settings.
    rebind_hint: &'static str,
}

static STATUS: Mutex<OverlayStatus> = Mutex::new(OverlayStatus {
    shortcut: None,
    problem: None,
    autostart: false,
    rebind_hint: "",
});

#[cfg(target_os = "linux")]
const REBIND_HINT: &str =
    "Change the key in System Settings → Keyboard → Shortcuts → TennoScope Local.";
#[cfg(windows)]
const REBIND_HINT: &str = "On Windows the key is Alt+O.";
#[cfg(not(any(target_os = "linux", windows)))]
const REBIND_HINT: &str = "";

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
    status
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

/// Windows: a system-wide hotkey through the global-shortcut plugin.
#[cfg(windows)]
pub fn start_overlay_key(app: AppHandle) {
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
    match app.global_shortcut().register(WINDOWS_KEY) {
        Ok(()) => {
            log::info!("overlay key: bound as {WINDOWS_KEY}");
            if let Ok(mut status) = STATUS.lock() {
                status.shortcut = Some(WINDOWS_KEY.to_owned());
                status.problem = None;
            }
        }
        Err(error) => problem(format!(
            "{WINDOWS_KEY} could not be registered (another app may use it): {error}"
        )),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn start_overlay_key(_app: AppHandle) {
    problem("the overlay key is not supported on this system".to_owned());
}

/// Linux: register the overlay key with the desktop and listen for it, on a thread of its own.
#[cfg(target_os = "linux")]
pub fn start_overlay_key(app: AppHandle) {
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
