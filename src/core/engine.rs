// Logic based on board operations with arrays representaitons.
// Contains functions which calculate position in board, detect last move,
// transform data to stockfish format etc.
use std::io::Write;

use crate::utils::error::{CheatessError, CheatessResult};
pub use crate::utils::printer::{
    AnyBoard, BlackView, DefaultPrinter, PrettyPrinter, Printer, View, WhiteView,
};

pub struct Board<P: Printer, V: View> {
    pub raw: [[char; 8]; 8],
    printer: std::marker::PhantomData<(P, V)>,
}

impl<P: Printer + Sync + Send, V: View + Sync + Send> AnyBoard for Board<P, V> {
    fn print(&self, writer: &mut dyn Write) {
        Board::print(self, writer);
    }
    fn raw(&self) -> &[[char; 8]; 8] {
        &self.raw
    }
}

impl<P: Printer, V: View> Board<P, V> {
    pub fn new(data: [[char; 8]; 8]) -> Self {
        Board {
            raw: data,
            printer: std::marker::PhantomData,
        }
    }

    pub const fn default_white() -> Self {
        Board {
            raw: [
                ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
                ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
                ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R'],
            ],
            printer: std::marker::PhantomData,
        }
    }

    pub const fn default_black() -> Self {
        Board {
            raw: [
                ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
                ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
                ['r', 'n', 'b', 'k', 'q', 'b', 'n', 'r'],
            ],
            printer: std::marker::PhantomData,
        }
    }

    pub fn print<W: Write + ?Sized>(&self, writer: &mut W) {
        let transposed_board: Vec<Vec<_>> = (0..8)
            .map(|row| (0..8).map(|col| self.raw[row][col]).collect())
            .collect();

        write!(writer, "    ").unwrap();
        for j in 0..8 {
            let col = V::col(j);
            let letter = (b'a' + col as u8) as char;
            write!(writer, " {letter}  ").unwrap();
        }
        writeln!(writer).unwrap();
        writeln!(writer, "  +---+---+---+---+---+---+---+---+").unwrap();

        for (i, row) in transposed_board.iter().enumerate() {
            let _row_idx = V::row(i);
            write!(writer, "{} |", 8 - _row_idx).unwrap();
            for col in row.iter() {
                let p = P::print_piece(*col);
                let space = if p.is_empty() { "  " } else { " " };
                write!(writer, " {p}{space}|").unwrap();
            }

            writeln!(writer, " {}", 8 - _row_idx).unwrap();
            writeln!(writer, "  +---+---+---+---+---+---+---+---+").unwrap();
        }
        write!(writer, "    ").unwrap();

        for j in 0..8 {
            let col = V::col(j);
            let letter = (b'a' + col as u8) as char;
            write!(writer, " {letter}  ").unwrap();
        }
        writeln!(writer).unwrap();
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, PartialEq, Copy, Clone)]
pub enum Color {
    White,
    Black,
}

pub fn create_board_default<P: Printer + 'static + Send + Sync>(
    player_color: &Color,
) -> Box<dyn AnyBoard + Send + Sync> {
    match player_color {
        Color::White => Box::new(Board::<P, WhiteView>::default_white()),
        Color::Black => Box::new(Board::<P, BlackView>::default_black()),
    }
}

pub fn create_board_from_data<P: Printer + 'static + Send + Sync>(
    data: [[char; 8]; 8],
    player_color: &Color,
) -> Box<dyn AnyBoard + Send + Sync> {
    match player_color {
        Color::White => Box::new(Board::<P, WhiteView>::new(data)),
        Color::Black => Box::new(Board::<P, BlackView>::new(data)),
    }
}

// Insert piece to array board, based on top left position.
pub fn register_piece(
    point: (i32, i32),
    board_size: (i32, i32),
    piece: char,
    board: &mut [[char; 8]; 8],
) -> CheatessResult<()> {
    let tile_width = board_size.0 / 8;
    let tile_height = board_size.1 / 8;

    let row = (point.1 / tile_height).clamp(0, 7) as usize;
    let col = (point.0 / tile_width).clamp(0, 7) as usize;

    board[col][row] = piece;
    Ok(())
}

// Change (x,y) coordiantes to string position representation.
fn coords_to_position(row: usize, col: usize, player_color: &Color) -> String {
    if player_color == &Color::White {
        let file = (b'a' + col as u8) as char;
        let rank = (8 - row).to_string();
        format!("{file}{rank}")
    } else {
        let file = (b'h' - col as u8) as char;
        let rank = (row + 1).to_string();
        format!("{file}{rank}")
    }
}

#[derive(Debug)]
pub struct DiffSquare {
    row: usize,
    col: usize,
    piece_before: char,
    piece_after: char,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, PartialEq)]
pub enum MoveType {
    Forward,
    Capture,
    Promotion,
    PromotionCapture,
    EnPassant,
    Castle,
    Unknown,
}

pub fn get_coords_moved_pieces(
    before: &[[char; 8]; 8],
    after: &[[char; 8]; 8],
) -> CheatessResult<Vec<DiffSquare>> {
    static MAX_MOVES: usize = 4;
    let mut changes: Vec<DiffSquare> = Vec::with_capacity(MAX_MOVES);

    for row in 0..8 {
        for col in 0..8 {
            if before[row][col] != after[row][col] {
                if changes.len() >= MAX_MOVES {
                    return Err(CheatessError::TooManyPositionChanges);
                }
                changes.push(DiffSquare {
                    row,
                    col,
                    piece_before: before[row][col],
                    piece_after: after[row][col],
                })
            }
        }
    }
    Ok(changes)
}

pub fn detect_move(
    before: &[[char; 8]; 8],
    after: &[[char; 8]; 8],
    player_color: &Color,
) -> CheatessResult<(String, MoveType)> {
    let changed_moves = get_coords_moved_pieces(before, after)?;
    log::trace!("Coordinates of moved pieces: {changed_moves:?}");

    match changed_moves.len() {
        2 => {
            let source = changed_moves
                .iter()
                .find(|diff| diff.piece_before != ' ' && diff.piece_after == ' ');
            let target = changed_moves
                .iter()
                .find(|diff| diff.piece_before == ' ' && diff.piece_after != ' ');

            if let (Some(source), Some(target)) = (source, target) {
                let move_type = if target.piece_after == source.piece_before {
                    MoveType::Forward
                } else {
                    MoveType::Promotion
                };
                let x = coords_to_position(source.row, source.col, player_color);
                let y = coords_to_position(target.row, target.col, player_color);
                return Ok((format!("{x}{y}"), move_type));
            }

            let source = changed_moves
                .iter()
                .find(|diff| diff.piece_before != ' ' && diff.piece_after == ' ');
            let target = changed_moves.iter().find(|diff| {
                diff.piece_before != ' '
                    && diff.piece_after != ' '
                    && diff.piece_after != diff.piece_before
            });

            if let (Some(source), Some(target)) = (source, target) {
                let move_type = if target.piece_after == source.piece_before {
                    MoveType::Capture
                } else if source.piece_before.eq_ignore_ascii_case(&'P') {
                    MoveType::PromotionCapture
                } else {
                    return Err(CheatessError::NoMoveDetected);
                };

                let x = coords_to_position(source.row, source.col, player_color);
                let y = coords_to_position(target.row, target.col, player_color);
                if move_type == MoveType::PromotionCapture {
                    let promoted = target.piece_after.to_lowercase().collect::<String>();
                    return Ok((format!("{x}{y}{promoted}"), move_type));
                }
                return Ok((format!("{x}{y}"), move_type));
            }

            Err(CheatessError::NoMoveDetected)
        }

        3 => {
            let target = changed_moves.iter().find(|diff| {
                diff.piece_before == ' ' && (diff.piece_after == 'P' || diff.piece_after == 'p')
            });

            let source = target.and_then(|target| {
                changed_moves.iter().find(|diff| {
                    diff.piece_before == target.piece_after
                        && diff.piece_after == ' '
                        && diff.row.abs_diff(target.row) == 1
                        && diff.col.abs_diff(target.col) == 1
                })
            });

            let captured = match (target, source) {
                (Some(target), Some(source)) => changed_moves.iter().find(|diff| {
                    diff.row == source.row
                        && diff.col == target.col
                        && diff.piece_before != ' '
                        && diff.piece_after == ' '
                        && diff.piece_before.to_ascii_lowercase()
                            != target.piece_after.to_ascii_lowercase()
                }),
                _ => None,
            };

            if let (Some(source), Some(target), Some(_captured)) = (source, target, captured) {
                let x = coords_to_position(source.row, source.col, player_color);
                let y = coords_to_position(target.row, target.col, player_color);
                return Ok((format!("{x}{y}"), MoveType::EnPassant));
            }

            Err(CheatessError::NoMoveDetected)
        }

        4 => {
            let king_targets: Vec<_> = changed_moves
                .iter()
                .filter(|diff| {
                    diff.piece_before == ' ' && (diff.piece_after == 'K' || diff.piece_after == 'k')
                })
                .collect();
            let king_sources: Vec<_> = changed_moves
                .iter()
                .filter(|diff| {
                    diff.piece_after == ' '
                        && (diff.piece_before == 'K' || diff.piece_before == 'k')
                })
                .collect();

            if king_targets.len() == 1 && king_sources.len() == 1 {
                let source = king_sources[0];
                let target = king_targets[0];
                if source.row == target.row && source.col.abs_diff(target.col) == 2 {
                    let x = coords_to_position(source.row, source.col, player_color);
                    let y = coords_to_position(target.row, target.col, player_color);
                    return Ok((format!("{x}{y}"), MoveType::Castle));
                }
            }

            Err(CheatessError::NoMoveDetected)
        }

        x => Err(CheatessError::InvalidAmountOfMoves(x)),
    }
}

pub fn detect_move_from_changed_squares(
    before: &[[char; 8]; 8],
    changed_squares: &[(usize, usize)],
    player_color: &Color,
) -> CheatessResult<(String, MoveType)> {
    if changed_squares.len() < 2 || changed_squares.len() > 4 {
        return Err(CheatessError::InvalidAmountOfMoves(changed_squares.len()));
    }

    for (source_index, &source) in changed_squares.iter().enumerate() {
        let piece = before[source.0][source.1];
        if piece == ' ' {
            continue;
        }

        for (destination_index, &destination) in changed_squares.iter().enumerate() {
            if source_index == destination_index {
                continue;
            }

            let mut after = *before;
            after[source.0][source.1] = ' ';
            after[destination.0][destination.1] = piece;

            if let Ok(result) = detect_move(before, &after, player_color) {
                return Ok(result);
            }
        }
    }

    Err(CheatessError::NoMoveDetected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::printer::DefaultPrinter;
    use rstest::{fixture, rstest};

    #[fixture]
    fn empty_board() -> [[char; 8]; 8] {
        [[' '; 8]; 8]
    }

    #[rstest]
    #[case(Color::White,[
                ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
                ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
                ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R']
            ])]
    #[case(Color::Black,            [
                ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
                ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
                ['r', 'n', 'b', 'k', 'q', 'b', 'n', 'r']
            ])]
    fn check_create_board_default(#[case] player_color: Color, #[case] result: [[char; 8]; 8]) {
        let board = create_board_default::<DefaultPrinter>(&player_color);
        assert_eq!(*board.raw(), result);
    }

    #[rstest]
    #[case((0,0),(800,800),(0,0))] //top left piece
    #[case((0,315),(360,360),(0,7))] //top right piece
    #[case((315,0),(360,360),(7,0))] //bottom left piece
    #[case((700,700),(800,800),(7,7))] //bottom right piece
    #[case((180,135),(360,360),(4,3))] //d4 piece

    fn register_piece_correct_insert(
        #[case] point: (i32, i32),
        #[case] board_width_height: (i32, i32),
        #[case] result_row_col: (usize, usize),
        mut empty_board: [[char; 8]; 8],
    ) {
        assert!(register_piece(point, board_width_height, 'X', &mut empty_board).is_ok());
        assert_eq!(empty_board[result_row_col.0][result_row_col.1], 'X');
    }

    #[rstest]
    #[case(0, 0,"a8".to_string(), Color::White)]
    #[case(0, 7,"h8".to_string(), Color::White)]
    #[case(7, 0,"a1".to_string(), Color::White)]
    #[case(7, 7,"h1".to_string(), Color::White)]
    #[case(4, 4,"e4".to_string(), Color::White)]
    #[case(3, 6,"g5".to_string(), Color::White)]
    #[case(0, 0,"h1".to_string(), Color::Black)]
    #[case(0, 7,"a1".to_string(), Color::Black)]
    #[case(7, 0,"h8".to_string(), Color::Black)]
    #[case(7, 7,"a8".to_string(), Color::Black)]
    #[case(4, 4,"d5".to_string(), Color::Black)]
    #[case(3, 6,"b4".to_string(), Color::Black)]
    fn correct_change_coords_to_position(
        #[case] row: usize,
        #[case] col: usize,
        #[case] pos: String,
        #[case] player_color: Color,
    ) {
        let result = coords_to_position(row, col, &player_color);

        assert_eq!(result, pos);
    }

    #[rstest]
    #[case([
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', 'P', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', ' ', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R'],
    ],"e2e4".to_string(),Color::White)]
    #[case([
        ['r', ' ', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', 'n', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R'],
    ],"b8c6".to_string(),Color::White)]
    #[case([
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', 'n', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', ' ', 'b', 'k', 'q', 'b', 'n', 'r'],
    ],"g8f6".to_string(),Color::Black)]
    fn detect_move_forward(
        #[case] after_move: [[char; 8]; 8],
        #[case] _move: String,
        #[case] player_color: Color,
    ) {
        let init_raw: [[char; 8]; 8] = match player_color {
            Color::White => Board::<DefaultPrinter, WhiteView>::default_white().raw,
            Color::Black => Board::<DefaultPrinter, BlackView>::default_black().raw,
        };
        let result = detect_move(&init_raw, &after_move, &player_color);

        assert!(result.is_ok());

        let (result_move, move_type) = result.unwrap();
        assert_eq!(result_move, _move);
        assert_eq!(move_type, MoveType::Forward);
    }

    #[rstest]
    #[case([
        ['r', 'n', 'b', ' ', 'k', 'b', 'n', 'r'],
        ['p', 'p', ' ', 'P', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', 'P', ' ', ' ', ' ', ' ', 'N', ' '],
        [' ', ' ', 'p', ' ', 'P', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', ' ', 'P', ' ', ' ', 'P', ' ', 'P'],
        ['R', 'N', ' ', 'Q', 'K', 'B', 'N', 'R'],
    ],[
        ['r', 'n', 'Q', ' ', 'k', 'b', 'n', 'r'],
        ['p', 'p', ' ', ' ', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', 'P', ' ', ' ', ' ', ' ', 'N', ' '],
        [' ', ' ', 'p', ' ', 'P', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', ' ', 'P', ' ', ' ', 'P', ' ', 'P'],
        ['R', 'N', ' ', 'Q', 'K', 'B', 'N', 'R'],
    ],"d7c8q".to_string(), Color::White)]
    #[case([
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', 'P', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', 'n', 'b', ' ', 'q', 'k', 'n', 'r'],
    ],[
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', 'P', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', 'n', 'b', ' ', 'q', 'k', 'n', 'r'],
    ],"f2g1q".to_string(),Color::Black)]
    fn detect_move_promotion_with_capture(
        #[case] before_move: [[char; 8]; 8],
        #[case] after_move: [[char; 8]; 8],
        #[case] _move: String,
        #[case] player_color: Color,
    ) {
        let result = detect_move(&before_move, &after_move, &player_color);

        assert!(result.is_ok());

        let (result_move, move_type) = result.unwrap();
        assert_eq!(result_move, _move);
        assert_eq!(move_type, MoveType::PromotionCapture);
    }

    #[rstest]
    #[case([
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', ' ', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', 'P', 'p', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', ' ', 'P', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R'],
    ],[
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', ' ', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', 'P', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', ' ', 'P', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', 'K', 'B', 'N', 'R'],
    ],"d5e6".to_string(), Color::White)]
    #[case([
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', ' ', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', 'P', 'p', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', ' ', 'p'],
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r']
    ],[
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', ' ', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', 'p', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', ' ', 'p'],
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r']
    ],"b4c3".to_string(),Color::Black)]
    fn detect_move_en_passant(
        #[case] before_move: [[char; 8]; 8],
        #[case] after_move: [[char; 8]; 8],
        #[case] _move: String,
        #[case] player_color: Color,
    ) {
        let result = detect_move(&before_move, &after_move, &player_color);

        assert!(result.is_ok());

        let (result_move, move_type) = result.unwrap();
        assert_eq!(result_move, _move);
        assert_eq!(move_type, MoveType::EnPassant);
    }

    #[rstest]
    #[case([
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', 'K', ' ', ' ', 'R'],
    ],[
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        ['R', 'N', 'B', 'Q', ' ', 'R', 'K', ' '],
    ],"e1g1".to_string(), Color::White)]
    #[case([
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        ['R', ' ', ' ', ' ', 'K', 'B', 'N', 'R'],
    ],[
        ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['P', 'P', 'P', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', 'K', 'R', ' ', 'B', 'N', 'R'],
    ],"e1c1".to_string(),Color::White)]
    #[case([
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', ' ', ' ', 'k', 'q', 'b', 'n', 'r']
    ],[
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        [' ', 'k', 'r', ' ', 'q', 'b', 'n', 'r']
    ],"e8g8".to_string(), Color::Black)]
    #[case([
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', 'n', 'b', 'k', ' ', ' ', ' ', 'r']
    ],[
        ['R', 'N', 'B', 'K', 'Q', 'B', 'N', 'R'],
        ['P', 'P', 'p', 'P', 'P', 'P', 'P', 'P'],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        [' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
        ['p', 'p', 'p', 'p', 'p', 'p', 'p', 'p'],
        ['r', 'n', 'b', ' ', 'r', 'k', ' ', ' ']
    ],"e8c8".to_string(),Color::Black)]
    fn detect_move_castle(
        #[case] before_move: [[char; 8]; 8],
        #[case] after_move: [[char; 8]; 8],
        #[case] _move: String,
        #[case] player_color: Color,
    ) {
        let result = detect_move(&before_move, &after_move, &player_color);

        let (result_move, move_type) = result.unwrap();
        assert_eq!(result_move, _move);
        assert_eq!(move_type, MoveType::Castle);
    }

    #[rstest]
    fn show_board_with_pieces() {
        let mut buf = Vec::new();
        let board = Board::<PrettyPrinter, BlackView>::default_black();
        board.print(&mut buf);

        let output = String::from_utf8(buf).unwrap();

        let predicted = "     h   g   f   e   d   c   b   a  
  +---+---+---+---+---+---+---+---+
1 | ♖ | ♘ | ♗ | ♔ | ♕ | ♗ | ♘ | ♖ | 1
  +---+---+---+---+---+---+---+---+
2 | ♙ | ♙ | ♙ | ♙ | ♙ | ♙ | ♙ | ♙ | 2
  +---+---+---+---+---+---+---+---+
3 |   |   |   |   |   |   |   |   | 3
  +---+---+---+---+---+---+---+---+
4 |   |   |   |   |   |   |   |   | 4
  +---+---+---+---+---+---+---+---+
5 |   |   |   |   |   |   |   |   | 5
  +---+---+---+---+---+---+---+---+
6 |   |   |   |   |   |   |   |   | 6
  +---+---+---+---+---+---+---+---+
7 | ♟ | ♟ | ♟ | ♟ | ♟ | ♟ | ♟ | ♟ | 7
  +---+---+---+---+---+---+---+---+
8 | ♜ | ♞ | ♝ | ♚ | ♛ | ♝ | ♞ | ♜ | 8
  +---+---+---+---+---+---+---+---+
     h   g   f   e   d   c   b   a  \n"
            .to_string();
        assert_eq!(output, predicted);
    }

    #[rstest]
    fn show_board_with_letters() {
        let mut buf = Vec::new();
        let board = Board::<DefaultPrinter, WhiteView>::default_white();
        board.print(&mut buf);

        let output = String::from_utf8(buf).unwrap();
        let predicted = "     a   b   c   d   e   f   g   h  
  +---+---+---+---+---+---+---+---+
8 | r | n | b | q | k | b | n | r | 8
  +---+---+---+---+---+---+---+---+
7 | p | p | p | p | p | p | p | p | 7
  +---+---+---+---+---+---+---+---+
6 |   |   |   |   |   |   |   |   | 6
  +---+---+---+---+---+---+---+---+
5 |   |   |   |   |   |   |   |   | 5
  +---+---+---+---+---+---+---+---+
4 |   |   |   |   |   |   |   |   | 4
  +---+---+---+---+---+---+---+---+
3 |   |   |   |   |   |   |   |   | 3
  +---+---+---+---+---+---+---+---+
2 | P | P | P | P | P | P | P | P | 2
  +---+---+---+---+---+---+---+---+
1 | R | N | B | Q | K | B | N | R | 1
  +---+---+---+---+---+---+---+---+
     a   b   c   d   e   f   g   h  \n";

        assert_eq!(output, predicted);
    }
}
