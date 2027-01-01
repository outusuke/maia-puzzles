use std::io::Read;
use tauri_plugin_dialog::{DialogExt, FilePath};

const MAX_BYTES: u64 = 5 * 1024 * 1024;

// Android hands back a content URI, which only the fs plugin can open
#[cfg(target_os = "android")]
fn open_file(app: &tauri::AppHandle, file: FilePath, write: bool) -> std::io::Result<std::fs::File> {
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let mut options = OpenOptions::new();
    options.read(!write).write(write).truncate(write).create(write);
    app.fs().open(file, options)
}

#[cfg(not(target_os = "android"))]
fn open_file(_app: &tauri::AppHandle, file: FilePath, write: bool) -> std::io::Result<std::fs::File> {
    let path = file.into_path().map_err(std::io::Error::other)?;
    if write { std::fs::File::create(path) } else { std::fs::File::open(path) }
}

#[tauri::command(async)]
pub fn save_backup(app: tauri::AppHandle, data: String) -> Result<bool, String> {
    use std::io::Write;
    let dialog = app.dialog().file().set_file_name("maia-puzzles-backup.json");
    #[cfg(not(target_os = "android"))]
    let dialog = dialog.add_filter("Backup", &["json"]);
    let Some(file) = dialog.blocking_save_file() else { return Ok(false) };
    open_file(&app, file, true)
        .and_then(|mut out| out.write_all(data.as_bytes()))
        .map_err(|e| format!("Can't save the backup: {e}"))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn open_backup(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let dialog = app.dialog().file();
    #[cfg(not(target_os = "android"))]
    let dialog = dialog.add_filter("Backup", &["json"]);
    let Some(file) = dialog.blocking_pick_file() else { return Ok(None) };
    let mut text = String::new();
    open_file(&app, file, false)
        .and_then(|input| input.take(MAX_BYTES).read_to_string(&mut text))
        .map_err(|e| format!("Can't read the backup: {e}"))?;
    Ok(Some(text))
}
