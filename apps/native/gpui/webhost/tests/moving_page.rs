//! A page on Windows is seen as it draws (`HtmlPage::next_drawing`): one that moves hands over
//! its frames at the pace it moves, one that is still hands over none, and each frame is the
//! page's own, at its size and clear where it paints nothing. Proved with the system's own web
//! view and compositor, which decide all of it. It also says how long a frame takes, beside a
//! picture asked for (`HtmlPage::picture`), which is how a page was shown before 2026-12-29.
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p webhost --test moving_page`.

#[cfg(not(target_os = "windows"))]
fn main() {
    println!("moving_page: only on Windows does a page hand over its frames");
}

#[cfg(target_os = "windows")]
fn main() {
    moving::main();
}

#[cfg(target_os = "windows")]
mod moving {
    use std::future::{Future, poll_fn};
    use std::path::Path;
    use std::pin::pin;
    use std::task::Poll;
    use std::time::{Duration, Instant};
    use webhost::{HtmlPage, Picture, run};

    /// The longest the whole check may take: a page that never draws fails it.
    const DEADLINE: Duration = Duration::from_secs(120);
    /// How long the page is watched, moving and then still, in seconds.
    const WATCHED: f64 = 1.0;
    /// The fewest frames a second that count as moving. A computer with no graphics card draws
    /// them with its processor, beside whatever else it does: GitHub's gave 22 at rest.
    const FEWEST: usize = 5;

    /// A red box, on nothing, that goes to and fro while `moves`.
    const PAGE: &str = "<!doctype html><style>html, body { margin: 0; background: transparent }
        div { position: fixed; left: 0; top: 100px; width: 200px; height: 200px; background: rgb(200, 40, 40) }
        </style><div></div><script>
        const box = document.querySelector('div');
        window.moves = true;
        (function move() {
            box.style.left = window.moves ? performance.now() / 5 % 100 + 'px' : '0';
            requestAnimationFrame(move);
        })()</script>";

    pub fn main() {
        let folder = std::env::temp_dir().join(format!("nr-moving-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the check's folder");
        // SAFETY: set before any other thread starts.
        unsafe { std::env::set_var("NR_SUPPORT", folder.join("support")) };
        std::thread::spawn(|| {
            std::thread::sleep(DEADLINE);
            eprintln!("moving_page: no answer within {DEADLINE:?}");
            std::process::exit(2);
        });
        run::run(async move {
            let result = checks(&folder).await;
            let _ = std::fs::remove_dir_all(&folder);
            match result {
                Ok(()) => {
                    println!("moving_page: a page is seen as it draws, and a still one costs none");
                    0
                }
                Err(why) => {
                    eprintln!("moving_page: {why}");
                    1
                }
            }
        })
    }

    async fn checks(folder: &Path) -> Result<(), String> {
        let file = folder.join("page.html");
        std::fs::write(&file, PAGE).map_err(|error| error.to_string())?;
        let page = HtmlPage::new(&file);
        page.resize(1200, 760);
        page.set_clear(true);
        let (loaded, waits) = run::channel::<Option<String>>();
        page.on_loaded(move |failure| loaded.send(failure.map(|error| error.to_string())));
        page.start().await;
        if let Some(why) = waits.await {
            return Err(format!("the page did not load: {why}"));
        }
        run::sleep(0.5).await;

        let (frames, took) = watched(&page).await;
        println!("moving: {frames} frames in {WATCHED} s, each read in {took:.1} ms");
        if frames < FEWEST {
            return Err(format!("only {frames} frames of a page that moves"));
        }
        let began = Instant::now();
        page.picture().await.map_err(|error| error.to_string())?;
        println!("a picture asked for: {:.1} ms", milliseconds(began));

        page.evaluate("window.moves = false").await?;
        run::sleep(0.5).await;
        // What it drew last is there to take, once.
        let last = within(&page, 1.0).await.ok_or("no last frame")?;
        shows(&last, (1200, 760))?;
        let (frames, _) = watched(&page).await;
        println!("still: {frames} frames in {WATCHED} s");
        if frames > 0 {
            return Err(format!("{frames} frames of a page that is still"));
        }

        page.resize(500, 400);
        let mut resized = Err("no frame at the new size".to_owned());
        while resized.is_err()
            && let Some(picture) = within(&page, 2.0).await
        {
            resized = shows(&picture, (500, 400));
        }
        resized
    }

    /// Whether `picture` is of the page at `size`: its box, with nothing above.
    fn shows(picture: &Picture, size: (u32, u32)) -> Result<(), String> {
        if (picture.width, picture.height) != size {
            return Err(format!("a frame of {picture:?} for a page of {size:?}"));
        }
        let at = |x: u32, y: u32| {
            let from = ((y * picture.width + x) * 4) as usize;
            [0, 1, 2, 3].map(|part| picture.rgba[from + part])
        };
        let (above, drawn) = (at(50, 50), at(50, 200));
        let red = |[r, g, b, a]: [u8; 4]| r > 160 && g < 80 && b < 80 && a == 255;
        if above == [0; 4] && red(drawn) {
            return Ok(());
        }
        Err(format!("{above:?} above a box of {drawn:?}"))
    }

    /// Takes the page's frames for a while. Returns how many, and how long one took to read.
    async fn watched(page: &HtmlPage) -> (usize, f64) {
        let (began, mut frames, mut took) = (Instant::now(), 0, 0.0);
        while let left = WATCHED - began.elapsed().as_secs_f64()
            && left > 0.0
            && let Some(drawing) = drawing(page, left).await
        {
            let reads = Instant::now();
            if drawing.picture().is_some() {
                frames += 1;
                took += milliseconds(reads);
            }
        }
        (frames, took / frames.max(1) as f64)
    }

    async fn within(page: &HtmlPage, seconds: f64) -> Option<Picture> {
        drawing(page, seconds).await?.picture()
    }

    /// The page's next frame, if one comes within `seconds`.
    async fn drawing(page: &HtmlPage, seconds: f64) -> Option<webhost::Drawing> {
        let (mut next, mut late) = (pin!(page.next_drawing()), pin!(run::sleep(seconds)));
        poll_fn(|cx| {
            if let Poll::Ready(drawing) = next.as_mut().poll(cx) {
                return Poll::Ready(drawing);
            }
            late.as_mut().poll(cx).map(|()| None)
        })
        .await
    }

    fn milliseconds(since: Instant) -> f64 {
        since.elapsed().as_secs_f64() * 1000.0
    }
}
