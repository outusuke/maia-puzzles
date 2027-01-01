use crate::game::scratch_try_move;
use chess::{Piece, Square};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri_plugin_dialog::DialogExt;

#[derive(serde::Serialize)]
pub struct Puzzle {
    id: String,
    rating: i32,
    fen: String,
    ucis: Vec<String>,
    sans: Vec<String>,
    fens: Vec<String>,
    themes: Vec<String>,
    popularity: Option<i32>,
    plays: Option<u32>,
    game: String,
    opening: String,
    start: String,
    setup: String,
}

fn promotion(c: char) -> Option<Piece> {
    match c {
        'q' => Some(Piece::Queen),
        'r' => Some(Piece::Rook),
        'b' => Some(Piece::Bishop),
        'n' => Some(Piece::Knight),
        _ => None,
    }
}

fn parse(line: &str) -> Option<Puzzle> {
    let cols: Vec<&str> = line.split(',').collect();
    let start = cols.get(1)?.to_string();
    let mut fen = start.clone();
    let mut setup = String::new();
    let (mut ucis, mut sans) = (Vec::new(), Vec::new());
    let mut fens: Vec<String> = Vec::new();
    for (i, mv) in cols.get(2)?.split_whitespace().enumerate() {
        let from = Square::from_str(mv.get(0..2)?).ok()?;
        let to = Square::from_str(mv.get(2..4)?).ok()?;
        let promo = mv.chars().nth(4).and_then(promotion);
        let (next, san, uci) = scratch_try_move(fens.last().unwrap_or(&fen), from, to, promo).ok()?;
        // Lichess FENs sit one move before the puzzle: the opponent moves first
        if i == 0 {
            fen = next;
            setup = uci;
            continue;
        }
        fens.push(next);
        sans.push(san);
        ucis.push(uci);
    }
    if ucis.is_empty() {
        return None;
    }
    let themes = cols.get(7).map_or_else(Vec::new, |t| t.split_whitespace().map(String::from).collect());
    let popularity = cols.get(5).and_then(|c| c.parse().ok());
    let plays = cols.get(6).and_then(|c| c.parse().ok());
    let game = cols.get(8).map_or_else(String::new, |url| url.to_string());
    // the last tag is the most specific variation
    let opening = cols.get(9).and_then(|tags| tags.split_whitespace().last()).map_or_else(String::new, |tag| tag.replace('_', " "));
    Some(Puzzle { start, setup, themes, popularity, plays, game, opening, id: cols[0].to_string(), rating: cols.get(3)?.parse().ok()?, fen, ucis, sans, fens })
}

// the first opening tag is the family, later ones are variations
fn family(cols: &[&str]) -> Option<String> {
    cols.get(9).and_then(|tags| tags.split_whitespace().next()).map(|tag| tag.replace('_', " "))
}

fn matches(line: &str, min: i32, max: i32, theme: &str, opening: &str) -> bool {
    let cols: Vec<&str> = line.split(',').collect();
    let rated = cols.get(3).and_then(|r| r.parse::<i32>().ok());
    rated.is_some_and(|r| r >= min && r <= max)
        && (theme.is_empty() || cols.get(7).is_some_and(|t| t.split_whitespace().any(|x| x == theme)))
        && (opening.is_empty() || family(&cols).as_deref() == Some(opening))
}

const MAGIC: &[u8; 8] = b"PZPACK04";
// earlier layouts stay readable if the download is gone
const OLD_MAGICS: [&[u8]; 3] = [b"PZPACK01", b"PZPACK02", b"PZPACK03"];
const BLOCK_BYTES: usize = 128 * 1024;
const PER_BLOCK: usize = 10;
const ENTRY_BYTES: usize = 14;

struct Block {
    offset: u64,
    len: u32,
    bucket: u16,
}

fn bucket(rating: i32) -> u16 {
    (rating.max(0) / 100) as u16
}

fn pack_path(source: &Path) -> PathBuf {
    let name = source.to_string_lossy();
    let name = name.strip_suffix(".zst").unwrap_or(&name);
    PathBuf::from(format!("{}.pack", name.strip_suffix(".csv").unwrap_or(name)))
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct Filters {
    popularity: i32,
    plays: u32,
    // per 100 rating points, 0 keeps everything
    per_band: u32,
}

impl Default for Filters {
    fn default() -> Self {
        Filters { popularity: 90, plays: 1000, per_band: 5000 }
    }
}

// files without these columns are kept whole
fn worth_keeping(cols: &[&str], filters: Filters) -> bool {
    cols.get(5).and_then(|c| c.parse::<i32>().ok()).is_none_or(|p| p >= filters.popularity)
        && cols.get(6).and_then(|c| c.parse::<u32>().ok()).is_none_or(|n| n >= filters.plays)
}

fn write_block(out: &mut impl Write, offset: &mut u64, index: &mut Vec<Block>, bucket: u16, rows: &mut String) -> std::io::Result<()> {
    let data = zstd::encode_all(rows.as_bytes(), 9)?;
    out.write_all(&data)?;
    index.push(Block { offset: *offset, len: data.len() as u32, bucket });
    *offset += data.len() as u64;
    rows.clear();
    Ok(())
}

fn build_pack(source: &Path, pack: &Path, filters: Filters) -> std::io::Result<()> {
    let file = File::open(source)?;
    let reader: Box<dyn Read> = if source.extension().is_some_and(|e| e == "zst") {
        Box::new(zstd::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    // written aside so an interrupted conversion never leaves a half pack behind
    let tmp = pack.with_extension("pack.tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    let mut pending: BTreeMap<u16, String> = BTreeMap::new();
    let mut index = Vec::new();
    let mut offset = 0;
    let mut kept: BTreeMap<u16, u32> = BTreeMap::new();
    for line in BufReader::new(reader).lines() {
        let line = line?;
        let cols: Vec<&str> = line.split(',').collect();
        let Some(rating) = cols.get(3).and_then(|r| r.parse::<i32>().ok()) else { continue };
        if !worth_keeping(&cols, filters) {
            continue;
        }
        let key = bucket(rating);
        let count = kept.entry(key).or_default();
        if filters.per_band > 0 && *count >= filters.per_band {
            continue;
        }
        *count += 1;
        let rows = pending.entry(key).or_default();
        rows.push_str(&line);
        rows.push('\n');
        if rows.len() >= BLOCK_BYTES {
            write_block(&mut out, &mut offset, &mut index, key, rows)?;
        }
    }
    for (key, rows) in pending.iter_mut().filter(|(_, rows)| !rows.is_empty()) {
        write_block(&mut out, &mut offset, &mut index, *key, rows)?;
    }
    if index.is_empty() {
        return Err(std::io::Error::other("no puzzles found in this file"));
    }
    for b in &index {
        out.write_all(&b.offset.to_le_bytes())?;
        out.write_all(&b.len.to_le_bytes())?;
        out.write_all(&b.bucket.to_le_bytes())?;
    }
    out.write_all(&offset.to_le_bytes())?;
    out.write_all(MAGIC)?;
    out.into_inner()?.sync_all()?;
    fs::rename(tmp, pack)
}

fn read_index(file: &mut File) -> std::io::Result<Vec<Block>> {
    let bad = || std::io::Error::other("damaged puzzle pack, delete it and load the download again");
    let end = file.seek(SeekFrom::End(-16))?;
    let mut footer = [0u8; 16];
    file.read_exact(&mut footer)?;
    let start = u64::from_le_bytes(footer[..8].try_into().unwrap());
    if (&footer[8..] != MAGIC && !OLD_MAGICS.contains(&&footer[8..])) || start > end {
        return Err(bad());
    }
    let mut raw = vec![0; (end - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut raw)?;
    Ok(raw
        .chunks_exact(ENTRY_BYTES)
        .map(|e| Block {
            offset: u64::from_le_bytes(e[..8].try_into().unwrap()),
            len: u32::from_le_bytes(e[8..12].try_into().unwrap()),
            bucket: u16::from_le_bytes(e[12..].try_into().unwrap()),
        })
        .collect())
}

fn shuffle<T>(items: &mut [T], seed: &mut u64) {
    for i in (1..items.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        items.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}

fn pick(pack: &Path, min: i32, max: i32, theme: &str, opening: &str, limit: usize) -> std::io::Result<Vec<String>> {
    let mut file = File::open(pack)?;
    let mut blocks = read_index(&mut file)?;
    blocks.retain(|b| b.bucket >= bucket(min) && b.bucket <= bucket(max));
    let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    shuffle(&mut blocks, &mut seed);
    let (mut picked, mut spare) = (Vec::new(), Vec::new());
    for block in blocks {
        if picked.len() >= limit {
            break;
        }
        let mut data = vec![0; block.len as usize];
        file.seek(SeekFrom::Start(block.offset))?;
        file.read_exact(&mut data)?;
        let text = String::from_utf8_lossy(&zstd::decode_all(data.as_slice())?).into_owned();
        let mut found: Vec<String> = text.lines().filter(|l| matches(l, min, max, theme, opening)).map(String::from).collect();
        shuffle(&mut found, &mut seed);
        // a few per block for variety; the rest only if rare filters run short
        let rest = found.split_off(found.len().min(PER_BLOCK));
        picked.append(&mut found);
        spare.extend(rest.into_iter().take(limit.saturating_sub(spare.len())));
    }
    picked.append(&mut spare);
    picked.truncate(limit);
    Ok(picked)
}

fn open_pack(data_dir: &Path, path: &str, filters: Filters) -> Result<PathBuf, String> {
    let source = Path::new(path);
    if source.extension().is_some_and(|e| e == "pack") {
        return Ok(source.to_path_buf());
    }
    // the download's folder may be read-only or behind a file portal
    let pack = data_dir.join(pack_path(source).file_name().ok_or("not a puzzle file")?);
    let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let stamp = pack.with_extension("filters");
    let wanted = format!("{} {} {}", filters.popularity, filters.plays, filters.per_band);
    let changed = source.is_file() && fs::read_to_string(&stamp).ok().as_ref() != Some(&wanted);
    // a newer download replaces the old pack; a deleted one keeps using it
    if !pack.exists() || modified(source) > modified(&pack) || changed {
        fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        build_pack(source, &pack, filters).map_err(|e| format!("Can't convert the puzzle file: {e}"))?;
        fs::write(&stamp, wanted).map_err(|e| e.to_string())?;
    }
    Ok(pack)
}

#[cfg(not(target_os = "android"))]
#[tauri::command(async)]
pub fn pick_puzzle_file(app: tauri::AppHandle) -> Option<String> {
    let file = app.dialog().file().add_filter("Lichess puzzles", &["zst", "csv", "pack"]).blocking_pick_file()?;
    Some(file.into_path().ok()?.to_string_lossy().into_owned())
}

// Android hands back a content:// URI with no folder to write the pack into, so keep a private copy
#[cfg(target_os = "android")]
#[tauri::command(async)]
pub fn pick_puzzle_file(app: tauri::AppHandle) -> Option<String> {
    let picked = app.dialog().file().blocking_pick_file()?;
    import(&app, picked).map_err(|e| log::error!("[puzzles] import failed: {e}")).ok()
}

// a pack opens with a zstd frame too, so only its footer tells it apart
#[cfg(any(target_os = "android", test))]
fn import_name(file: &Path) -> std::io::Result<&'static str> {
    let mut file = File::open(file)?;
    let mut head = [0u8; 4];
    file.read_exact(&mut head)?;
    let mut tail = [0u8; 8];
    file.seek(SeekFrom::End(-8))?;
    file.read_exact(&mut tail)?;
    Ok(if &tail == MAGIC || OLD_MAGICS.contains(&&tail[..]) {
        "puzzles.pack"
    } else if head == [0x28, 0xb5, 0x2f, 0xfd] {
        "puzzles.csv.zst"
    } else {
        "puzzles.csv"
    })
}

#[cfg(target_os = "android")]
fn import(app: &tauri::AppHandle, picked: tauri_plugin_dialog::FilePath) -> std::io::Result<String> {
    use tauri::Manager;
    use tauri_plugin_fs::{FsExt, OpenOptions};

    let mut options = OpenOptions::new();
    options.read(true);
    let mut source = app.fs().open(picked, options)?;
    let dir = app.path().app_data_dir().map_err(std::io::Error::other)?;
    fs::create_dir_all(&dir)?;
    let part = dir.join("puzzles.part");
    let mut out = File::create(&part)?;
    std::io::copy(&mut source, &mut out)?;
    let name = import_name(&part)?;
    for old in ["puzzles.pack", "puzzles.csv.zst", "puzzles.csv"] {
        let _ = fs::remove_file(dir.join(old));
    }
    let path = dir.join(name);
    fs::rename(part, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn load_puzzles(app: tauri::AppHandle, path: String, min: i32, max: i32, theme: String, opening: String, limit: usize, filters: Filters) -> Result<Vec<Puzzle>, String> {
    use tauri::Manager;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    load_from(&data_dir, &path, min, max, &theme, &opening, limit, filters)
}

fn load_from(data_dir: &Path, path: &str, min: i32, max: i32, theme: &str, opening: &str, limit: usize, filters: Filters) -> Result<Vec<Puzzle>, String> {
    let pack = open_pack(data_dir, path.trim(), filters)?;
    let rows = pick(&pack, min, max, theme, opening, limit).map_err(|e| format!("Can't read the puzzle pack: {e}"))?;
    Ok(rows.iter().filter_map(|l| parse(l)).collect())
}

fn count_openings(pack: &Path) -> std::io::Result<Vec<(String, u32)>> {
    let mut file = File::open(pack)?;
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for block in read_index(&mut file)? {
        let mut data = vec![0; block.len as usize];
        file.seek(SeekFrom::Start(block.offset))?;
        file.read_exact(&mut data)?;
        for line in String::from_utf8_lossy(&zstd::decode_all(data.as_slice())?).lines() {
            let cols: Vec<&str> = line.split(',').collect();
            if let Some(name) = family(&cols) {
                *counts.entry(name).or_default() += 1;
            }
        }
    }
    Ok(counts.into_iter().collect())
}

#[tauri::command(async)]
pub fn list_openings(app: tauri::AppHandle, path: String, filters: Filters) -> Result<Vec<(String, u32)>, String> {
    use tauri::Manager;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let pack = open_pack(&data_dir, path.trim(), filters)?;
    count_openings(&pack).map_err(|e| format!("Can't read the puzzle pack: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = "00008,r6k/pp2r2p/4Rp1Q/3p4/8/1N1P2R1/PqP2bPP/7K b - - 0 24,f2g3 e6e7 b2b1 b3c1 b1c1 h6c1,1853,76,95,8000,crushing long,https://lichess.org/787zsVup/black#48,";

    #[test]
    fn skips_the_opponent_move() {
        let p = parse(ROW).unwrap();
        assert_eq!(p.ucis[0], "e6e7");
        assert_eq!(p.setup, "f2g3");
        assert!(p.start.ends_with("b - - 0 24"));
        assert_eq!(p.ucis.len(), 5);
        assert_eq!(p.fens.len(), 5);
        assert_eq!(p.themes, ["crushing", "long"]);
    }

    #[test]
    fn filters_by_opening_family() {
        let row = format!("{ROW}Italian_Game Italian_Game_Two_Knights");
        assert!(matches(&row, 1800, 1900, "", "Italian Game"));
        assert!(!matches(&row, 1800, 1900, "", "Italian Game Two Knights"));
        assert!(!matches(ROW, 1800, 1900, "", "Italian Game"));
    }

    #[test]
    fn filters_by_rating_and_theme() {
        assert!(matches(ROW, 1800, 1900, "long", ""));
        assert!(!matches(ROW, 1900, 2000, "", ""));
        assert!(!matches(ROW, 1800, 1900, "lon", ""));
    }

    #[test]
    fn drops_unpopular_and_rarely_played() {
        let keeps = |row: &str| worth_keeping(&row.split(',').collect::<Vec<_>>(), Filters::default());
        assert!(keeps(ROW));
        assert!(!keeps(&ROW.replace(",95,8000,", ",89,8000,")));
        assert!(!keeps(&ROW.replace(",95,8000,", ",95,999,")));
        assert!(keeps("id,fen,moves,1500"));
    }

    #[test]
    fn caps_each_rating_bucket() {
        let dir = std::env::temp_dir().join(format!("puzzlecap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (source, pack) = (dir.join("db.csv"), dir.join("db.pack"));
        fs::write(&source, format!("{ROW}\n").repeat(11)).unwrap();
        build_pack(&source, &pack, Filters { per_band: 10, ..Filters::default() }).unwrap();
        let all = pick(&pack, 1800, 1899, "", "", usize::MAX).unwrap();
        assert_eq!(all.len(), 10);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn converts_zst_and_loads_from_the_pack() {
        let dir = std::env::temp_dir().join(format!("puzzlepack-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("db.csv.zst");
        let csv = format!("PuzzleId,FEN,Moves,Rating\n{}", format!("{ROW}\n").repeat(3000));
        fs::write(&source, zstd::encode_all(csv.as_bytes(), 3).unwrap()).unwrap();
        let path = source.to_string_lossy().into_owned();
        let data = dir.join("data");
        assert_eq!(load_from(&data, &path, 1800, 1900, "long", "", 50, Filters::default()).unwrap().len(), 50);
        assert!(data.join("db.pack").exists());
        assert!(!dir.join("db.pack").exists());
        let kept = pick(&data.join("db.pack"), 1800, 1900, "", "", 1).unwrap();
        assert_eq!(kept, [ROW]);
        let strict = Filters { plays: 9000, ..Filters::default() };
        assert!(load_from(&data, &path, 1800, 1900, "", "", 1, strict).is_err());
        let narrow = Filters { per_band: 10, ..Filters::default() };
        assert_eq!(load_from(&data, &path, 1800, 1900, "", "", 50, narrow).unwrap().len(), 10);
        assert_eq!(import_name(&source).unwrap(), "puzzles.csv.zst");
        assert_eq!(import_name(&data.join("db.pack")).unwrap(), "puzzles.pack");
        fs::remove_file(&source).unwrap();
        assert!(load_from(&data, &path, 100, 200, "", "", 50, Filters::default()).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
