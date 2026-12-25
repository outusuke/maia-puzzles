use std::path::PathBuf;
use tauri::{AppHandle, Manager};

// MAIA3_RESOURCES_DIR is for the Flatpak build, which doesn't go through the Tauri bundler
fn resource_dir(app: &AppHandle, sub: &str) -> Result<PathBuf, String> {
    if let Ok(dir) = std::env::var("MAIA3_RESOURCES_DIR") {
        return Ok(PathBuf::from(dir).join(sub));
    }
    app.path()
        .resolve(format!("resources/{sub}"), tauri::path::BaseDirectory::Resource)
        .map(strip_verbatim_prefix)
        .map_err(|e| format!("couldn't resolve the resource dir: {e}"))
}

// Tauri can return \\?\C:\... on Windows, which LoadLibrary and ORT choke on
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy().into_owned();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

fn model_ids(app: &AppHandle) -> Vec<String> {
    let dir = match resource_dir(app, "models") {
        Ok(dir) => dir,
        Err(e) => {
            log::warn!("[models] {e}");
            return Vec::new();
        }
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) => {
            log::warn!("[models] can't read {}: {e}", dir.display());
            return Vec::new();
        }
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("onnx"))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    ids.sort();
    log::debug!("[models] found {ids:?}");
    ids
}

fn model_path(app: &AppHandle, model: &str) -> Result<PathBuf, String> {
    let path = resource_dir(app, "models")?.join(format!("{model}.onnx"));
    if path.is_file() {
        log::debug!("[models] using {}", path.display());
        Ok(path)
    } else {
        log::error!("[models] missing {}", path.display());
        Err(format!("{model} isn't bundled in this build"))
    }
}

// STOCKFISH_PATH is handy for pointing at a system install while developing
pub fn stockfish_binary(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("STOCKFISH_PATH") {
        log::info!("[stockfish] STOCKFISH_PATH override: {}", PathBuf::from(&path).display());
        return Ok(PathBuf::from(path));
    }
    let name = if cfg!(windows) { "stockfish.exe" } else { "stockfish" };
    let path = resource_dir(app, "stockfish")?.join(name);
    if path.is_file() {
        Ok(path)
    } else {
        log::error!("[stockfish] missing {}", path.display());
        Err(format!("{name} isn't bundled in this build (run scripts/fetch_assets.py --stockfish)"))
    }
}

fn ort_library(app: &AppHandle) -> Option<PathBuf> {
    let dir = resource_dir(app, "ort").ok()?;
    let is_ort = |name: &str| {
        if cfg!(windows) {
            name == "onnxruntime.dll"
        } else if cfg!(target_os = "macos") {
            name.starts_with("libonnxruntime") && name.ends_with(".dylib")
        } else {
            name.starts_with("libonnxruntime.so")
        }
    };
    let mut hits: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| is_ort(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    hits.sort();
    hits.into_iter().next()
}

pub fn maia_model_source(app: &AppHandle, model: &str) -> Result<maia_core::ModelSource, String> {
    model_path(app, model).map(maia_core::ModelSource::File)
}

#[tauri::command]
pub fn list_models(app: AppHandle) -> Vec<String> {
    model_ids(&app)
}

/// Must run before the first session is created; ort reads ORT_DYLIB_PATH once.
pub fn configure_ort(app: &AppHandle) -> Result<(), String> {
    if std::env::var_os("ORT_DYLIB_PATH").is_none() {
        let lib = ort_library(app).ok_or_else(|| {
            log::error!("[ort] no ONNX Runtime library found in the bundled resources");
            "the bundled ONNX Runtime library is missing from this build"
        })?;
        log::info!("[ort] using {}", lib.display());
        // only reached before any session exists, so nothing else is reading the environment
        unsafe { std::env::set_var("ORT_DYLIB_PATH", lib) };
    }
    Ok(())
}
