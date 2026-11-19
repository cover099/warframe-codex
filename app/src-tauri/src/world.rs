//! The timers panel: open-world cycles, Baro, Varzia, resets and fissures, from warframestat.us.
//! Fetched at most every two minutes; the panel counts down between fetches on its own.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use warframe_acquisition::WorldTimers;

const REFRESH: Duration = Duration::from_secs(120);

static CACHE: Mutex<Option<(Instant, WorldTimers)>> = Mutex::new(None);

#[tauri::command]
pub async fn get_world_timers() -> Result<WorldTimers, String> {
    if let Some((at, timers)) = CACHE
        .lock()
        .map_err(|_| "timer cache unavailable")?
        .as_ref()
        && at.elapsed() < REFRESH
    {
        return Ok(timers.clone());
    }
    let fetched = tauri::async_runtime::spawn_blocking(|| {
        warframe_acquisition::fetch_world_state()
            .and_then(|bytes| warframe_acquisition::parse_world(&bytes))
    })
    .await
    .map_err(|error| error.to_string())?;
    let mut cache = CACHE.lock().map_err(|_| "timer cache unavailable")?;
    match fetched {
        Ok(timers) => {
            *cache = Some((Instant::now(), timers.clone()));
            Ok(timers)
        }
        // Keep showing the last good timers when the site is briefly down.
        Err(error) => match cache.as_ref() {
            Some((_, timers)) => {
                log::warn!("world timers: {error}");
                Ok(timers.clone())
            }
            None => Err(format!("timers unavailable: {error}")),
        },
    }
}
