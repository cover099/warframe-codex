//! Desktop notifications for arbitration alerts: the desktop's own `notify-send` on Linux, a
//! Windows toast through the notification plugin on Windows.

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn notify_desktop(title: String, body: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("notify-send")
            .args([
                "--app-name=TennoScope Local",
                "--icon=tennoscope-local",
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
) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|error| error.to_string())
}

#[cfg(not(any(target_os = "linux", windows)))]
#[tauri::command]
pub async fn notify_desktop(_title: String, _body: String) -> Result<(), String> {
    Err("desktop notifications are not supported on this system".to_owned())
}
