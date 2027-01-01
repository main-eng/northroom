use super::*;

#[test]
fn a_typed_host_is_an_address_and_anything_else_is_searched_for() {
    assert_eq!(typed("example.com").as_deref(), Some("https://example.com"));
    assert_eq!(
        typed("  news.ycombinator.com/item?id=1  ").as_deref(),
        Some("https://news.ycombinator.com/item?id=1")
    );
    assert_eq!(
        typed("HTTP://Example.com/a b").as_deref(),
        Some("https://www.google.com/search?q=HTTP%3A%2F%2FExample.com%2Fa+b"),
        "an address with a space in it is words"
    );
    assert_eq!(
        typed("http://example.com/x").as_deref(),
        Some("http://example.com/x"),
        "an address typed with its scheme keeps it"
    );
    assert_eq!(
        typed("localhost:3000/app").as_deref(),
        Some("http://localhost:3000/app"),
        "a server on this computer is asked in the clear, as it answers"
    );
    assert_eq!(
        typed("127.0.0.1:8080").as_deref(),
        Some("http://127.0.0.1:8080")
    );
    assert_eq!(
        typed("how to cook rice").as_deref(),
        Some("https://www.google.com/search?q=how+to+cook+rice")
    );
    assert_eq!(
        typed("café & co").as_deref(),
        Some("https://www.google.com/search?q=caf%C3%A9+%26+co")
    );
    assert_eq!(typed("   "), None);
}

#[test]
fn a_typed_scheme_that_is_not_the_webs_is_searched_for_and_never_loaded() {
    for words in [
        "file:///etc/passwd",
        "nr://files/plan.html",
        "javascript:alert(1)",
        "mailto:ada@example.com",
        "ada@example.com",
        "about:config",
        "rust",
        "foo.1",
        "example.c",
    ] {
        let opened = typed(words).expect(words);
        assert!(
            opened.starts_with(SEARCH),
            "{words} is searched for, not opened: {opened}"
        );
        assert_eq!(typed_address(words), None, "{words}");
    }
}

#[test]
fn a_web_tab_follows_only_the_webs_own_schemes() {
    for url in [
        "https://example.com/",
        "http://example.com/",
        "HTTPS://EXAMPLE.COM",
        "blob:https://example.com/0f3c",
        "about:blank",
        "about:srcdoc",
    ] {
        assert_eq!(go(url, true, false), Go::Load, "{url}");
    }
    assert_eq!(go("data:text/html,<p>hi", false, false), Go::Load);
    assert_eq!(
        go("data:text/html,<p>hi", true, true),
        Go::Refuse,
        "a whole page of data dressed as an address is a trick a browser refuses"
    );
}

#[test]
fn a_web_tab_never_reaches_the_drive_or_the_app() {
    for url in [
        "file:///etc/hosts",
        "FILE:///Users/someone/drive/plan.html",
        "nr://files/plan.html",
        "northroom://open",
        "about:config",
        "javascript:alert(1)",
        "x-apple.systempreferences:com.apple.preference.security",
        "vscode://file/etc/hosts",
        "",
    ] {
        for (main_frame, pressed) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(go(url, main_frame, pressed), Go::Refuse, "{url}");
        }
    }
}

#[test]
fn mail_and_calls_go_to_the_system_only_at_a_press() {
    for url in [
        "mailto:ada@example.com",
        "tel:+15551234",
        "facetime:ada@example.com",
    ] {
        assert_eq!(go(url, true, true), Go::System, "{url}");
        assert_eq!(
            go(url, true, false),
            Go::Refuse,
            "a page can't open Mail by itself: {url}"
        );
    }
}

#[test]
fn the_address_field_shows_the_host_and_a_page_in_the_clear_says_so() {
    assert_eq!(shown("https://www.example.com/a/b?c=1"), "example.com");
    assert_eq!(shown("https://docs.rs/serde/"), "docs.rs");
    assert_eq!(shown("http://example.com/"), "http://example.com");
    assert_eq!(shown("https://ada:secret@example.com/"), "example.com");
    assert_eq!(shown("about:blank"), "");
    assert_eq!(shown(""), "");
    assert_eq!(
        shown("blob:https://example.com/0f"),
        "blob:https://example.com/0f"
    );
}

#[test]
fn a_web_tab_is_named_by_its_page_else_its_host() {
    assert_eq!(
        title("  Rust \n  Docs ", "https://docs.rs/", "New Tab"),
        "Rust Docs"
    );
    assert_eq!(
        title("", "https://www.example.com/x", "New Tab"),
        "example.com"
    );
    assert_eq!(title(" ", "", "New Tab"), "New Tab");
}

#[test]
fn a_link_opens_in_the_default_browser_and_with_option_in_the_other() {
    let tab = if TABS { Follow::Tab } else { Follow::System };
    for address in ["https://example.com", "http://example.com"] {
        assert_eq!(follow(address, false, false), Follow::System, "{address}");
        assert_eq!(follow(address, false, true), tab, "{address}");
        assert_eq!(follow(address, true, false), tab, "{address}");
        assert_eq!(follow(address, true, true), Follow::System, "{address}");
    }
    for default in [false, true] {
        let mail = follow("mailto:ada@example.com", default, false);
        assert_eq!(mail, Follow::System);
        assert_eq!(follow("file:///etc/hosts", default, false), Follow::Nothing);
        assert_eq!(follow("nr://files/a.html", default, true), Follow::Nothing);
    }
}

#[test]
fn a_widget_opens_a_secure_address_with_a_host() {
    for site in ["https://example.com", "HTTPS://example.com/a?b#c"] {
        assert!(is_site(site), "{site}");
    }
    for other in [
        "http://example.com",
        "https://",
        "https:///a",
        "https://ada@/a",
        "https:example.com",
        " https://example.com",
        "file:///etc/hosts",
        "mailto:ada@example.com",
        "/https://example.com",
        "",
    ] {
        assert!(!is_site(other), "{other}");
    }
}

#[test]
fn a_page_zooms_by_safaris_steps_and_stops_at_the_ends() {
    use Step::{Actual, Closer, Farther};
    assert_eq!(zoomed(1.0, Closer), 1.15);
    assert_eq!(zoomed(1.0, Farther), 0.85);
    assert_eq!(zoomed(1.15, Farther), 1.0);
    assert_eq!(zoomed(3.0, Closer), 3.0);
    assert_eq!(zoomed(0.5, Farther), 0.5);
    assert_eq!([0.5, 1.0, 3.0].map(|now| zoomed(now, Actual)), [1.0; 3]);
    assert_eq!(
        zoomed(1.1, Closer),
        1.15,
        "a pinch between steps goes to the next"
    );
}

#[test]
fn a_response_is_downloaded_when_it_cant_show_or_its_server_says_attachment() {
    assert!(downloads(false, ""));
    assert!(downloads(true, "attachment; filename=\"a.pdf\""));
    assert!(downloads(true, "  Attachment"));
    assert!(!downloads(true, "inline; filename=a.pdf"));
    assert!(!downloads(true, ""));
    assert!(!downloads(true, "attach"));
}

#[test]
fn a_download_is_named_safely_and_never_over_a_file() {
    let folder = tempfile::tempdir().expect("folder");
    let at = |name: &str| download_path(folder.path(), name);
    assert_eq!(at("report.pdf"), folder.path().join("report.pdf"));
    assert_eq!(at("../../etc/passwd"), folder.path().join("passwd"));
    assert_eq!(at("C:\\Windows\\win.ini"), folder.path().join("win.ini"));
    assert_eq!(at("a:b\u{7}.txt"), folder.path().join("a-b-.txt"));
    assert_eq!(at(".hidden"), folder.path().join("hidden"));
    assert_eq!(at(" .. "), folder.path().join("download"));
    assert_eq!(at(""), folder.path().join("download"));
    std::fs::write(folder.path().join("report.pdf"), b"x").expect("first");
    assert_eq!(at("report.pdf"), folder.path().join("report 2.pdf"));
    std::fs::write(folder.path().join("report 2.pdf"), b"x").expect("second");
    assert_eq!(at("report.pdf"), folder.path().join("report 3.pdf"));
    std::fs::write(folder.path().join("notes"), b"x").expect("bare");
    assert_eq!(at("notes"), folder.path().join("notes 2"));
    let long = format!("{}.pdf", "é".repeat(200));
    let named = at(&long);
    let name = named
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert!(name.len() <= 255, "{}", name.len());
    assert!(
        name.ends_with("é.pdf"),
        "the cut keeps whole letters and the extension"
    );
}

#[test]
fn downloads_go_to_the_persons_downloads_or_a_checks_folder() {
    let home = crate::paths::home().expect("a home folder");
    assert_eq!(downloads_folder(|_| None), home.join("Downloads"));
    let check = |name: &str| (name == "NR_DOWNLOADS").then(|| "/tmp/run/downloads".to_owned());
    assert_eq!(downloads_folder(check), PathBuf::from("/tmp/run/downloads"));
}

#[test]
fn a_web_tab_names_itself_as_the_safari_on_this_computer() {
    assert_eq!(agent(Some("27.0")), "Version/27.0 Safari/605.1.15");
    assert_eq!(agent(Some("26.3.1")), "Version/26.3.1 Safari/605.1.15");
    assert_eq!(agent(None), format!("Version/{SAFARI} Safari/605.1.15"));
    assert_eq!(
        agent(Some("27.0 (evil) Chrome")),
        format!("Version/{SAFARI} Safari/605.1.15"),
        "only a version is taken from the bundle"
    );
}

#[test]
fn the_address_row_sits_over_the_page_with_its_field_centred() {
    let frame = Frame {
        x: 240.0,
        y: 42.0,
        width: 1040.0,
        height: 758.0,
    };
    let laid = layout(frame, false);
    assert_eq!(laid.find, None);
    assert_eq!(laid.row.height, ROW);
    assert_eq!(laid.field.width, FIELD_MOST);
    assert_eq!(laid.field.x, 240.0 + (1040.0 - FIELD_MOST) / 2.0);
    assert_eq!(laid.field.y, 42.0 + (ROW - FIELD_HEIGHT) / 2.0);
    assert_eq!((laid.page.y, laid.page.height), (42.0 + ROW, 758.0 - ROW));
    assert_eq!(laid.line.y, 42.0 + ROW - 1.0);
    // Back, Forward and Reload are at the row's left end, in the order a browser has them.
    let ways = [laid.back, laid.forward, laid.reload].map(|way| way.square.x);
    assert_eq!(ways, [248.0, 278.0, 308.0]);
    assert!(laid.reload.square.x + WAY < laid.field.x);
    assert_eq!(laid.back.glyph.x, 248.0 + 6.0);
    assert!(laid.glass.x > laid.field.x && laid.glass.y > laid.field.y);
    let finding = layout(frame, true);
    let find = finding.find.expect("the find field");
    assert_eq!(
        find.x + find.width,
        240.0 + 1040.0 - FIELD_INSET,
        "at the row's right end"
    );
    assert!(
        finding.field.x + finding.field.width <= find.x - FIND_GAP,
        "the address field keeps clear of it"
    );
    let narrow = layout(
        Frame {
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 20.0,
        },
        false,
    );
    let past = narrow.reload.square.x + WAY + FIELD_INSET;
    assert_eq!(
        (narrow.field.x, narrow.field.width),
        (past, 300.0 - past - FIELD_INSET),
        "a narrow tab's field takes what the buttons leave"
    );
    assert_eq!(narrow.page.height, 0.0);
    let slit = Frame {
        width: 60.0,
        ..frame
    };
    assert_eq!(layout(slit, true).field.width, 0.0, "never less than none");
}

#[test]
fn what_a_page_asks_says_who_asks() {
    use super::question::title;
    assert_eq!(title("example.com", "en"), "example.com says");
    assert_eq!(title("", "en"), "This page says");
}

#[test]
fn an_address_too_long_to_draw_is_typed_over_as_its_host() {
    let long = |letters: usize| format!("https://www.example.com/?{}", "a".repeat(letters));
    assert_eq!(typed_over(&long(10_000)), long(10_000));
    assert_eq!(typed_over(&long(100_000)), "example.com");
    // One with no host to show, and one all host, are cut.
    for start in [
        "blob:https://example.com/0f#",
        "data:text/plain,",
        "https://",
    ] {
        let url = format!("{start}{}", "é".repeat(100_000));
        assert!(typed_over(&url).len() <= ADDRESS_MOST, "{start}");
        assert!(shown(&url).len() <= ADDRESS_MOST, "{start}");
    }
}

/// A host's end says whose it is, so a host made to begin as another site's can't hide it.
#[test]
fn a_host_too_long_for_its_title_keeps_its_end() {
    use super::question::title_within;
    let mut sevens = |text: &str, _| 7.0 * text.chars().count() as f64;
    let mut within = |site: &str, room: f64| title_within(site, "en", room, &mut sevens);
    let host = "accounts.google.com.sign-in.evil.example";
    assert_eq!(within(host, 7.0 * 45.0), format!("{host} says"));
    assert_eq!(within(host, 7.0 * 20.0), "\u{2026}n.evil.example says");
    assert_eq!(
        within("bücher.example", 7.0 * 14.0),
        "\u{2026}.example says"[..].to_owned()
    );
    assert_eq!(within("", 0.0), "This page says", "there is no host to cut");
    assert_eq!(
        within("example.com", 0.0),
        "\u{2026} says",
        "a room of nothing"
    );
}

#[test]
fn a_web_location_file_opens_its_address() {
    let folder = tempfile::tempdir().expect("folder");
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).expect(name);
        path
    };
    let xml = write(
        "Docs.webloc",
        br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>URL</key><string>https://docs.rs/?a=1&amp;b=2</string></dict></plist>"#,
    );
    assert_eq!(
        location_in(&xml).as_deref(),
        Some("https://docs.rs/?a=1&b=2")
    );
    let binary = write("Site.webloc", &binary_webloc("https://example.com/"));
    assert_eq!(
        location_in(&binary).as_deref(),
        Some("https://example.com/")
    );
    let shortcut = write(
        "Site.URL",
        b"[DEFAULT]\r\nBASEURL=https://x.example/\r\n[InternetShortcut]\r\nURL=https://example.org/page\r\nIconIndex=0\r\n",
    );
    assert_eq!(
        location_in(&shortcut).as_deref(),
        Some("https://example.org/page")
    );
    let local = write(
        "Local.webloc",
        b"<plist><dict><key>URL</key><string>file:///etc/hosts</string></dict></plist>",
    );
    assert_eq!(
        location_in(&local),
        None,
        "a location of the drive is no web page"
    );
    let large = write("Large.url", &vec![b'a'; 70 * 1024]);
    assert_eq!(location_in(&large), None);
    std::fs::create_dir(folder.path().join("Folder.webloc")).expect("folder");
    assert_eq!(location_in(&folder.path().join("Folder.webloc")), None);
    assert_eq!(
        location_in(&write("Broken.webloc", b"bplist00\x01\x02")),
        None
    );
    assert!(is_location("a.WEBLOC") && is_location("b.url") && !is_location("c.html"));
}

/// A binary property list as macOS writes a `.webloc`: a dictionary of one key, `URL`, and its
/// string, with one-byte offsets and references.
fn binary_webloc(address: &str) -> Vec<u8> {
    let mut bytes = b"bplist00".to_vec();
    let mut offsets = Vec::new();
    offsets.push(bytes.len());
    bytes.extend([0xd1, 0x01, 0x02]);
    offsets.push(bytes.len());
    bytes.push(0x53);
    bytes.extend(b"URL");
    offsets.push(bytes.len());
    bytes.push(0x5f);
    bytes.push(0x10);
    bytes.push(u8::try_from(address.len()).expect("short"));
    bytes.extend(address.as_bytes());
    let table = bytes.len();
    bytes.extend(offsets.iter().map(|&at| u8::try_from(at).expect("small")));
    bytes.extend([0; 6]);
    bytes.extend([1, 1]);
    bytes.extend(3u64.to_be_bytes());
    bytes.extend(0u64.to_be_bytes());
    bytes.extend(u64::try_from(table).expect("small").to_be_bytes());
    bytes
}

#[test]
fn a_numbered_download_still_fits_the_file_system() {
    let folder = tempfile::tempdir().unwrap();
    let name = format!("{}.pdf", "a".repeat(251));
    std::fs::write(download_path(folder.path(), &name), []).unwrap();
    let next = download_path(folder.path(), &name);
    let leaf = next.file_name().unwrap().to_string_lossy();
    assert!(leaf.ends_with(" 2.pdf"));
    assert!(leaf.len() <= NAME_MOST);
    std::fs::write(next, []).unwrap();
}

#[test]
#[cfg(unix)]
fn a_location_must_be_a_plain_file_before_opening_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("link.url");
    std::fs::write(&path, "[InternetShortcut]\nURL=https://example.com/").unwrap();
    let alias = folder.path().join("alias.url");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    assert_eq!(location_in(&alias), None);
}
