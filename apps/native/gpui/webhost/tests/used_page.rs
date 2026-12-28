//! A person's pointer and keys reach a live page on Windows and Linux, where the page is a web view
//! in a window nobody sees (`HtmlPage::input`): a drag from its press to its release, and typing. On
//! Windows also something the page lets be dragged, and that the app's own window keeps the pointer
//! and the keys meanwhile. Proved with the system's own web view, since what it does with them is its own.
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p webhost --test used_page`. On Linux it needs a display.

#[cfg(target_os = "macos")]
fn main() {
    println!("used_page: a Mac's page has the person's own events");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    used::main();
}

#[cfg(not(target_os = "macos"))]
mod used {
    use std::path::Path;
    use std::time::Duration;
    use webhost::{Button, HtmlPage, Input, Modifiers, run};

    /// The longest the whole check may take: a web view that never answers fails it.
    const DEADLINE: Duration = Duration::from_secs(120);
    /// How long a page has to say what it is waited for, in tries of 0.1 seconds.
    const TRIES: usize = 100;

    /// It says what it hears: the pointer's events with the button held, and what was typed.
    const PAGE: &str = "<!doctype html><style>
        body { margin: 0 } input, div { position: fixed; left: 20px; width: 200px; height: 40px }
        #word { top: 20px } #card { top: 100px; background: teal } #slot { top: 200px; background: tan }
        </style><input id=word><div id=card draggable=true>card</div><div id=slot></div><script>
        const said = [], says = (what) => said.push(what);
        for (const kind of ['pointerdown', 'pointerup', 'click', 'dragstart', 'dragend'])
            addEventListener(kind, (event) => says(kind + ' ' + (event.target.id || 'page')));
        addEventListener('pointermove', (event) => says('move ' + event.buttons + ' ' + event.clientX));
        slot.ondragover = (event) => event.preventDefault();
        slot.ondrop = (event) => { event.preventDefault(); says('dropped ' + event.dataTransfer.getData('text')) };
        card.addEventListener('dragstart', (event) => event.dataTransfer.setData('text', 'a card'));
        word.oninput = () => says('typed ' + word.value);
        </script>";

    pub fn main() {
        let shown = |name: &str| std::env::var_os(name).is_some_and(|display| !display.is_empty());
        if cfg!(target_os = "linux") && !shown("DISPLAY") && !shown("WAYLAND_DISPLAY") {
            println!("used_page: no display to draw a page on; run it under xvfb-run");
            return;
        }
        let folder = std::env::temp_dir().join(format!("nr-used-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the check's folder");
        // SAFETY: set before any other thread starts.
        unsafe { std::env::set_var("NR_SUPPORT", folder.join("support")) };
        std::thread::spawn(|| {
            std::thread::sleep(DEADLINE);
            eprintln!("used_page: no answer within {DEADLINE:?}");
            std::process::exit(2);
        });
        run::run(async move {
            let result = checks(&folder).await;
            let _ = std::fs::remove_dir_all(&folder);
            match result {
                Ok(()) => {
                    let dropped = if cfg!(windows) {
                        ", and what is dropped on it"
                    } else {
                        ""
                    };
                    println!("used_page: a page hears a drag and a word{dropped}");
                    0
                }
                Err(why) => {
                    eprintln!("used_page: {why}");
                    1
                }
            }
        })
    }

    async fn checks(folder: &Path) -> Result<(), String> {
        let file = folder.join("page.html");
        std::fs::write(&file, PAGE).map_err(|error| error.to_string())?;
        let page = HtmlPage::new(&file);
        page.resize(800, 600);
        let (loaded, waits) = run::channel::<Option<String>>();
        page.on_loaded(move |failure| loaded.send(failure.map(|error| error.to_string())));
        page.start().await;
        if let Some(why) = waits.await {
            return Err(format!("the page did not load: {why}"));
        }
        #[cfg(target_os = "windows")]
        let own = super::own_window::OwnWindow::in_use()?;
        drags(&page).await?;
        types(&page).await?;
        #[cfg(target_os = "windows")]
        {
            carries(&page).await?;
            own.has_kept_all()?;
        }
        Ok(())
    }

    /// A drag across the page itself: it hears each part, and the button held meanwhile.
    async fn drags(page: &HtmlPage) -> Result<(), String> {
        page.input(&Input::Focus(true));
        hand(page, (400.0, 400.0), (500.0, 420.0)).await;
        hears(page, &["pointerdown page", "move 1 500", "pointerup page"]).await
    }

    /// A press gives the box the keys, and what is typed is in it.
    async fn types(page: &HtmlPage) -> Result<(), String> {
        press(page, (100.0, 40.0));
        release(page, (100.0, 40.0));
        hears(page, &["click word"]).await?;
        for (key, text) in [("h", "h"), ("i", "i"), ("space", " "), ("1", "1")] {
            key_pressed(page, key, Some(text));
        }
        hears(page, &["typed hi 1"]).await?;
        key_pressed(page, "backspace", None);
        hears(page, &["typed hi "]).await
    }

    /// What the page lets be dragged goes where it is let go.
    #[cfg(target_os = "windows")]
    async fn carries(page: &HtmlPage) -> Result<(), String> {
        hand(page, (100.0, 120.0), (100.0, 220.0)).await;
        hears(page, &["dragstart card", "dropped a card", "dragend card"]).await
    }

    /// Presses at `from`, goes to `to` in steps as a hand does, and lets go there.
    async fn hand(page: &HtmlPage, from: (f64, f64), to: (f64, f64)) {
        press(page, from);
        for step in 1..=10 {
            let share = f64::from(step) / 10.0;
            page.input(&Input::Move {
                x: from.0 + (to.0 - from.0) * share,
                y: from.1 + (to.1 - from.1) * share,
                held: Some(Button::Left),
            });
            run::sleep(0.03).await;
        }
        release(page, to);
    }

    fn press(page: &HtmlPage, (x, y): (f64, f64)) {
        page.input(&Input::Press {
            x,
            y,
            button: Button::Left,
            clicks: 1,
        });
    }

    fn release(page: &HtmlPage, (x, y): (f64, f64)) {
        let button = Button::Left;
        page.input(&Input::Release { x, y, button });
    }

    fn key_pressed(page: &HtmlPage, key: &str, text: Option<&str>) {
        let (key, modifiers) = (key.to_owned(), Modifiers::default());
        page.input(&Input::Key {
            key: key.clone(),
            text: text.map(str::to_owned),
            modifiers,
        });
        page.input(&Input::KeyUp { key, modifiers });
    }

    /// Waits until the page has said each of `expected`, in that order, with whatever between.
    async fn hears(page: &HtmlPage, expected: &[&str]) -> Result<(), String> {
        let mut said = String::new();
        for _ in 0..TRIES {
            said = page
                .evaluate("said.join('\\n')")
                .await?
                .unwrap_or_default()
                .replace("\\n", "\n");
            let mut lines = said.trim_matches('"').lines();
            if expected.iter().all(|one| lines.any(|line| line == *one)) {
                return Ok(());
            }
            run::sleep(0.1).await;
        }
        Err(format!("the page never heard {expected:?}, only:\n{said}"))
    }
}

/// A window of the check's own that the person uses, as the app's is when they press on a page.
#[cfg(target_os = "windows")]
mod own_window {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetActiveWindow, GetCapture, GetFocus, SetCapture, SetFocus,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    pub struct OwnWindow(HWND);

    impl OwnWindow {
        /// Opens it, with the keys and with the pointer as while a button is held.
        pub fn in_use() -> Result<Self, String> {
            // SAFETY: plain Win32 calls on the main thread, with a class the system has.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("used_page"),
                    WS_POPUP | WS_VISIBLE,
                    0,
                    0,
                    400,
                    300,
                    None,
                    None,
                    None,
                    None,
                )
                .map_err(|error| error.message())?
            };
            // SAFETY: the window made above, on its thread.
            unsafe {
                let _ = SetFocus(Some(window));
                SetCapture(window);
            }
            let own = Self(window);
            own.has_kept_all()?;
            Ok(own)
        }

        /// Whether it is still the one in use, with the keys and the pointer.
        pub fn has_kept_all(&self) -> Result<(), String> {
            // SAFETY: plain reads of this thread's own state.
            let has = unsafe { [GetActiveWindow(), GetFocus(), GetCapture()] };
            let kept = has.map(|window| window == self.0);
            if kept == [true; 3] {
                return Ok(());
            }
            Err(format!(
                "of being the one in use, the keys and the pointer, the window has {kept:?}"
            ))
        }
    }

    impl Drop for OwnWindow {
        fn drop(&mut self) {
            // SAFETY: the window made in `in_use`, once, on its thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
}
