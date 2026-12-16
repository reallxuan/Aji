//! Records what Aji would see of a game in the Fox client, for the experiment in the board sync
//! design, section 8. It runs on the owner's Windows PC and saves to a folder beside itself.
//!
//! It only looks, except in the two steps that say so, where it moves Fox's window and puts it
//! back.

use std::process::ExitCode;

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("aji-sync-probe records the Fox client's window, so it runs on Windows only.");
    ExitCode::from(2)
}

#[cfg(windows)]
fn main() -> ExitCode {
    let lines = windows_only::typed_lines();
    let outcome = windows_only::run(&lines);
    if let Err(message) = &outcome {
        println!("\n{message}");
    }
    // Started by a double click, the console would close before anyone could read it. The Enter
    // comes through the same thread as every other line: that thread holds the input, and a line
    // read anew would wait for a second Enter.
    println!("\nPress Enter to close.");
    let _ = lines.recv();
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(windows)]
mod windows_only {
    use std::io::Write;
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use aji_sync::read_board;
    use aji_sync::recording::{Method, Recorder, Sample, WindowState};
    use aji_sync::title::{self, FoxTitle, GameState};
    use aji_sync::windows::{Capturer, FOX, GameWindow, Placement, find};
    use windows::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_EXTENDED_FLAGS, ENABLE_QUICK_EDIT_MODE, GetConsoleMode, GetStdHandle,
        STD_INPUT_HANDLE, SetConsoleCtrlHandler, SetConsoleMode, SetConsoleOutputCP,
    };
    use windows::core::BOOL;

    /// How often the board's own surface is copied, as Aji would.
    const EVERY: Duration = Duration::from_millis(200);
    /// The other two methods are only compared, and cost more.
    const OTHERS: u32 = 10;
    /// How long the steps without a question last.
    const ALONE: Duration = Duration::from_secs(30);

    enum Until {
        Enter,
        Time,
    }

    struct Step {
        name: &'static str,
        text: &'static str,
        until: Until,
    }

    const STEPS: [Step; 8] = [
        Step {
            name: "watch",
            text: "Watch the game as you usually do, for about 15 minutes.\nLeave Fox where you can see it.",
            until: Until::Enter,
        },
        Step {
            name: "covered",
            text: "Cover the whole Fox window with another window, such as a browser.\nWait until at least two more moves were played.",
            until: Until::Enter,
        },
        Step {
            name: "minimised",
            text: "Minimise Fox. Wait until at least two more moves were played.\nLeave Fox minimised when you press Enter.",
            until: Until::Enter,
        },
        Step {
            name: "behind",
            text: "This step runs by itself for 30 seconds.\nThe program brings Fox back behind your other windows. Please leave Fox alone.",
            until: Until::Time,
        },
        Step {
            name: "off-screen",
            text: "This step runs by itself for 30 seconds.\nThe program moves Fox off the screen, then puts it back. Please leave Fox alone.",
            until: Until::Time,
        },
        Step {
            name: "look-back",
            text: "In Fox, step back about ten moves, wait a few seconds, step forward a little,\nthen return to the live game.",
            until: Until::Enter,
        },
        Step {
            name: "try-out",
            text: "In Fox, try out a few moves of your own, or open a variation someone shows.\nWait a few seconds, then return to the live game.",
            until: Until::Enter,
        },
        Step {
            name: "next-game",
            text: "Open another game in the same Fox window, if Fox allows it, and wait for a move.",
            until: Until::Enter,
        },
    ];

    /// The window to put back if the program ends while it is moved.
    static MOVED: Mutex<Option<(GameWindow, Placement)>> = Mutex::new(None);

    fn put_back() -> Result<(), String> {
        let moved = MOVED.lock().unwrap_or_else(|e| e.into_inner()).take();
        match moved {
            Some((window, placement)) => window.restore(&placement),
            None => Ok(()),
        }
    }

    /// Puts the window back however the program ends.
    struct PutBack;

    impl Drop for PutBack {
        fn drop(&mut self) {
            let _ = put_back();
        }
    }

    /// Ctrl+C, the console's close button, signing out or shutting down.
    unsafe extern "system" fn on_close(_: u32) -> BOOL {
        let _ = put_back();
        // Not handled: Windows goes on to end the program.
        false.into()
    }

    /// Chinese titles show, and a click in the console does not stop the recording: by default
    /// it starts a selection, and Windows holds the program until that ends.
    fn set_up_console() {
        let mut mode = CONSOLE_MODE::default();
        // SAFETY: `mode` outlives the call. A console that refuses any of it still works.
        unsafe {
            let _ = SetConsoleOutputCP(65001);
            if let Ok(input) = GetStdHandle(STD_INPUT_HANDLE)
                && GetConsoleMode(input, &mut mode).is_ok()
            {
                let mode = (mode | ENABLE_EXTENDED_FLAGS) & !ENABLE_QUICK_EDIT_MODE;
                let _ = SetConsoleMode(input, mode);
            }
        }
    }

    pub fn run(lines: &Receiver<String>) -> Result<(), String> {
        set_up_console();
        // SAFETY: the handler is a static function.
        unsafe { SetConsoleCtrlHandler(Some(on_close), true) }.map_err(|e| e.to_string())?;
        // A release build ends at a panic without running any `drop`.
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = put_back();
            usual(info);
        }));
        let _guard = PutBack;

        println!("Aji: recording Fox's board\n");
        println!("This program looks at the Fox window and saves pictures of its board, and the");
        println!("window's title, to a folder beside itself. It sends nothing anywhere and never");
        println!("plays a move. Keep the recording private: it shows other people's games.\n");
        let window = choose(lines)?;

        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let folder = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name(format!("fox-recording-{}", since.as_secs()));
        let recorder =
            Recorder::create(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        println!("\nRecording to {}", folder.display());

        let mut session = Session {
            window,
            capturer: Capturer::new(window),
            recorder,
            begun: Instant::now(),
            tick: 0,
        };
        // Where Fox is while the owner can see it.
        let place = window.placement()?;
        for (i, step) in STEPS.iter().enumerate() {
            println!("\n--- Step {} of {}: {}", i + 1, STEPS.len(), step.name);
            println!("{}", step.text);
            println!("Press Enter to start, or type s and Enter to skip it.");
            let answer = lines.recv().map_err(|e| e.to_string())?;
            if answer.trim().eq_ignore_ascii_case("s") {
                continue;
            }
            if let Err(message) = session.step(step, lines, place) {
                println!("\nThis step stopped: {message}");
            }
            if window.state() == WindowState::Gone {
                println!("\nThe game's window was closed, so the recording ends here.");
                break;
            }
        }
        let length = session.begun.elapsed().as_millis() as u64;
        session.recorder.finish(length).map_err(|e| e.to_string())?;

        println!("\nDone. One last thing: if Fox lets you, save the game you watched first as an");
        println!("SGF file into this folder, then copy the whole folder to the Mac:");
        println!("{}", folder.display());
        Ok(())
    }

    /// What is typed, a line at a time, so that recording goes on while nothing is.
    pub fn typed_lines() -> Receiver<String> {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        receive
    }

    fn choose(lines: &Receiver<String>) -> Result<GameWindow, String> {
        loop {
            let found = find(&FOX);
            if found.is_empty() {
                println!(
                    "No game window of Fox is open. Open a live game in Fox, then press Enter."
                );
            } else {
                println!("Games open in Fox:");
                for (i, window) in found.iter().enumerate() {
                    println!("  {}  {}", i + 1, window.title());
                }
                println!("Type the number of the one to record and press Enter.");
                println!("Choose a game you watch, not one you play.");
            }
            let answer = lines.recv().map_err(|e| e.to_string())?;
            let Some(&window) = answer
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|n| found.get(n.checked_sub(1)?))
            else {
                continue;
            };
            let playing = matches!(
                title::parse(&window.title()),
                Some(FoxTitle::Room {
                    state: GameState::Playing,
                    ..
                })
            );
            if playing {
                println!("You are playing in that window. Please choose a game you watch.\n");
                continue;
            }
            return Ok(window);
        }
    }

    struct Session {
        window: GameWindow,
        capturer: Capturer,
        recorder: Recorder,
        begun: Instant,
        tick: u32,
    }

    impl Session {
        fn step(
            &mut self,
            step: &Step,
            lines: &Receiver<String>,
            place: Placement,
        ) -> Result<(), String> {
            match step.name {
                "behind" => {
                    remember(self.window, place);
                    self.window.keep_behind()?;
                }
                "off-screen" => {
                    remember(self.window, place);
                    self.window.keep_behind()?;
                    self.window.move_off_screen()?;
                }
                _ => {}
            }
            let recorded = self.record(step, lines);
            if step.name == "off-screen" {
                put_back()?;
            }
            println!();
            recorded
        }

        fn record(&mut self, step: &Step, lines: &Receiver<String>) -> Result<(), String> {
            if matches!(step.until, Until::Enter) {
                println!("Recording. Press Enter when you are done.");
            }
            let started = Instant::now();
            loop {
                let next = Instant::now() + EVERY;
                self.sample(step.name)?;
                if matches!(step.until, Until::Time) && started.elapsed() >= ALONE {
                    return Ok(());
                }
                let wait = next.saturating_duration_since(Instant::now());
                match lines.recv_timeout(wait) {
                    Ok(_) if matches!(step.until, Until::Enter) => return Ok(()),
                    Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return Err("the input closed".into()),
                }
            }
        }

        fn sample(&mut self, step: &str) -> Result<(), String> {
            let window = self.window.state();
            if window == WindowState::Gone {
                return Err("the game's window was closed".into());
            }
            for method in Method::ALL {
                if method != Method::Surface && !self.tick.is_multiple_of(OTHERS) {
                    continue;
                }
                // The title first and the picture right after, as Aji will.
                let title = self.window.title();
                let at_ms = self.begun.elapsed().as_millis() as u64;
                let picture = self.capturer.capture(method);
                if method == Method::Surface {
                    show(&title, &picture);
                }
                self.recorder
                    .add(Sample {
                        at_ms,
                        step,
                        method,
                        window,
                        title: &title,
                        picture,
                    })
                    .map_err(|e| format!("cannot save the recording: {e}"))?;
            }
            self.tick = self.tick.wrapping_add(1);
            Ok(())
        }
    }

    /// Keeps where the window was, until it is put back.
    fn remember(window: GameWindow, place: Placement) {
        *MOVED.lock().unwrap_or_else(|e| e.into_inner()) = Some((window, place));
    }

    /// One line that changes in place: what the title says and what the reader sees. It shows at
    /// once when a capture does not work.
    fn show(title: &str, picture: &Result<aji_sync::Picture, String>) {
        let number = match title::parse(title) {
            Some(FoxTitle::Room { number, .. } | FoxTitle::Record { number, .. }) => number,
            None => None,
        };
        let number = number.map_or("no move number".into(), |n| format!("move {n}"));
        let board = match picture {
            Err(e) => format!("no picture: {e}"),
            Ok(picture) => match read_board(picture) {
                Ok((_, reading)) => {
                    let stones = reading.stones.iter().flatten().count();
                    let size = reading.size.get();
                    format!("board read: {size}x{size}, {stones} stones")
                }
                Err(doubt) => format!("board not read: {doubt:?}"),
            },
        };
        let line: String = format!("  title: {number}; {board}")
            .chars()
            .take(78)
            .collect();
        print!("\r{line:<78}");
        let _ = std::io::stdout().flush();
    }
}
