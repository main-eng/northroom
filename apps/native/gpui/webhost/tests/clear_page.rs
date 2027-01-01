//! A pinned page stands on the theme's glass (ADR-0027): where it paints nothing, its picture is
//! clear, and what it does paint stays. Proved with the system's own web view on each platform, as
//! the app builds it, since each has its own switch for this (`HtmlPage::set_clear`).
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p webhost --test clear_page`. On Linux it needs a display.

use std::path::{Path, PathBuf};
use std::time::Duration;
use webhost::{HtmlPage, Picture, run};

/// The longest the whole check may take: a web view that never answers fails it.
const DEADLINE: Duration = Duration::from_secs(120);
/// How long a page has to draw what it was told, in tries of 0.1 seconds.
const TRIES: usize = 100;

/// Half of it is painted, by one box in the middle of nothing.
const PAGE: &str = "<!doctype html><style>html, body { margin: 0; background: transparent }\
    div { position: fixed; left: 100px; top: 100px; width: 200px; height: 200px; background: rgb(200, 40, 40) }\
    </style><div></div>";

fn main() {
    let shown = |name: &str| std::env::var_os(name).is_some_and(|display| !display.is_empty());
    if cfg!(target_os = "linux") && !shown("DISPLAY") && !shown("WAYLAND_DISPLAY") {
        println!("clear_page: no display to draw a page on; run it under xvfb-run");
        return;
    }
    let folder = std::env::temp_dir().join(format!("nr-clear-page-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("the check's folder");
    // SAFETY: set before any other thread starts.
    unsafe { std::env::set_var("NR_SUPPORT", folder.join("support")) };
    std::thread::spawn(|| {
        std::thread::sleep(DEADLINE);
        eprintln!("clear_page: no answer within {DEADLINE:?}");
        std::process::exit(2);
    });
    run::run(async move {
        let result = checks(&folder).await;
        let _ = std::fs::remove_dir_all(&folder);
        match result {
            Ok(()) => {
                println!("clear_page: a page is clear where it paints nothing, and only when told");
                0
            }
            Err(why) => {
                eprintln!("clear_page: {why}");
                1
            }
        }
    })
}

async fn checks(folder: &Path) -> Result<(), String> {
    let file: PathBuf = folder.join("page.html");
    std::fs::write(&file, PAGE).map_err(|error| error.to_string())?;
    let page = opened(&file);
    let (loaded, waits) = run::channel::<Option<String>>();
    page.on_loaded(move |failure| loaded.send(failure.map(|error| error.to_string())));
    page.start().await;
    if let Some(why) = waits.await {
        return Err(format!("the page did not load: {why}"));
    }
    // Left as it is, it has the white ground a browser gives it.
    comes_to(&page, [255, 255, 255, 255]).await?;
    page.set_clear(true);
    comes_to(&page, [0, 0, 0, 0]).await?;
    page.set_clear(false);
    comes_to(&page, [255, 255, 255, 255]).await
}

/// Waits until the page has its box and `beside` where it paints nothing.
async fn comes_to(page: &HtmlPage, beside: [u8; 4]) -> Result<(), String> {
    let mut last = "no picture came".to_owned();
    for _ in 0..TRIES {
        match picture(page).await {
            Ok(picture) => {
                let drawn = (at(&picture, 0.1), at(&picture, 0.5));
                let painted = near(drawn.1, [200, 40, 40, 255], 40);
                if painted && near(drawn.0, beside, 2) {
                    return Ok(());
                }
                last = format!("it has {:?} beside a box of {:?}", drawn.0, drawn.1);
            }
            Err(why) => last = why,
        }
        run::sleep(0.1).await;
    }
    Err(format!(
        "the page never had {beside:?} beside its box: {last}"
    ))
}

#[cfg(target_os = "macos")]
fn opened(file: &Path) -> HtmlPage {
    let page = HtmlPage::unseen(file, webhost::Look::WithData);
    page.resize(800.0, 600.0);
    page
}

#[cfg(not(target_os = "macos"))]
fn opened(file: &Path) -> HtmlPage {
    let page = HtmlPage::new(file);
    page.resize(800, 600);
    page
}

#[cfg(target_os = "macos")]
async fn picture(page: &HtmlPage) -> Result<Picture, String> {
    page.snapshot().await.ok_or("no picture".to_owned())
}

#[cfg(not(target_os = "macos"))]
async fn picture(page: &HtmlPage) -> Result<Picture, String> {
    page.picture().await.map_err(|error| error.to_string())
}

/// The pixel `share` of 400 points in from the page's top left, both ways.
fn at(picture: &Picture, share: f64) -> [u8; 4] {
    // A Mac's picture has the display's pixels, not the page's.
    let scale = f64::from(picture.width) / 800.0;
    let at = (400.0 * share * scale) as usize;
    let from = (at * picture.width as usize + at) * 4;
    let mut pixel = [0; 4];
    pixel.copy_from_slice(&picture.rgba[from..from + 4]);
    pixel
}

fn near(one: [u8; 4], other: [u8; 4], by: u8) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= by)
}
