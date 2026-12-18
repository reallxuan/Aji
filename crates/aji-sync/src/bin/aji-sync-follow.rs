//! Follows the first Fox game window for a while and prints what the tracker makes of it, one
//! line per change. A development tool for checking sync in a Windows machine without Aji's
//! interface. It only looks at Fox.

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    let seconds: u64 = std::env::args()
        .skip_while(|a| a != "--seconds")
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let windows = aji_sync::windows::find(&aji_sync::windows::FOX);
    let Some(&window) = windows.first() else {
        println!("No Fox game window. Open a game in Fox first.");
        std::process::exit(1);
    };
    println!("Following: {}", window.title());
    let live = aji_sync::live::spawn(window, |tracked| {
        let steps = tracked.line.as_ref().map_or(0, |l| l.steps.len());
        let last = tracked
            .line
            .as_ref()
            .and_then(|l| l.steps.last())
            .map(|s| format!("{s:?}").chars().take(60).collect::<String>())
            .unwrap_or_default();
        println!(
            "{:?} move {:?}, {steps} steps, last {last} | {}",
            tracked.state, tracked.number, tracked.title
        );
        true
    });
    std::thread::sleep(Duration::from_secs(seconds));
    live.stop();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("aji-sync-follow reads Fox's window and runs on Windows only.");
    std::process::exit(2);
}
