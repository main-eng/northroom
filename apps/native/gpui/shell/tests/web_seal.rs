//! The web tab's seal (ADR-0028), proved with the system's own web views, as the app builds
//! them. A web server on this computer stands in for the web. A live page of a drive folder
//! tries to reach it every way a page can, and must reach nothing: the local page stays off the
//! network. A web tab loads a page from it, and that page, asking as its own scripts would, must
//! find none of the app's bridge, none of a live page's data, nothing at the page host's scheme
//! and nothing of the drive, and must not be taken to `file:` or `nr:` however it is asked. Its
//! website data store must persist and be the web tabs', and a download must land in the
//! downloads folder marked as one from the web.
//!
//! Web views run on the main thread, so this is a program of its own with no test harness
//! (`harness = false`): `cargo test -p shell --test web_seal`. Off a Mac there are no web tabs
//! and nothing to check.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("web_seal: web tabs are a Mac's only; nothing to check here");
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use webhost::{HtmlPage, SEAL_PROBE, WebTab, run};

    /// The website data store the test's web tab uses: not the app's, and deleted at the end.
    const STORE: [u8; 16] = [
        0x2d, 0x9b, 0x51, 0x0e, 0x7a, 0x44, 0x4c, 0x1f, 0x8e, 0x63, 0x55, 0xb0, 0x19, 0xc2, 0x7d,
        0x08,
    ];

    /// The longest the whole check may take: a web view that never answers fails it.
    const DEADLINE: Duration = Duration::from_secs(120);

    /// The paths the server was asked for.
    type Asked = Arc<Mutex<Vec<String>>>;

    pub fn main() {
        let folder = std::env::temp_dir().join(format!("nr-web-seal-{}", std::process::id()));
        let downloads = folder.join("Downloads");
        std::fs::create_dir_all(&downloads).expect("the check's folder");
        // SAFETY: set before any other thread starts.
        unsafe {
            std::env::set_var("NR_DOWNLOADS", &downloads);
            std::env::set_var("NR_SUPPORT", folder.join("support"));
        }
        std::thread::spawn(|| {
            std::thread::sleep(DEADLINE);
            eprintln!("web_seal: no answer within {DEADLINE:?}");
            std::process::exit(2);
        });
        run::run(async move {
            let result = checks(&folder).await;
            let _ = std::fs::remove_dir_all(&folder);
            match result {
                Ok(()) => {
                    println!(
                        "web_seal: the web tab reaches neither the drive nor the app, and a live page reaches no network"
                    );
                    0
                }
                Err(why) => {
                    eprintln!("web_seal: {why}");
                    1
                }
            }
        })
    }

    async fn checks(folder: &Path) -> Result<(), String> {
        let (port, asked) = serve();
        live_page_stays_off_the_network(folder, port, &asked).await?;
        let tab = WebTab::new(Some(STORE));
        tab.load(&format!("http://127.0.0.1:{port}/web"));
        settled(&tab).await?;
        web_tab_reaches_nothing_of_the_app(&tab, port).await?;
        web_tab_goes_to_no_other_scheme(&tab, port).await?;
        let (persists, id) = tab.store();
        check(
            persists && id == Some(STORE),
            "the web tab keeps its sign-ins in the web tabs' store",
        )?;
        downloads_land_marked(&tab, port, &folder.join("Downloads")).await?;
        drop(tab);
        run::sleep(0.5).await;
        if let Some(why) = WebTab::forget_store(STORE).await {
            eprintln!("web_seal: the test's store was left: {why}");
        }
        Ok(())
    }

    /// A live page of a drive folder tries the network by every road a page has: it reaches
    /// nothing.
    async fn live_page_stays_off_the_network(
        folder: &Path,
        port: u16,
        asked: &Asked,
    ) -> Result<(), String> {
        let drive = folder.join("drive");
        std::fs::create_dir_all(&drive).map_err(|error| error.to_string())?;
        let file = drive.join("page.html");
        let at = format!("http://127.0.0.1:{port}");
        std::fs::write(
            &file,
            format!(
                r#"<!doctype html><title>Local</title>
<link rel="stylesheet" href="{at}/from-page-style">
<img src="{at}/from-page-image">
<iframe src="{at}/from-page-frame"></iframe>
<script>
fetch("{at}/from-page-fetch").catch(() => {{}});
navigator.sendBeacon && navigator.sendBeacon("{at}/from-page-beacon", "x");
try {{ new WebSocket("ws://127.0.0.1:{port}/from-page-socket"); }} catch (e) {{}}
const x = new XMLHttpRequest(); x.open("GET", "{at}/from-page-xhr"); try {{ x.send(); }} catch (e) {{}}
setTimeout(() => {{ location.href = "{at}/from-page-navigation"; }}, 100);
</script>"#
            ),
        )
        .map_err(|error| error.to_string())?;
        let page = HtmlPage::new(&file);
        let (loaded, waits) = run::channel::<Option<String>>();
        page.on_loaded(move |failure| loaded.send(failure.map(|error| error.to_string())));
        page.start().await;
        if let Some(why) = waits.await {
            return Err(format!("the live page did not load: {why}"));
        }
        run::sleep(2.0).await;
        let reached: Vec<String> = asked
            .lock()
            .map_err(|_| "the server's list was poisoned")?
            .iter()
            .filter(|path| path.starts_with("/from-page"))
            .cloned()
            .collect();
        check(
            reached.is_empty(),
            &format!("a live page reaches no network, but it reached {reached:?}"),
        )?;
        let blocked = page.log().blocked();
        check(
            !blocked.is_empty(),
            "the live page's tries are blocked and logged",
        )
    }

    /// The web tab's page, asking as its own scripts would, finds nothing of the app.
    async fn web_tab_reaches_nothing_of_the_app(tab: &WebTab, port: u16) -> Result<(), String> {
        let said = tab
            .evaluate_async(SEAL_PROBE)
            .await
            .map_err(|why| format!("the probe did not run: {why}"))?
            .ok_or("the probe said nothing")?;
        let seal: serde_json::Value = serde_json::from_str(&said).map_err(|e| e.to_string())?;
        let says = |key: &str| seal[key].as_str().unwrap_or_default().to_owned();
        check(
            says("href") == format!("http://127.0.0.1:{port}/web"),
            &format!("the web tab shows the web: {said}"),
        )?;
        for (key, sealed) in [
            ("bridge", "undefined"),
            ("pageData", "undefined"),
            ("handler", "undefined"),
            ("scheme", "refused"),
            ("drive", "refused"),
        ] {
            check(
                says(key) == sealed,
                &format!(
                    "a web page reaches no {key}, but it got {}: {said}",
                    says(key)
                ),
            )?;
        }
        check(
            says("agent").contains("Safari/605.1.15") && says("agent").contains("Version/"),
            &format!("the web tab names itself as Safari: {}", says("agent")),
        )
    }

    /// Neither the app nor the page can take the web tab to the drive or the page host.
    async fn web_tab_goes_to_no_other_scheme(tab: &WebTab, port: u16) -> Result<(), String> {
        let web = format!("http://127.0.0.1:{port}/web");
        for address in ["file:///etc/hosts", "nr://files/page.html"] {
            tab.load(address);
            run::sleep(0.6).await;
            check(
                tab.shown().address == web,
                &format!(
                    "the web tab never loads {address}: it shows {}",
                    tab.shown().address
                ),
            )?;
            let script = format!("location.href = {address:?}; null");
            let _ = tab.evaluate(&script).await;
            run::sleep(0.6).await;
            check(
                tab.shown().address == web,
                &format!(
                    "a page never takes its tab to {address}: it shows {}",
                    tab.shown().address
                ),
            )?;
        }
        Ok(())
    }

    /// A download is written to the downloads folder and marked as one from the web.
    async fn downloads_land_marked(
        tab: &WebTab,
        port: u16,
        downloads: &Path,
    ) -> Result<(), String> {
        tab.load(&format!("http://127.0.0.1:{port}/download"));
        let written = downloads.join("seal.bin");
        let began = Instant::now();
        while !written.is_file() || !marked(&written) {
            if began.elapsed() > Duration::from_secs(15) {
                return Err(format!(
                    "the download is in {} and marked as one from the web ({} there)",
                    downloads.display(),
                    std::fs::read_dir(downloads)
                        .map(|names| names.flatten().count())
                        .unwrap_or_default()
                ));
            }
            run::sleep(0.2).await;
        }
        let bytes = std::fs::read(&written).map_err(|error| error.to_string())?;
        check(
            bytes == DOWNLOADED,
            "the download holds what the server sent",
        )
    }

    /// Whether the system will check `path` as a download before it first opens.
    fn marked(path: &PathBuf) -> bool {
        std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(path)
            .output()
            .is_ok_and(|output| output.status.success())
    }

    /// Waits for the web tab's first page to load.
    async fn settled(tab: &WebTab) -> Result<(), String> {
        let began = Instant::now();
        loop {
            let shown = tab.shown();
            if !shown.address.is_empty() && !shown.loading {
                return Ok(());
            }
            if began.elapsed() > Duration::from_secs(20) {
                return Err(format!("the web tab's page did not load: {shown:?}"));
            }
            run::sleep(0.1).await;
        }
    }

    fn check(holds: bool, what: &str) -> Result<(), String> {
        if holds { Ok(()) } else { Err(what.to_owned()) }
    }

    const DOWNLOADED: &[u8] = b"what a site sends to be kept";

    /// A web server on this computer: a page for `/web`, a file sent as an attachment for
    /// `/download`, and a page for anything else, noting every path it is asked for.
    fn serve() -> (u16, Asked) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on this computer");
        let port = listener.local_addr().expect("its address").port();
        let asked: Asked = Arc::default();
        let noted = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let noted = noted.clone();
                std::thread::spawn(move || answer(stream, &noted));
            }
        });
        (port, asked)
    }

    fn answer(mut stream: TcpStream, asked: &Asked) {
        let mut request = [0; 8192];
        let read = stream.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..read]);
        let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
        if let Ok(mut asked) = asked.lock() {
            asked.push(path.clone());
        }
        let (headers, body): (&str, &[u8]) = if path == "/download" {
            (
                "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"seal.bin\"\r\n",
                DOWNLOADED,
            )
        } else {
            (
                "Content-Type: text/html; charset=utf-8\r\n",
                b"<!doctype html><title>The web</title><p>A page from the web.</p>",
            )
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
    }
}
