//! What a web tab tells the app and asks the person (ADR-0028), proved with the system's own web
//! view, as the app builds it. A web server on this computer stands in for the web. A page that
//! changes its title and its address by its own script must be told as it does, and nothing told
//! while nothing changes: the app asks no page on a timer. What a page asks (`alert`, `confirm`,
//! `prompt`) must wait for the person and get the answer given, and be cancelled when its tab
//! closes first, which WebKit ends the program over if it is not answered. A page that does not
//! load must say which it was, and one that never ends must stop.
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p shell --test web_tells`. Off a Mac there are no web tabs
//! and nothing to check.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("web_tells: web tabs are a Mac's only; nothing to check here");
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(target_os = "macos")]
mod mac {
    use northroom_core::web::question::{Question, Wants};
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use webhost::{TabEvent, WebTab, run};

    /// The longest the whole check may take: a web view that never answers fails it.
    const DEADLINE: Duration = Duration::from_secs(60);
    /// The server was asked for the page it never ends.
    static SLOW_ASKED: AtomicBool = AtomicBool::new(false);
    /// The longest one step may take.
    const STEP: Duration = Duration::from_secs(10);

    pub fn main() {
        std::thread::spawn(|| {
            std::thread::sleep(DEADLINE);
            eprintln!("web_tells: no answer within {DEADLINE:?}");
            std::process::exit(2);
        });
        run::run(async move {
            match checks().await {
                Ok(()) => {
                    println!("web_tells: every change is told, and every question answered");
                    0
                }
                Err(why) => {
                    eprintln!("web_tells: {why}");
                    1
                }
            }
        })
    }

    /// What the tab said since it was last asked, by name.
    type Told = Rc<RefCell<Vec<&'static str>>>;

    async fn checks() -> Result<(), String> {
        let port = serve();
        let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
        let tab = WebTab::new(None);
        let told: Told = Rc::default();
        let kept = told.clone();
        tab.on_event(move |event| {
            kept.borrow_mut().push(match event {
                TabEvent::Changed => "changed",
                TabEvent::Asks => "asks",
                _ => "other",
            });
        });
        tab.load(&at("/"));
        until("the page loads", || {
            let shown = tab.shown();
            shown.title == "The web" && !shown.loading
        })
        .await?;
        changes_are_told(&tab, &told, &at("/next")).await?;
        questions_wait_for_their_answers(&tab).await?;
        a_page_says_no_more_than_is_drawn(&tab).await?;
        failures_name_their_page(&tab, &told).await?;
        a_page_that_never_ends_stops(&tab, &at("/slow")).await?;
        a_tab_closes_over_its_question(&at("/")).await
    }

    /// A page's own script changes its title and address: each is told, and then nothing is.
    async fn changes_are_told(tab: &WebTab, told: &Told, next: &str) -> Result<(), String> {
        run::sleep(0.5).await;
        told.borrow_mut().clear();
        run::sleep(1.0).await;
        check(
            told.borrow().is_empty(),
            &format!("nothing is told while nothing changes: {:?}", told.borrow()),
        )?;
        for (script, what) in [
            ("document.title = 'Renamed'; null", "a new title"),
            ("history.pushState({}, '', '/next'); null", "a new address"),
        ] {
            told.borrow_mut().clear();
            let _ = tab.evaluate(script).await;
            until(&format!("{what} is told"), || {
                told.borrow().contains(&"changed")
            })
            .await?;
        }
        let shown = tab.shown();
        check(
            shown.title == "Renamed" && shown.address == next && shown.back,
            &format!("what is told is what the page shows: {shown:?}"),
        )
    }

    /// Runs `script`, which asks the person something, and waits for it to be asked.
    async fn asked(tab: &WebTab, script: &str) -> Result<Question, String> {
        // Not awaited: the page stands still until it is answered.
        let script = format!("setTimeout(() => {{ window.said = {script}; }}, 0); null");
        let _ = tab.evaluate(&script).await;
        until(&format!("{script} asks"), || tab.question().is_some()).await?;
        tab.question().ok_or("the question went".to_owned())
    }

    /// What the page got for the last thing it asked.
    async fn got(tab: &WebTab) -> Result<String, String> {
        let said = tab.evaluate("JSON.stringify([window.said])").await;
        said.map_err(|why| why.to_string())
            .map(|said| said.unwrap_or_default())
    }

    async fn questions_wait_for_their_answers(tab: &WebTab) -> Result<(), String> {
        let cases = [
            ("alert('Read me')", Wants::Nothing, Some(""), "[null]"),
            ("confirm('Sure?')", Wants::YesOrNo, Some(""), "[true]"),
            ("confirm('Sure?')", Wants::YesOrNo, None, "[false]"),
            (
                "prompt('Who?', 'Me')",
                Wants::Words,
                Some("You"),
                "[\"You\"]",
            ),
            ("prompt('Who?', 'Me')", Wants::Words, Some(""), "[\"\"]"),
            ("prompt('Who?', 'Me')", Wants::Words, None, "[null]"),
        ];
        for (script, wants, said, gets) in cases {
            let question = asked(tab, script).await?;
            let given = if wants == Wants::Words { "Me" } else { "" };
            check(
                question.wants == wants && question.site == "127.0.0.1" && question.given == given,
                &format!("{script} is asked as it is: {question:?}"),
            )?;
            tab.answer(question.number + 1, Some("another's"));
            check(tab.question().is_some(), "only its own answer answers it")?;
            tab.typed(question.number, "Yo");
            check(
                tab.question()
                    .is_some_and(|now| now.typed && now.given == "Yo"),
                "it holds what is typed until it is answered",
            )?;
            tab.answer(question.number, said);
            check(tab.question().is_none(), "an answered question is gone")?;
            let answered = got(tab).await?;
            check(
                answered == gets,
                &format!("{script} answered {said:?} gets {gets}, but got {answered}"),
            )?;
        }
        Ok(())
    }

    /// What a page says is drawn on the thread that draws the window: a page that says a
    /// million letters must not hold it.
    async fn a_page_says_no_more_than_is_drawn(tab: &WebTab) -> Result<(), String> {
        let question = asked(tab, "prompt('w'.repeat(1e6), '\u{1f600}'.repeat(1e6))").await?;
        let (words, given) = (question.words.len(), question.given.len());
        tab.answer(question.number, None);
        check(
            words <= 10_000 && given <= 10_000 && question.given.ends_with('\u{1f600}'),
            &format!("a question is cut to what can be drawn: {words} and {given} bytes"),
        )?;
        let question = asked(tab, "prompt('Half a pair: \\ud83d.', '')").await?;
        tab.answer(question.number, None);
        check(
            question.words == "Half a pair: \u{fffd}.",
            &format!("half a letter spoils only itself: {:?}", question.words),
        )?;
        let _ = tab.evaluate("document.title = 't'.repeat(1e6); null").await;
        until("the long title shows", || {
            tab.shown().title.starts_with("tt")
        })
        .await?;
        let title = tab.shown().title.len();
        check(title <= 10_000, &format!("so is a title: {title} bytes"))
    }

    /// A page that can't be reached says which it was.
    async fn failures_name_their_page(tab: &WebTab, told: &Told) -> Result<(), String> {
        told.borrow_mut().clear();
        // Nothing listens at a port just let go of.
        let free = TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr());
        let port = free.map_err(|error| error.to_string())?.port();
        let address = format!("http://127.0.0.1:{port}/gone");
        tab.load(&address);
        let failed = || tab.shown().failed.map(|failed| failed.address);
        until("the page that failed is named", || {
            failed().as_deref() == Some(&address)
        })
        .await?;
        check(told.borrow().contains(&"changed"), "and told")
    }

    async fn a_page_that_never_ends_stops(tab: &WebTab, slow: &str) -> Result<(), String> {
        tab.load(slow);
        until("the slow page loads", || {
            tab.shown().loading && SLOW_ASKED.load(Ordering::Relaxed)
        })
        .await?;
        check(
            tab.shown().failed.is_none(),
            "a page asked for takes the place of the one that failed",
        )?;
        tab.stop();
        until("it stops", || !tab.shown().loading).await
    }

    /// WebKit ends the program when what a page asked is never answered.
    async fn a_tab_closes_over_its_question(address: &str) -> Result<(), String> {
        let tab = WebTab::new(None);
        tab.load(address);
        until("the page loads", || {
            tab.shown().title == "The web" && !tab.shown().loading
        })
        .await?;
        asked(&tab, "confirm('Still there?')").await?;
        drop(tab);
        run::sleep(1.0).await;
        Ok(())
    }

    async fn until(what: &str, holds: impl Fn() -> bool) -> Result<(), String> {
        let began = Instant::now();
        while !holds() {
            if began.elapsed() > STEP {
                return Err(format!("not within {STEP:?}: {what}"));
            }
            run::sleep(0.05).await;
        }
        Ok(())
    }

    fn check(holds: bool, what: &str) -> Result<(), String> {
        if holds { Ok(()) } else { Err(what.to_owned()) }
    }

    /// A web server on this computer: a page for every path, but `/slow`, which it never ends.
    fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on this computer");
        let port = listener.local_addr().expect("its address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || answer(stream));
            }
        });
        port
    }

    fn answer(mut stream: TcpStream) {
        let mut request = [0; 8192];
        let read = stream.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..read]);
        if request.starts_with("GET /slow") {
            SLOW_ASKED.store(true, Ordering::Relaxed);
            std::thread::sleep(DEADLINE);
            return;
        }
        let body = "<!doctype html><title>The web</title><p>A page from the web.</p>";
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
}
