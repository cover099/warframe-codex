//! Desktop notifications for arbitration alerts, world alerts, and in-game whispers:
//! `notify-send` + PipeWire/PulseAudio chime on Linux, native Windows toast on Windows.

#[cfg(target_os = "linux")]
const LINUX_SOUND_CANDIDATES: &[&str] = &[
    "/usr/share/sounds/ocean/stereo/message-new-instant.oga",
    "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga",
    "/usr/share/sounds/freedesktop/stereo/message.oga",
    "/usr/share/sounds/freedesktop/stereo/bell.oga",
];

#[cfg(target_os = "linux")]
fn play_linux_chime() {
    if let Some(sound) = LINUX_SOUND_CANDIDATES
        .iter()
        .find(|path| std::path::Path::new(path).exists())
    {
        for player in ["pw-play", "paplay"] {
            if let Ok(status) = std::process::Command::new(player).arg(sound).status()
                && status.success()
            {
                return;
            }
        }
    }
    let _ = std::process::Command::new("canberra-gtk-play")
        .args(["-i", "message-new-instant"])
        .status();
}

#[cfg(target_os = "linux")]
pub fn send_desktop_notification(
    _app: &tauri::AppHandle,
    title: String,
    body: String,
    with_sound: bool,
) {
    std::thread::spawn(move || {
        if with_sound {
            std::thread::spawn(play_linux_chime);
        }
        if let Err(error) = std::process::Command::new("notify-send")
            .args([
                "--app-name=Warframe Codex",
                "--icon=warframe-codex",
                "--",
                &title,
                &body,
            ])
            .status()
        {
            log::warn!("notify: notify-send unavailable: {error}");
        }
    });
}

#[cfg(windows)]
pub fn send_desktop_notification(
    app: &tauri::AppHandle,
    title: String,
    body: String,
    with_sound: bool,
) {
    use tauri_plugin_notification::NotificationExt;
    let mut builder = app.notification().builder().title(title).body(body);
    if with_sound {
        builder = builder.sound("Default");
    }
    if let Err(error) = builder.show() {
        log::warn!("notify: toast failed: {error}");
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn send_desktop_notification(
    _app: &tauri::AppHandle,
    _title: String,
    _body: String,
    _with_sound: bool,
) {
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn notify_desktop(
    title: String,
    body: String,
    sound: Option<bool>,
) -> Result<(), String> {
    let with_sound = sound.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        if with_sound {
            std::thread::spawn(play_linux_chime);
        }
        std::process::Command::new("notify-send")
            .args([
                "--app-name=Warframe Codex",
                "--icon=warframe-codex",
                "--",
                &title,
                &body,
            ])
            .status()
            .map_err(|error| format!("notify-send unavailable: {error}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err("notify-send failed".to_owned())
                }
            })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(windows)]
#[tauri::command]
pub async fn notify_desktop(
    app: tauri::AppHandle,
    title: String,
    body: String,
    sound: Option<bool>,
) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let mut builder = app.notification().builder().title(title).body(body);
    if sound.unwrap_or(false) {
        builder = builder.sound("Default");
    }
    builder.show().map_err(|error| error.to_string())
}

#[cfg(not(any(target_os = "linux", windows)))]
#[tauri::command]
pub async fn notify_desktop(
    _title: String,
    _body: String,
    _sound: Option<bool>,
) -> Result<(), String> {
    Err("desktop notifications are not supported on this system".to_owned())
}
