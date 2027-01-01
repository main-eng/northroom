//! What an agent is shown of a widget it made (ADR-0030, `HtmlPage::unseen`): the page at each
//! size it is given, with its data and with none. Proved with the system's own web view on each
//! platform, as the app takes the pictures.
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p webhost --test looked_page`. On Linux it needs a display.

use std::path::Path;
use std::time::Duration;
use webhost::{HtmlPage, Look, Picture, run};

/// The longest the whole check may take: a web view that never answers fails it.
const DEADLINE: Duration = Duration::from_secs(120);
/// How long a page has to draw what it was told, in tries of 0.1 seconds.
const TRIES: usize = 100;

const GREEN: [u8; 4] = [40, 160, 80, 255];
const RED: [u8; 4] = [200, 40, 40, 255];

/// It is green once it has read its table and its database, red when one of them is not there, and
/// blue while its script, which it is made of, is missing.
const PAGE: &str = "<!doctype html><style>html { background: rgb(0, 0, 255) }</style>\
    <script src=\"its.js\"></script>";
const SCRIPT: &str = "(async () => {\
    const table = await fetch('table.csv').then((said) => said.ok);\
    const kept = await window.__nr.sql('kept.sqlite', 'SELECT i FROM t').then(() => true, () => false);\
    document.documentElement.style.background = table && kept ? 'rgb(40, 160, 80)' : table || kept ? 'black' : 'rgb(200, 40, 40)';\
    })()";

fn main() {
    let shown = |name: &str| std::env::var_os(name).is_some_and(|display| !display.is_empty());
    if cfg!(target_os = "linux") && !shown("DISPLAY") && !shown("WAYLAND_DISPLAY") {
        println!("looked_page: no display to draw a page on; run it under xvfb-run");
        return;
    }
    let folder = std::env::temp_dir().join(format!("nr-looked-page-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("the check's folder");
    // SAFETY: set before any other thread starts.
    unsafe { std::env::set_var("NR_SUPPORT", folder.join("support")) };
    // The page the person sees has its files watched, which is the app's to do.
    northroom_core::ffi::nr_app_start();
    std::thread::spawn(|| {
        std::thread::sleep(DEADLINE);
        eprintln!("looked_page: no answer within {DEADLINE:?}");
        std::process::exit(2);
    });
    run::run(async move {
        let result = checks(&folder).await;
        let _ = std::fs::remove_dir_all(&folder);
        match result {
            Ok(()) => {
                println!("looked_page: a page is drawn at each size, with its data and with none");
                0
            }
            Err(why) => {
                eprintln!("looked_page: {why}");
                1
            }
        }
    })
}

async fn checks(folder: &Path) -> Result<(), String> {
    let file = folder.join("page.html");
    let put = |name: &str, says: &str| std::fs::write(folder.join(name), says);
    put("page.html", PAGE).map_err(|error| error.to_string())?;
    put("its.js", SCRIPT).map_err(|error| error.to_string())?;
    put("table.csv", "a,b\n1,2\n").map_err(|error| error.to_string())?;
    // A page shown to the person makes the database.
    let makes = opened(HtmlPage::new(&file)).await?;
    let made = "window.__nr.sql('kept.sqlite', 'CREATE TABLE t (i)'); null";
    makes.evaluate(made).await?;
    for _ in 0..TRIES {
        if std::fs::metadata(folder.join("kept.sqlite")).is_ok_and(|about| about.len() > 0) {
            break;
        }
        run::sleep(0.1).await;
    }
    let before = std::fs::read(folder.join("kept.sqlite")).map_err(|error| error.to_string())?;
    drop(makes);
    for (look, colour) in [(Look::WithData, GREEN), (Look::Alone, RED)] {
        let page = opened(HtmlPage::unseen(&file, look)).await?;
        for (width, height) in [(340, 300), (180, 140), (700, 300)] {
            resize(&page, width, height);
            comes_to(&page, (width, height), colour)
                .await
                .map_err(|why| format!("{look:?}: {why}"))?;
        }
        if !page.log().reads_data() {
            return Err(format!("{look:?}: it is not told that the page reads data"));
        }
    }
    let after = std::fs::read(folder.join("kept.sqlite")).map_err(|error| error.to_string())?;
    (before == after)
        .then_some(())
        .ok_or("a look changed the database".to_owned())
}

async fn opened(page: HtmlPage) -> Result<HtmlPage, String> {
    resize(&page, 800, 600);
    let (loaded, waits) = run::channel::<Option<String>>();
    page.on_loaded(move |failure| loaded.send(failure.map(|error| error.to_string())));
    page.start().await;
    match waits.await {
        Some(why) => Err(format!("the page did not load: {why}")),
        None => Ok(page),
    }
}

/// Waits until the page is drawn at `size`, in points, all of it in `colour`.
async fn comes_to(page: &HtmlPage, size: (u32, u32), colour: [u8; 4]) -> Result<(), String> {
    let mut last = "no picture came".to_owned();
    for _ in 0..TRIES {
        match picture(page).await {
            Ok(picture) => {
                // A Mac's picture has the display's pixels, not the page's.
                let scale = picture.width / size.0;
                let sized = (size.0 * scale, size.1 * scale) == (picture.width, picture.height);
                let drawn = picture.rgba.first_chunk::<4>().copied().unwrap_or_default();
                let end = picture.rgba.last_chunk::<4>().copied().unwrap_or_default();
                if sized && near(drawn, colour) && near(end, colour) {
                    return Ok(());
                }
                last = format!("{picture:?} of {drawn:?} and {end:?}");
            }
            Err(why) => last = why,
        }
        run::sleep(0.1).await;
    }
    Err(format!("the page never was {size:?} of {colour:?}: {last}"))
}

fn near(one: [u8; 4], other: [u8; 4]) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= 40)
}

#[cfg(target_os = "macos")]
fn resize(page: &HtmlPage, width: u32, height: u32) {
    page.resize(f64::from(width), f64::from(height));
}

#[cfg(not(target_os = "macos"))]
fn resize(page: &HtmlPage, width: u32, height: u32) {
    page.resize(width, height);
}

#[cfg(target_os = "macos")]
async fn picture(page: &HtmlPage) -> Result<Picture, String> {
    page.snapshot().await.ok_or("no picture".to_owned())
}

#[cfg(not(target_os = "macos"))]
async fn picture(page: &HtmlPage) -> Result<Picture, String> {
    page.picture().await.map_err(|error| error.to_string())
}
