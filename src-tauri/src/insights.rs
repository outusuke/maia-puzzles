use crate::engine::{Engine, MaiaInsights};
use crate::game::move_to_san;
use chess::{Board, ChessMove};
use serde::Serialize;
use std::str::FromStr;
use std::time::Duration;

const COVERAGE: f64 = 0.9;
const MAX_CANDIDATES: usize = 6;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanMove {
    pub uci: String,
    pub san: String,
    pub prob: f64,
    pub played: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanMoves {
    pub maia: MaiaInsights,
    pub moves: Vec<HumanMove>,
}

fn position_after(start_fen: &str, ucis: &[String]) -> Result<Board, String> {
    let mut board = Board::from_str(start_fen).map_err(|e| format!("invalid start FEN: {e}"))?;
    for u in ucis {
        let mv = ChessMove::from_str(u).map_err(|e| format!("bad uci '{u}': {e}"))?;
        if !board.legal(mv) {
            return Err(format!("illegal move '{u}' in game history"));
        }
        board = board.make_move_new(mv);
    }
    Ok(board)
}

pub fn human_moves(
    maia: &mut Engine,
    start_fen: &str,
    ucis: &[String],
    played: Option<&str>,
    ratings: &[u32],
    rating: u32,
) -> Result<HumanMoves, String> {
    let board = position_after(start_fen, ucis)?;
    let maia_data = maia.maia_insights(start_fen, ucis, ratings, TIMEOUT)?;

    let idx = ratings
        .iter()
        .position(|r| *r == rating)
        .ok_or_else(|| format!("rating {rating} isn't in the requested ratings"))?;
    let Some(policy) = maia_data.policies.get(idx).filter(|p| !p.is_empty()) else {
        return Ok(HumanMoves { maia: maia_data, moves: Vec::new() });
    };

    let mut ranked: Vec<(&String, f64)> = policy.iter().map(|(m, p)| (m, *p)).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut ucis_out: Vec<(String, f64)> = Vec::new();
    let mut covered = 0.0;
    for (m, p) in ranked.into_iter().take(MAX_CANDIDATES) {
        ucis_out.push((m.clone(), p));
        covered += p;
        if covered >= COVERAGE {
            break;
        }
    }
    if let Some(p) = played {
        let legal = ChessMove::from_str(p).map(|m| board.legal(m)).unwrap_or(false);
        if legal && !ucis_out.iter().any(|(m, _)| m == p) {
            ucis_out.push((p.to_string(), policy.get(p).copied().unwrap_or(0.0)));
        }
    }

    let moves = ucis_out
        .into_iter()
        .filter_map(|(uci, prob)| {
            let mv = ChessMove::from_str(&uci).ok()?;
            Some(HumanMove {
                san: move_to_san(&board, mv),
                played: played == Some(uci.as_str()),
                uci,
                prob,
            })
        })
        .collect();

    Ok(HumanMoves { maia: maia_data, moves })
}
