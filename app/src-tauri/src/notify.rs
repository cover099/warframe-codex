//! Desktop notifications for arbitration alerts, through the desktop's own `notify-send`.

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
