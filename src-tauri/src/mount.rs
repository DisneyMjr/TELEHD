#[cfg(target_os = "windows")]
mod windows;

#[tauri::command]
pub fn drive_start(
    app: tauri::AppHandle,
    letter: String,
    channel_id: String,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return windows::start(&app, &letter, &channel_id);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, letter, channel_id);
        Err("A montagem requer Windows.".into())
    }
}

#[tauri::command]
pub fn drive_stop(force: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return windows::stop(force);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = force;
        Ok(())
    }
}

#[tauri::command]
pub fn drive_status() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "windows")]
    return windows::status();
    #[cfg(not(target_os = "windows"))]
    Ok(serde_json::Value::Null)
}

#[tauri::command]
pub fn drive_next() -> Option<serde_json::Value> {
    #[cfg(target_os = "windows")]
    return windows::next();
    #[cfg(not(target_os = "windows"))]
    None
}

#[tauri::command]
pub fn drive_complete(id: String, status: u16, payload: serde_json::Value) {
    #[cfg(target_os = "windows")]
    windows::complete(id, status, payload);
    #[cfg(not(target_os = "windows"))]
    let _ = (id, status, payload);
}

#[tauri::command]
pub fn drive_catalogue(entries: serde_json::Value) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let entries = serde_json::from_value(entries).map_err(|e| e.to_string())?;
        windows::catalog(entries);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = entries;
    Ok(())
}
