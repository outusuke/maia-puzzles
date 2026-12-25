use chess::{Board, BoardStatus, ChessMove, MoveGen, Piece, Square};
use std::str::FromStr;

pub fn move_to_san(board: &Board, mv: ChessMove) -> String {
    let from = mv.get_source();
    let to = mv.get_dest();
    let piece = board.piece_on(from).unwrap_or(Piece::Pawn);

    if piece == Piece::King {
        let file_delta = (to.get_file().to_index() as i8) - (from.get_file().to_index() as i8);
        if file_delta == 2 {
            return with_check_suffix(board, mv, "O-O".to_string());
        } else if file_delta == -2 {
            return with_check_suffix(board, mv, "O-O-O".to_string());
        }
    }

    let is_en_passant =
        piece == Piece::Pawn && from.get_file() != to.get_file() && board.piece_on(to).is_none();
    let is_capture = board.piece_on(to).is_some() || is_en_passant;

    let piece_letter = match piece {
        Piece::Pawn => "",
        Piece::Knight => "N",
        Piece::Bishop => "B",
        Piece::Rook => "R",
        Piece::Queen => "Q",
        Piece::King => "K",
    };

    let mut san = String::new();
    if piece == Piece::Pawn {
        if is_capture {
            san.push(file_char(from));
            san.push('x');
        }
    } else {
        san.push_str(piece_letter);
        san.push_str(&disambiguation(board, mv, piece));
        if is_capture {
            san.push('x');
        }
    }
    san.push_str(&to.to_string());

    if let Some(promo) = mv.get_promotion() {
        san.push('=');
        san.push_str(match promo {
            Piece::Queen => "Q",
            Piece::Rook => "R",
            Piece::Bishop => "B",
            Piece::Knight => "N",
            _ => "Q",
        });
    }

    with_check_suffix(board, mv, san)
}

fn disambiguation(board: &Board, mv: ChessMove, piece: Piece) -> String {
    let from = mv.get_source();
    let to = mv.get_dest();
    let others: Vec<Square> = MoveGen::new_legal(board)
        .filter(|m| {
            m.get_dest() == to
                && m.get_source() != from
                && board.piece_on(m.get_source()) == Some(piece)
        })
        .map(|m| m.get_source())
        .collect();

    if others.is_empty() {
        return String::new();
    }
    let same_file = others.iter().any(|s| s.get_file() == from.get_file());
    let same_rank = others.iter().any(|s| s.get_rank() == from.get_rank());
    if !same_file {
        file_char(from).to_string()
    } else if !same_rank {
        rank_char(from).to_string()
    } else {
        format!("{}{}", file_char(from), rank_char(from))
    }
}

fn with_check_suffix(board: &Board, mv: ChessMove, mut san: String) -> String {
    let after = board.make_move_new(mv);
    if after.checkers().popcnt() > 0 {
        if after.status() == BoardStatus::Checkmate {
            san.push('#');
        } else {
            san.push('+');
        }
    }
    san
}

fn file_char(sq: Square) -> char {
    (b'a' + sq.get_file().to_index() as u8) as char
}
fn rank_char(sq: Square) -> char {
    (b'1' + sq.get_rank().to_index() as u8) as char
}

pub fn scratch_legal_targets(fen: &str, from: Square) -> Result<Vec<String>, String> {
    let fen = sanitize_castle_rights(fen);
    let board = Board::from_str(&fen).map_err(|e| format!("invalid FEN: {e}"))?;
    Ok(MoveGen::new_legal(&board)
        .filter(|m| m.get_source() == from)
        .map(|m| m.get_dest().to_string())
        .collect())
}

pub fn scratch_try_move(
    fen: &str,
    from: Square,
    to: Square,
    promotion: Option<Piece>,
) -> Result<(String, String, String), String> {
    let fen = sanitize_castle_rights(fen);
    let board = Board::from_str(&fen).map_err(|e| format!("invalid FEN: {e}"))?;
    let mv = ChessMove::new(from, to, promotion);
    if !board.legal(mv) {
        return Err("illegal move".into());
    }
    let san = move_to_san(&board, mv);
    let after = board.make_move_new(mv);
    Ok((format!("{after}"), san, mv.to_string()))
}

// the chess crate rejects FENs with castling rights for a king that has moved
fn sanitize_castle_rights(fen: &str) -> String {
    let mut fields: Vec<&str> = fen.split_whitespace().collect();
    if fields.len() < 3 || fields[2] == "-" {
        return fen.to_string();
    }

    let ranks: Vec<&str> = fields[0].split('/').collect();
    if ranks.len() != 8 {
        return fen.to_string();
    }

    let king_on_e_file = |rank: &str, king_char: char| -> bool {
        let mut file = 0u8;
        for c in rank.chars() {
            match c.to_digit(10) {
                Some(skip) => file += skip as u8,
                None => {
                    if file == 4 && c == king_char {
                        return true;
                    }
                    file += 1;
                }
            }
        }
        false
    };

    let white_king_home = king_on_e_file(ranks[7], 'K');
    let black_king_home = king_on_e_file(ranks[0], 'k');

    let cleaned: String = fields[2]
        .chars()
        .filter(|c| match c {
            'K' | 'Q' => white_king_home,
            'k' | 'q' => black_king_home,
            _ => true,
        })
        .collect();

    fields[2] = if cleaned.is_empty() { "-" } else { &cleaned };
    fields.join(" ")
}

/// (SAN, UCI, FEN after) per move; stops early if the PV goes illegal, which can happen right at mate.
pub(crate) fn sanify_line(start: &Board, ucis: &[String]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut board = start.clone();
    let mut sans = Vec::new();
    let mut moves = Vec::new();
    let mut fens = Vec::new();
    for u in ucis.iter().take(8) {
        let Ok(mv) = ChessMove::from_str(u) else {
            break;
        };
        if !board.legal(mv) {
            break;
        }
        sans.push(move_to_san(&board, mv));
        moves.push(u.clone());
        board = board.make_move_new(mv);
        fens.push(format!("{board}"));
    }
    (sans, moves, fens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn san_for_common_moves() {
        let mut fen = format!("{}", Board::default());
        let mut sans = Vec::new();
        for uci in ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "e1g1"] {
            let from = Square::from_str(&uci[..2]).unwrap();
            let to = Square::from_str(&uci[2..]).unwrap();
            let (next, san, _) = scratch_try_move(&fen, from, to, None).unwrap();
            fen = next;
            sans.push(san);
        }
        assert_eq!(sans, ["e4", "e5", "Nf3", "Nc6", "Bc4", "Nf6", "O-O"]);
    }
}
