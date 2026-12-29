use opencv::prelude::*;
use pinray::{
    CaptureEvent, CaptureSession, PinrayError, PixelFormat, SourceId, VideoCaptureTarget,
};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

mod core;
mod utils;

const BOARD_QUEUE_MAX: usize = 30;
const IDLE_REANALYSIS_INTERVAL: Duration = Duration::from_secs(1);

struct CapturedBoard {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

fn main() -> utils::error::CheatessResult<()> {
    let env_args: Vec<String> = std::env::args().collect();
    let args = utils::parser::parse_args_from(env_args);

    utils::logger::init_stdout(args.verbose.log_level_filter());
    match args.mode {
        utils::parser::Mode::Game => game(args),
        utils::parser::Mode::Test => config_mode(args),
    }
}

fn game(args: utils::parser::CheatessArgs) -> utils::error::CheatessResult<()> {
    clear_screen();

    let mut sf = core::stockfish::Stockfish::new(&args.stockfish.path, args.stockfish.depth);
    sf.set_config(
        &args.stockfish.elo.to_string(),
        &args.stockfish.skill.to_string(),
        &args.stockfish.hash.to_string(),
        &args.stockfish.pv.to_string(),
    )?;

    let mut session = CaptureSession::builder()
        .video_target(VideoCaptureTarget::Display(SourceId::new("auto")))
        .pixel_format(PixelFormat::Bgra8888)
        .frame_rate(Some(30))
        .build()?;

    log::info!("Screen capture backend: {:?}", session.backend_info().kind);
    session.start()?;

    let raw_gray = loop {
        match session.next_event(Some(Duration::from_secs(5))) {
            Ok(CaptureEvent::Video(frame)) => {
                if let Some(bytes) = frame.to_tight_bytes() {
                    break core::procimg::bgra_bytes_to_gray_mat(
                        frame.width,
                        frame.height,
                        &bytes,
                    )?;
                }
            }
            Ok(CaptureEvent::Gap(gap)) => log::warn!("Capture gap: {:?}", gap.reason),
            Ok(CaptureEvent::End) => return Ok(()),
            Ok(CaptureEvent::Audio(_)) => {}
            Err(PinrayError::Timeout(_)) => continue,
            Err(error) => return Err(error.into()),
        }
    };

    let coords = core::procimg::get_board_region(&raw_gray)?;
    let board = core::procimg::crop_mat(&raw_gray, &coords)?;
    let player_color = core::procimg::detect_player_color(&board)?;
    log::info!("Detected player color: {player_color:?}");

    let base_board: Box<dyn core::engine::AnyBoard> = if args.engine.pretty {
        core::engine::create_board_default::<core::engine::PrettyPrinter>(&player_color)
    } else {
        core::engine::create_board_default::<core::engine::DefaultPrinter>(&player_color)
    };
    base_board.print(&mut io::stdout());

    let pieces = core::procimg::extract_pieces(
        &board,
        args.proc_image.margin,
        args.proc_image.extract_piece_threshold,
        &player_color,
    )?
    .into_iter()
    .map(|(c, mat)| (c, Arc::new(mat)))
    .collect();

    let initial_raw_board = core::procimg::find_all_pieces(
        &board,
        &pieces,
        args.proc_image.piece_threshold,
        args.proc_image.board_threshold,
    )?;

    clear_screen();
    let initial_summaries = sf.summary(args.stockfish.pv)?;
    print_game_view(base_board.as_ref(), &initial_summaries);

    let queue = Arc::new((Mutex::new(VecDeque::<CapturedBoard>::new()), Condvar::new()));
    let capture_queue = Arc::clone(&queue);
    let should_stop = Arc::new(AtomicBool::new(false));
    let capture_stop = Arc::clone(&should_stop);

    let producer_coords = coords;
    let producer_difference_level = args.proc_image.difference_level;
    let capture_error = Arc::new(Mutex::new(None::<String>));
    let capture_error_writer = Arc::clone(&capture_error);

    thread::spawn(move || {
        let mut last_board: Option<opencv::core::Mat> = None;

        while !capture_stop.load(Ordering::Acquire) {
            match session.next_event(Some(Duration::from_millis(100))) {
                Ok(CaptureEvent::Video(frame)) => {
                    let Some(bytes) = frame.to_tight_bytes() else {
                        continue;
                    };

                    let raw_gray = match core::procimg::bgra_bytes_to_gray_mat(
                        frame.width,
                        frame.height,
                        &bytes,
                    ) {
                        Ok(mat) => mat,
                        Err(error) => {
                            *capture_error_writer.lock().unwrap() = Some(error.to_string());
                            break;
                        }
                    };
                    let gray_board = match core::procimg::crop_mat(&raw_gray, &producer_coords) {
                        Ok(mat) => mat,
                        Err(error) => {
                            *capture_error_writer.lock().unwrap() = Some(error.to_string());
                            break;
                        }
                    };

                    let changed = match &last_board {
                        Some(previous) => core::procimg::are_images_different(
                            previous,
                            &gray_board,
                            producer_difference_level,
                        )
                        .unwrap_or(false),
                        None => true,
                    };

                    if !changed {
                        continue;
                    }

                    last_board = gray_board.try_clone().ok();
                    let Ok(board_bytes) = gray_board.data_bytes().map(|data| data.to_vec()) else {
                        continue;
                    };

                    let (lock, cvar) = &*capture_queue;
                    let mut pending = lock.lock().unwrap();
                    pending.push_back(CapturedBoard {
                        width: gray_board.cols() as u32,
                        height: gray_board.rows() as u32,
                        bytes: board_bytes,
                    });
                    while pending.len() > BOARD_QUEUE_MAX {
                        pending.pop_front();
                    }
                    cvar.notify_one();
                }
                Ok(CaptureEvent::Gap(gap)) => log::warn!("Capture gap: {:?}", gap.reason),
                Ok(CaptureEvent::End) => break,
                Ok(CaptureEvent::Audio(_)) => {}
                Err(PinrayError::Timeout(_)) => continue,
                Err(error) => {
                    *capture_error_writer.lock().unwrap() = Some(error.to_string());
                    break;
                }
            }
        }

        let _ = session.stop();
    });

    let mut seen_raw_board = initial_raw_board;
    let mut prev_board_arr = base_board;
    let mut prev_board_mat = board;

    loop {
        if let Some(error) = capture_error.lock().unwrap().clone() {
            should_stop.store(true, Ordering::Release);
            return Err(utils::error::CheatessError::PinrayError(
                PinrayError::Platform(error),
            ));
        }

        let (frame, idle_timeout) = {
            let (lock, cvar) = &*queue;
            let mut pending = lock.lock().unwrap();
            let mut idle_timeout = false;

            while pending.is_empty() && !should_stop.load(Ordering::Acquire) {
                let (guard, wait_result) = cvar
                    .wait_timeout(pending, IDLE_REANALYSIS_INTERVAL)
                    .unwrap();
                pending = guard;

                if wait_result.timed_out() {
                    idle_timeout = true;
                    break;
                }
            }

            (pending.pop_front(), idle_timeout)
        };

        if should_stop.load(Ordering::Acquire) {
            return Ok(());
        }

        if idle_timeout {
            let summaries = sf.summary(args.stockfish.pv)?;
            print_game_view(prev_board_arr.as_ref(), &summaries);
            continue;
        }

        let Some(frame) = frame else {
            continue;
        };

        let start = Instant::now();
        let gray_board = core::procimg::gray_bytes_to_mat(frame.width, frame.height, &frame.bytes)?;
        let new_raw_board = core::procimg::find_all_pieces(
            &gray_board,
            &pieces,
            args.proc_image.piece_threshold,
            args.proc_image.board_threshold,
        )?;

        log::trace!("Pieces detection: {:?}", start.elapsed());

        if new_raw_board == seen_raw_board {
            continue;
        }

        let detected_move = match core::engine::detect_move(
            prev_board_arr.raw(),
            &new_raw_board,
            &player_color,
        ) {
            Ok(result) => Ok(result),
            Err(template_error) => {
                let changed_squares = core::procimg::get_changed_board_squares(
                    &prev_board_mat,
                    &gray_board,
                    args.proc_image.difference_level,
                )?;

                log::debug!(
                    "Template move failed: {template_error}; changed squares: {changed_squares:?}; detected position: {}",
                    utils::printer::raw_board_to_string(&new_raw_board)
                );

                core::engine::detect_move_from_changed_squares(
                    prev_board_arr.raw(),
                    &changed_squares,
                    &player_color,
                )
            }
        };

        match detected_move {
            Ok((mv, mv_type)) => {
                log::info!("Detected move: {mv:?} [{mv_type:?}]");
                sf.make_move(vec![mv])?;

                clear_screen();

                let curr_board: Box<dyn core::engine::AnyBoard> = if args.engine.pretty {
                    core::engine::create_board_from_data::<core::engine::PrettyPrinter>(
                        new_raw_board,
                        &player_color,
                    )
                } else {
                    core::engine::create_board_from_data::<core::engine::DefaultPrinter>(
                        new_raw_board,
                        &player_color,
                    )
                };
                // Remove direct board printing now handled by print_game_view.

                let summaries = sf.summary(args.stockfish.pv)?;
                print_game_view(curr_board.as_ref(), &summaries);

                log::debug!("Cycle time: {:?}", start.elapsed());
                seen_raw_board = new_raw_board;
                prev_board_mat = gray_board;
                prev_board_arr = curr_board;
            }
            Err(error) => {
                log::debug!("Ignoring invalid position: {error}");
            }
        }
    }
}

fn config_mode(_args: utils::parser::CheatessArgs) -> utils::error::CheatessResult<()> {
    log::info!("Realtime capture mode is used by the game mode.");
    Ok(())
}

fn clear_screen() {
    print!("\x1B[2J\x1B[H");
}

fn format_moves(moves: &[String]) -> String {
    moves
        .chunks(2)
        .enumerate()
        .map(|(i, chunk)| {
            let m1 = chunk.first().cloned().unwrap_or_default();
            let m2 = chunk.get(1).cloned().unwrap_or_default();
            format!("{}. {} {}", i + 1, m1, m2)
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn print_game_view(board: &dyn core::engine::AnyBoard, summaries: &[core::stockfish::Summary]) {
    clear_screen();
    let mut stdout = io::stdout();
    board.print(&mut stdout);
    print_stockfish_summaries(summaries);
}

fn print_stockfish_summaries(summaries: &[core::stockfish::Summary]) {
    for (i, summary) in summaries.iter().enumerate() {
        println!(
            "┌────────────── Stockfish line #{} ──────────────────\n\
             │ Evaluation : {}\n\
             │ Line       : {}\n\
             └─────────────────────────────────────────────────────",
            i + 1,
            summary.eval,
            format_moves(&summary.main_line)
        );
    }

    let _ = io::stdout().flush();
}
