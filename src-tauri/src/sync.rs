use std::{fs, path::Path};

const PREFIX: &str = "maia-puzzles-";
const MAX_BYTES: u64 = 5 * 1024 * 1024;

fn own_file(device: &str) -> String {
    format!("{PREFIX}{device}.json")
}

// every other device's file, so no two devices ever write the same one
#[tauri::command(async)]
pub fn sync_read(dir: String, device: String) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(&dir).map_err(|e| format!("Can't open {dir}: {e}"))?;
    Ok(entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(PREFIX) && name.ends_with(".json") && name != own_file(&device)
        })
        .filter(|entry| entry.metadata().is_ok_and(|m| m.len() <= MAX_BYTES))
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .collect())
}

#[tauri::command(async)]
pub fn sync_write(dir: String, device: String, data: String) -> Result<(), String> {
    // Syncthing ignores this prefix, so a half-written file is never shared
    let tmp = Path::new(&dir).join(format!(".syncthing.{device}.tmp"));
    fs::write(&tmp, data)
        .and_then(|()| fs::rename(&tmp, Path::new(&dir).join(own_file(&device))))
        .map_err(|e| format!("Can't write to {dir}: {e}"))
}

#[tauri::command(async)]
pub fn pick_sync_folder(app: tauri::AppHandle) -> Option<String> {
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let folder = app.dialog().file().blocking_pick_folder()?;
        folder.into_path().ok().map(|path| path.display().to_string())
    }
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        // the app can use this one without any storage permission
        Some(format!("/storage/emulated/0/Android/media/{}", app.config().identifier))
    }
}
