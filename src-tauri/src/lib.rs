mod backup;
mod bundled;
mod engine;
mod game;
mod insights;
mod lichess;
#[cfg(target_os = "android")]
mod native_stockfish;
#[cfg(not(target_os = "android"))]
mod process_stockfish;
mod sync;

use bundled::list_models;
use chess::{Board, Piece, Square};
use engine::Engine;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};

// a panic on one thread shouldn't brick every later command, so poisoned locks are recovered
struct AppState {
    stockfish: Mutex<Option<Engine>>,
    // user picks from Settings; None keeps the built-in default
    stockfish_threads: Mutex<Option<u32>>,
    stockfish_hash_mb: Mutex<Option<u32>>,
    stockfish_opts_dirty: AtomicBool,
    stockfish_last_used: Mutex<Instant>,
    insights: Mutex<Option<Engine>>,
    insights_model: Mutex<Option<String>>,
    insights_last_used: Mutex<Instant>,
}

const INSIGHTS_IDLE: Duration = Duration::from_secs(120);
const STOCKFISH_IDLE: Duration = Duration::from_secs(300);
const MAX_DEPTH: u32 = 30;
const MAX_MULTIPV: u32 = 8;

// Weak so the weights are freed once both engines are gone
type SessionCache = Mutex<Option<(String, usize, Weak<maia_core::Session>)>>;

fn session_cache() -> &'static SessionCache {
    static CACHE: OnceLock<SessionCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn shared_session(app: &AppHandle, model: &str, history: usize) -> Result<Arc<maia_core::Session>, String> {
    // held through the load so two spawns can't both load the model
    let mut cache = session_cache().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((name, hist, weak)) = cache.as_ref() {
        if name == model && *hist == history {
            if let Some(session) = weak.upgrade() {
                log::debug!("[engine] reusing the loaded {model} session");
                return Ok(session);
            }
        }
    }
    let source = bundled::maia_model_source(app, model)?;
    bundled::configure_ort(app)?;
    let started = Instant::now();
    let session = Arc::new(maia_core::Session::load(&source, history)?);
    log::info!("[engine] loaded {model} in {} ms", started.elapsed().as_millis());
    drop(source);
    *cache = Some((model.to_string(), history, Arc::downgrade(&session)));
    Ok(session)
}

fn touch(clock: &Mutex<Instant>) {
    *clock.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
}

fn spawn_stockfish(app: &AppHandle, state: &AppState) -> Result<Engine, String> {
    #[cfg(target_os = "android")]
    let mut engine = {
        let _ = app;
        Engine::spawn_native_stockfish()?
    };
    #[cfg(not(target_os = "android"))]
    let mut engine = Engine::spawn_process_stockfish(&bundled::stockfish_binary(app)?)?;
    // the Android build never set these before, so it only gets them once the user picks something
    let wanted = cfg!(not(target_os = "android")) || state.stockfish_opts_dirty.load(Ordering::SeqCst);
    if wanted {
        apply_stockfish_opts(&mut engine, state)?;
    }
    Ok(engine)
}

fn apply_stockfish_opts(sf: &mut Engine, state: &AppState) -> Result<(), String> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
    let threads = state.stockfish_threads.lock().unwrap_or_else(PoisonError::into_inner).unwrap_or((cores / 2).clamp(1, 8));
    let hash_mb = state.stockfish_hash_mb.lock().unwrap_or_else(PoisonError::into_inner).unwrap_or(128);
    state.stockfish_opts_dirty.store(false, Ordering::SeqCst);
    sf.set_threads_and_hash(threads, hash_mb)
}

fn with_stockfish<T>(
    app: &AppHandle,
    state: &AppState,
    run: impl FnOnce(&mut Engine) -> Result<T, String>,
) -> Result<T, String> {
    let mut slot = state.stockfish.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_none() {
        *slot = Some(spawn_stockfish(app, state)?);
    }
    let sf = slot.as_mut().ok_or("stockfish is not running")?;
    if state.stockfish_opts_dirty.load(Ordering::SeqCst) {
        apply_stockfish_opts(sf, state)?;
    }
    let result = run(sf);
    touch(&state.stockfish_last_used);
    result
}

fn spawn_maia(app: &AppHandle, model: &str, extra_args: Vec<String>) -> Result<Engine, String> {
    let mut args: Vec<String> = vec!["--history".into(), "8".into(), "--use-uci-history".into(), "--multipv".into(), "0".into()];
    args.extend(extra_args);
    let history = maia_core::Config::from_args(&args).history;
    let session = shared_session(app, model, history)
        .inspect_err(|e| log::error!("[engine] couldn't load {model}: {e}"))?;
    Engine::spawn_maia(maia_core::ModelSource::Shared(session), &args)
        .inspect_err(|e| log::error!("[engine] Maia failed to start: {e}"))
}

// the idle reaper may have shut it down
fn insights_slot<'a>(
    app: &AppHandle,
    state: &'a AppState,
) -> Result<MutexGuard<'a, Option<Engine>>, String> {
    let mut slot = state.insights.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_none() {
        let model = state
            .insights_model
            .lock().unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or("Maia insights engine is not running")?;
        *slot = Some(spawn_maia(app, &model, vec!["--threads".into(), "2".into()])?);
    }
    *state.insights_last_used.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    Ok(slot)
}

fn parse_promotion(p: Option<String>) -> Option<Piece> {
    match p.as_deref() {
        Some("q") => Some(Piece::Queen),
        Some("r") => Some(Piece::Rook),
        Some("b") => Some(Piece::Bishop),
        Some("n") => Some(Piece::Knight),
        _ => None,
    }
}

#[tauri::command(async)]
fn start_insights_engine(
    app: AppHandle,
    state: State<AppState>,
    command: String,
) -> Result<(), String> {
    *state.insights_model.lock().unwrap_or_else(PoisonError::into_inner) = Some(command);
    drop(insights_slot(&app, state.inner())?);
    Ok(())
}

#[tauri::command(async)]
fn human_moves(
    app: AppHandle,
    state: State<AppState>,
    start_fen: String,
    ucis: Vec<String>,
    played: Option<String>,
    ratings: Vec<u32>,
    rating: u32,
) -> Result<insights::HumanMoves, String> {
    let mut slot = insights_slot(&app, state.inner())?;
    let maia = slot.as_mut().ok_or("Maia insights engine is not running")?;
    insights::human_moves(maia, &start_fen, &ucis, played.as_deref(), &ratings, rating)
}

#[tauri::command]
fn set_stockfish_options(state: State<AppState>, threads: Option<u32>, hash_mb: Option<u32>) {
    *state.stockfish_threads.lock().unwrap_or_else(PoisonError::into_inner) = threads.map(|t| t.clamp(1, 64));
    *state.stockfish_hash_mb.lock().unwrap_or_else(PoisonError::into_inner) = hash_mb.map(|h| h.clamp(1, 4096));
    state.stockfish_opts_dirty.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("MAIA_VERSION")
}

/// One live-analysis line; scores are from White's perspective so the eval doesn't flip with the side to move.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveLine {
    multipv: u32,
    depth: u32,
    score_cp: Option<i32>,
    mate: Option<i32>,
    sans: Vec<String>,
    ucis: Vec<String>,
    fens: Vec<String>,
}

#[tauri::command(async)]
fn engine_lines(
    app: AppHandle,
    state: State<AppState>,
    fen: String,
    depth: u32,
    multipv: u32,
) -> Result<Vec<LiveLine>, String> {
    let depth = depth.clamp(1, MAX_DEPTH);
    let multipv = multipv.clamp(1, MAX_MULTIPV);
    let board = Board::from_str(&fen).map_err(|e| format!("invalid FEN: {e}"))?;
    let sign = if board.side_to_move() == chess::Color::White { 1 } else { -1 };

    let mut lines = with_stockfish(&app, state.inner(), |eng| {
        eng.analyze(&fen, depth, multipv, Duration::from_secs(5))
    })?;
    lines.sort_by_key(|l| l.multipv);

    Ok(lines
        .into_iter()
        .map(|l| {
            let (sans, ucis, fens) = game::sanify_line(&board, &l.pv);
            LiveLine {
                multipv: l.multipv,
                depth: l.depth,
                score_cp: l.score_cp.map(|cp| cp * sign),
                mate: l.mate.map(|m| m * sign),
                sans,
                ucis,
                fens,
            }
        })
        .collect())
}

#[tauri::command]
fn scratch_legal_targets(fen: String, square: String) -> Result<Vec<String>, String> {
    let sq = Square::from_str(&square).map_err(|e| e.to_string())?;
    game::scratch_legal_targets(&fen, sq)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ScratchMoveResult {
    fen: String,
    san: String,
    uci: String,
}

#[tauri::command]
fn scratch_try_move(
    fen: String,
    from: String,
    to: String,
    promotion: Option<String>,
) -> Result<ScratchMoveResult, String> {
    let from_sq = Square::from_str(&from).map_err(|e| e.to_string())?;
    let to_sq = Square::from_str(&to).map_err(|e| e.to_string())?;
    let promo = parse_promotion(promotion);
    let (fen, san, uci) = game::scratch_try_move(&fen, from_sq, to_sq, promo)?;
    Ok(ScratchMoveResult { fen, san, uci })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut logger = tauri_plugin_log::Builder::new()
        .level(log::LevelFilter::Info)
        .max_file_size(1_000_000)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3));
    if cfg!(debug_assertions) {
        // tao and wry are very chatty at debug
        logger = logger
            .level(log::LevelFilter::Debug)
            .level_for("tao", log::LevelFilter::Warn)
            .level_for("wry", log::LevelFilter::Warn);
    }
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_fs::init());
    builder
        .plugin(logger.build())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            stockfish: Mutex::new(None),
            stockfish_threads: Mutex::new(None),
            stockfish_hash_mb: Mutex::new(None),
            stockfish_opts_dirty: AtomicBool::new(false),
            stockfish_last_used: Mutex::new(Instant::now()),
            insights: Mutex::new(None),
            insights_model: Mutex::new(None),
            insights_last_used: Mutex::new(Instant::now()),
        })
        .setup(|app| {
            std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
            log::info!(
                "[app] Maia Puzzles {} on {}/{}",
                env!("MAIA_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(15));
                let state = handle.state::<AppState>();
                let idle = state
                    .insights_last_used
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .elapsed()
                    > INSIGHTS_IDLE;
                if idle {
                    if let Ok(mut slot) = state.insights.try_lock() {
                        if slot.is_some() {
                            log::info!("[insights] idle, shutting down");
                            *slot = None;
                        }
                    }
                }
                let stockfish_idle = state
                    .stockfish_last_used
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .elapsed()
                    > STOCKFISH_IDLE;
                if stockfish_idle {
                    if let Ok(mut slot) = state.stockfish.try_lock() {
                        if slot.is_some() {
                            log::info!("[stockfish] idle, shutting down");
                            *slot = None;
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            start_insights_engine,
            human_moves,
            set_stockfish_options,
            engine_lines,
            scratch_legal_targets,
            scratch_try_move,
            list_models,
            app_version,
            lichess::load_puzzles,
            lichess::list_openings,
            backup::save_backup,
            backup::open_backup,
            sync::sync_read,
            sync::sync_write,
            sync::pick_sync_folder,
            lichess::pick_puzzle_file,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Maia Puzzles")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let state = app.state::<AppState>();
                *state.stockfish.lock().unwrap_or_else(PoisonError::into_inner) = None;
                *state.insights.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
        });
}
