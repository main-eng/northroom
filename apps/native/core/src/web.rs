//! The web tab (ADR-0028): a page from the web shown in a tab, in the system's own web view,
//! sealed from the drive. The core decides what typed words open, which addresses the web view
//! follows and which it hands to the system, what the address field shows, the tab's name,
//! when a response is downloaded and where it is written, how close a page is drawn, which
//! links open in a web tab, and where the address field sits. The shell's page host builds the
//! sealed web view (`webhost::WebTab`) and carries these out; it holds none of the rules.
//!
//! The seal is the opposite of a live page's (ADR-0015): a live page has no network and is
//! served from its folder through the page host's scheme with the bridge (`page::host`); a web
//! tab has the network and none of those. Its web view is given no scheme handler, no script
//! and no bridge, and follows only the web's own schemes (`go`), in a website data store of its
//! own that persists, so sign-ins last, and that no live page shares (`STORE`).

pub mod ffi;
pub mod question;
#[cfg(test)]
mod tests;

use crate::board::Frame;
use crate::window::text_size::Step;
use std::path::{Path, PathBuf};

/// Whether this system shows web tabs. On a Mac the web view is a real view in the window
/// (`kit::hosted`). On Windows and Linux a live page is drawn as pictures of an offscreen web
/// view, on Linux about 30 a second, with input passed to it: enough for an agent's page, not
/// for browsing. There an address opens in the system's browser, as before.
pub const TABS: bool = cfg!(target_os = "macos");

/// The website data store every web tab shares (WebKit's `dataStoreForIdentifier:`): its
/// cookies, storage and caches, kept for the next launch so a site stays signed in. A live page
/// never has it: each has a store of its own that is thrown away (`page::host`). A check's web
/// tabs have such a store too (`ffi::web_store`), so a check never reads the person's sign-ins.
pub const STORE: [u8; 16] = [
    0x6f, 0x1c, 0x2a, 0x9e, 0x4b, 0x7d, 0x4e, 0x3a, 0x9c, 0x51, 0x2d, 0x8f, 0x0b, 0x7a, 0x3e, 0x64,
];

/// A web tab's media and window rules, as Safari's: video may play by itself and sound only
/// after a press, a page may open a window only at a press, and a page may take the whole
/// screen (a film's) and send its media to another screen.
pub const TAB_WEB: crate::page::host::Web = crate::page::host::Web {
    video_plays_alone: true,
    sound_plays_alone: false,
    opens_windows: false,
    fullscreen: true,
    airplay: true,
};

/// Where typed words that are no address are searched for: the words follow, escaped.
pub const SEARCH: &str = "https://www.google.com/search?q=";

/// The Safari version a web tab names itself by when the system's Safari can't be read
/// (`agent`).
const SAFARI: &str = "27.0";

/// The schemes a press on a link hands to the system's own apps: mail, a call, a message and
/// FaceTime. Every other scheme but the web's is refused (`go`).
const SYSTEM_SCHEMES: [&str; 5] = ["mailto", "tel", "sms", "facetime", "facetime-audio"];

/// How close a page can be drawn, as Safari's View ▸ Zoom In and Zoom Out step.
const ZOOMS: [f64; 11] = [0.5, 0.75, 0.85, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// The address row over the page: its height, the field's height, how far the field stands in
/// from the row's ends and the widest it grows. The row's empty ends move the window, as the
/// title bar's middle does.
pub const ROW: f64 = 40.0;
const FIELD_HEIGHT: f64 = 28.0;
const FIELD_INSET: f64 = 8.0;
const FIELD_MOST: f64 = 720.0;
/// Back, Forward and Reload, at the row's left end: each a square as tall as the field, the
/// room between two, and the arrow in one, as the title bar draws its own.
const WAY: f64 = FIELD_HEIGHT;
const WAY_GAP: f64 = 2.0;
const WAY_GLYPH: f64 = 16.0;
/// The magnifying glass at the field's left end, and how far in it stands.
const GLASS: f64 = 14.0;
const GLASS_INSET: f64 = 9.0;
/// The find field (⌘F), at the row's right end while it is open, and the room between it and
/// the address field.
const FIND_WIDTH: f64 = 220.0;
const FIND_GAP: f64 = 8.0;

/// What the web view does with an address it is asked to follow (`go`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    /// It loads it.
    Load,
    /// It goes to the system's own app for it (Mail for `mailto:`), and the page stays.
    System,
    /// Nothing loads, and the page stays.
    Refuse,
}

/// Where a link opens (`follow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// In a web tab of its own, beside the tab in use.
    Tab,
    /// In the system's browser, or its mail app for a mail address.
    System,
    /// Nowhere: no scheme the app opens.
    Nothing,
}

/// A button of the address row: its square, and its glyph on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub square: Frame,
    pub glyph: Frame,
}

/// The address row's parts, in window points: Back, Forward and Reload, the address field with
/// the magnifying glass in it, the find field while it is open, the line under the row that
/// shows how far a page has loaded, and the page under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub row: Frame,
    pub back: Way,
    pub forward: Way,
    pub reload: Way,
    pub field: Frame,
    pub glass: Frame,
    pub find: Option<Frame>,
    pub line: Frame,
    pub page: Frame,
}

/// Lays the address row and the page out in `frame`, the tab's, with the find field at the
/// row's right end while it is open (`finding`). The address field is in the middle of the row,
/// or of what the find field leaves of it, as far as the buttons let it.
pub fn layout(frame: Frame, finding: bool) -> Layout {
    let row = Frame {
        height: ROW.min(frame.height),
        ..frame
    };
    let top = frame.y + (row.height - FIELD_HEIGHT).max(0.0) / 2.0;
    let height = FIELD_HEIGHT.min(row.height);
    let find = finding.then_some(Frame {
        x: frame.x + frame.width - FIELD_INSET - FIND_WIDTH,
        y: top,
        width: FIND_WIDTH,
        height,
    });
    let way = |place: f64| {
        let square = Frame {
            x: frame.x + FIELD_INSET + place * (WAY + WAY_GAP),
            y: top,
            width: WAY,
            height,
        };
        let glyph = Frame {
            x: square.x + (WAY - WAY_GLYPH) / 2.0,
            y: top + (height - WAY_GLYPH) / 2.0,
            width: WAY_GLYPH,
            height: WAY_GLYPH,
        };
        Way { square, glyph }
    };
    let taken = if finding { FIND_WIDTH + FIND_GAP } else { 0.0 };
    let left = way(3.0).square.x - WAY_GAP + FIELD_INSET;
    let right = frame.x + frame.width - FIELD_INSET - taken;
    let width = (right - left).clamp(0.0, FIELD_MOST);
    let middle = frame.x + (frame.width - taken) / 2.0;
    let field = Frame {
        x: (middle - width / 2.0).min(right - width).max(left),
        y: top,
        width,
        height,
    };
    let glass = Frame {
        x: field.x + GLASS_INSET,
        y: top + (height - GLASS) / 2.0,
        width: GLASS,
        height: GLASS,
    };
    let line = Frame {
        y: frame.y + row.height - 1.0,
        height: 1.0,
        ..frame
    };
    let page = Frame {
        y: frame.y + row.height,
        height: (frame.height - row.height).max(0.0),
        ..frame
    };
    Layout {
        row,
        back: way(0.0),
        forward: way(1.0),
        reload: way(2.0),
        field,
        glass,
        find,
        line,
        page,
    }
}

/// What the address field's `text` opens: the address it reads as (`typed_address`), else a
/// search for the words. `None` for nothing typed.
pub fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(typed_address(text).unwrap_or_else(|| format!("{SEARCH}{}", query(text))))
}

/// `text` as a web address when it reads as one: an `http` or `https` address with its host, or
/// a host (a name with a dot, `localhost` or an IP address, with a port and a path if any),
/// given `https://`, or `http://` for this computer and an IP address, where a server being
/// built answers. Words, a mail address and any other scheme (`file:` among them) are not
/// addresses, and are searched for.
pub fn typed_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = web_rest(text) {
        return (reads_as_host(rest) != Host::Not).then(|| text.to_owned());
    }
    match reads_as_host(text) {
        Host::Name => Some(format!("https://{text}")),
        Host::Local => Some(format!("http://{text}")),
        Host::Not => None,
    }
}

/// What a typed host is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    /// A name of the web, with a dot.
    Name,
    /// This computer, or an IP address.
    Local,
    Not,
}

/// What follows `http://` or `https://` in `text`, whatever their case.
fn web_rest(text: &str) -> Option<&str> {
    let (scheme, rest) = text.split_once("://")?;
    ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web))
        .then_some(rest)
}

/// The host `text` starts with, as a person types one: up to its path, a name with a dot,
/// `localhost` or an IPv4 address, with a port of digits if any, and no name and password.
fn reads_as_host(text: &str) -> Host {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let authority = &text[..end];
    let host = match authority.rsplit_once(':') {
        _ if authority.contains('@') => return Host::Not,
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return Host::Not,
        None => authority,
    };
    if host.eq_ignore_ascii_case("localhost") || is_ipv4(host) {
        Host::Local
    } else if is_domain(host) {
        Host::Name
    } else {
        Host::Not
    }
}

fn is_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok())
}

/// A name of labels joined by dots, the last of letters only, two or more of them.
fn is_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let label = |label: &&str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    labels.len() >= 2
        && labels.iter().all(label)
        && labels
            .last()
            .is_some_and(|top| top.chars().count() >= 2 && top.chars().all(char::is_alphabetic))
}

/// `words` as a search's query: a space is `+`, and every byte but a letter, a digit and
/// `-_.~` is written by its number.
fn query(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for byte in words.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A URL's scheme in lower case; empty when it has none.
pub(crate) fn scheme_of(url: &str) -> String {
    let Some((scheme, _)) = url.split_once(':') else {
        return String::new();
    };
    let mut characters = scheme.chars();
    let named = characters.next().is_some_and(|c| c.is_ascii_alphabetic())
        && characters.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    if named {
        scheme.to_ascii_lowercase()
    } else {
        String::new()
    }
}

/// What the web view does with `url`, asked in its main frame or in a frame inside the page,
/// by a press on a link (`pressed`) or not. The web's schemes load: `http`, `https`, a blank
/// page and a page's own `blob:` data, with `data:` in a frame only. A mail, phone or FaceTime
/// address goes to the system at a press. Everything else is refused, the drive's `file:` and
/// the page host's `nr:` first among them: a web tab never reaches the drive or the app.
pub fn go(url: &str, main_frame: bool, pressed: bool) -> Go {
    match scheme_of(url).as_str() {
        "http" | "https" | "blob" => Go::Load,
        "about" if is_blank(url) => Go::Load,
        "data" if !main_frame => Go::Load,
        scheme if pressed && SYSTEM_SCHEMES.contains(&scheme) => Go::System,
        _ => Go::Refuse,
    }
}

/// `about:blank` and `about:srcdoc`, the two pages a frame starts on.
fn is_blank(url: &str) -> bool {
    let page = url.split(['?', '#']).next().unwrap_or_default();
    page.eq_ignore_ascii_case("about:blank") || page.eq_ignore_ascii_case("about:srcdoc")
}

/// Whether a response is downloaded instead of shown: one the web view can't show
/// (`shows`), or one its server sends as an attachment (`Content-Disposition`).
pub fn downloads(shows: bool, disposition: &str) -> bool {
    !shows
        || disposition
            .trim_start()
            .get(..10)
            .is_some_and(|start| start.eq_ignore_ascii_case("attachment"))
}

/// Where a download named `suggested` is written in `folder`: the name with no folder in it
/// and nothing a file name can't hold, and a number after it, as Finder numbers a copy, when
/// a file already has it.
pub fn download_path(folder: &Path, suggested: &str) -> PathBuf {
    let name = file_name(suggested);
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name.as_str(), None),
    };
    (1..=10_000)
        .map(|number| {
            let stem = if number == 1 {
                stem.to_owned()
            } else {
                let suffix = format!(" {number}");
                let room = NAME_MOST - suffix.len();
                let available = room.checked_sub(extension.map_or(0, |ext| ext.len() + 1));
                let Some(limit) = available.filter(|limit| *limit > 0) else {
                    return folder.join(format!(
                        "{}{suffix}",
                        &name[..name.floor_char_boundary(room)]
                    ));
                };
                format!("{}{suffix}", &stem[..stem.floor_char_boundary(limit)])
            };
            folder.join(match extension {
                Some(extension) => format!("{stem}.{extension}"),
                None => stem,
            })
        })
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| folder.join(name.as_str()))
}

/// The longest name a download keeps, in bytes, as the file systems the app runs on allow.
const NAME_MOST: usize = 255;

/// `suggested` as a file's name: its last part, a separator, colon or control character as a
/// dash, without the dots and spaces at its ends, at most `NAME_MOST` bytes, keeping its
/// extension; `download` when nothing is left.
fn file_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| if c == ':' || c.is_control() { '-' } else { c })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        return "download".to_owned();
    }
    if trimmed.len() <= NAME_MOST {
        return trimmed.to_owned();
    }
    let extension = trimmed
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| extension.len() < 16)
        .unwrap_or_default();
    let room = NAME_MOST - extension.len() - usize::from(!extension.is_empty());
    let stem = trimmed[..trimmed.len() - extension.len()].trim_end_matches('.');
    let stem = &stem[..stem.floor_char_boundary(room)];
    if extension.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}.{extension}")
    }
}

/// The folder downloads go to: the person's Downloads, as Safari's, or the folder a check
/// names (`NR_DOWNLOADS`).
pub fn downloads_folder(variable: impl Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(named) = variable("NR_DOWNLOADS").filter(|value| !value.is_empty()) {
        return PathBuf::from(named);
    }
    crate::paths::home().unwrap_or_default().join("Downloads")
}

/// What the address field shows of `url` while it is not being typed in: its host, without
/// `www.`, as Safari shows it. An address that is not `https` keeps its scheme, so a page
/// sent in the clear says so; a blank page shows nothing, and one too long is cut (`ADDRESS_MOST`).
pub fn shown(url: &str) -> String {
    let url = &url[..url.floor_char_boundary(ADDRESS_MOST)];
    if is_blank(url) || url.is_empty() {
        return String::new();
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return match url.strip_prefix("http://") {
            Some(rest) => format!("http://{}", host_of(rest)),
            None => url.to_owned(),
        };
    };
    let host = host_of(rest);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// The most of an address the field holds, in bytes. A page can give itself an address of any
/// length, and the field sets all it holds each time it draws.
const ADDRESS_MOST: usize = 20_000;

/// What the address field holds of `url` to type over: all of it, or of one too long only what
/// the field shows (`shown`).
pub fn typed_over(url: &str) -> String {
    if url.len() > ADDRESS_MOST {
        shown(url)
    } else {
        url.to_owned()
    }
}

/// The host at the start of `rest`, what follows a scheme's `//`: up to its path, without a
/// name and password.
fn host_of(rest: &str) -> &str {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

/// Whether `asked` is a website, which a widget may open where it opens files
/// (`Columns::site_from_page`): a secure address with a host, as on the phone.
pub fn is_site(asked: &str) -> bool {
    let rest = asked.split_once("://").map_or("", |(_, rest)| rest);
    scheme_of(asked) == "https" && !host_of(rest).is_empty()
}

/// The name a web tab shows: the page's title, else its host (`shown`), else `untitled`.
pub fn title(page: &str, url: &str, untitled: &str) -> String {
    let page: Vec<&str> = page.split_whitespace().collect();
    if !page.is_empty() {
        return page.join(" ");
    }
    let host = shown(url);
    if host.is_empty() {
        untitled.to_owned()
    } else {
        host
    }
}

/// Where a link to `address` opens: an `http` or `https` address in the person's default
/// browser, which is a web tab when that is Northroom (`default`), or with `elsewhere` (⌥ held)
/// in the other of the two; a mail address in the system's mail app. Where there are no web tabs
/// (`TABS`) the web always goes to the system's browser.
pub fn follow(address: &str, default: bool, elsewhere: bool) -> Follow {
    match scheme_of(address).as_str() {
        "http" | "https" if TABS && default != elsewhere => Follow::Tab,
        "http" | "https" | "mailto" => Follow::System,
        _ => Follow::Nothing,
    }
}

/// How close a page drawn at `now` is drawn after `step`, as Safari steps.
pub fn zoomed(now: f64, step: Step) -> f64 {
    let (next, end) = match step {
        Step::Actual => return 1.0,
        Step::Closer => (
            ZOOMS.iter().find(|&&zoom| zoom > now + 1e-6),
            ZOOMS[ZOOMS.len() - 1],
        ),
        Step::Farther => (
            ZOOMS.iter().rev().find(|&&zoom| zoom < now - 1e-6),
            ZOOMS[0],
        ),
    };
    next.copied().unwrap_or(end)
}

/// What a web tab adds to its web view's name for itself (WebKit's
/// `applicationNameForUserAgent`): Safari's, with the version of the Safari on this computer
/// (`safari`, as its bundle says), so a site sees the browser it is: Safari's engine, as
/// Orion names itself. Sites that refuse an app's web view by its name (Google's sign-in
/// among them) then serve it as Safari.
pub fn agent(safari: Option<&str>) -> String {
    let version = safari
        .filter(|version| {
            !version.is_empty()
                && version.len() <= 16
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        })
        .unwrap_or(SAFARI);
    format!("Version/{version} Safari/605.1.15")
}

/// Whether a file named `name` is a web location a web tab opens: a `.webloc` (the Mac's) or a
/// `.url` (Windows' Internet shortcut).
pub fn is_location(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".webloc") || lower.ends_with(".url")
}

/// The most of a web location file that is read.
const LOCATION_MOST: u64 = 64 * 1024;

/// The web address the web location file at `path` holds (`is_location`): a `.webloc`'s `URL`,
/// in XML or binary property list form, or a `.url`'s `URL=` line. `None` when it holds none,
/// is no plain file, is too large, or names anything but an `http` or `https` address.
pub fn location_in(path: &Path) -> Option<String> {
    use std::io::Read as _;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LOCATION_MOST + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LOCATION_MOST {
        return None;
    }
    let name = path.file_name()?.to_string_lossy();
    let address = if name.to_ascii_lowercase().ends_with(".url") {
        shortcut_address(&String::from_utf8_lossy(&bytes))
    } else if bytes.starts_with(b"bplist00") {
        binary_plist_address(&bytes)
    } else {
        xml_plist_address(&String::from_utf8_lossy(&bytes))
    }?;
    let address = address.trim().to_owned();
    matches!(scheme_of(&address).as_str(), "http" | "https").then_some(address)
}

/// The `URL=` line of an Internet shortcut's `[InternetShortcut]` section.
fn shortcut_address(text: &str) -> Option<String> {
    let mut section = "";
    text.lines().map(str::trim).find_map(|line| {
        if line.starts_with('[') {
            section = line;
            return None;
        }
        let (key, value) = line.split_once('=')?;
        (section.eq_ignore_ascii_case("[InternetShortcut]")
            && key.trim().eq_ignore_ascii_case("URL"))
        .then(|| value.trim().to_owned())
    })
}

/// The string after `<key>URL</key>` in an XML property list, its entities read.
fn xml_plist_address(text: &str) -> Option<String> {
    let after = &text[text.find("<key>URL</key>")? + "<key>URL</key>".len()..];
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")? + start;
    if after[..start - "<string>".len()].trim().is_empty() {
        Some(entities(&after[start..end]))
    } else {
        None
    }
}

/// `text` with XML's five entities read.
fn entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The `URL` string of a binary property list whose top object is a dictionary, read by
/// Apple's format (`CFBinaryPList.c`): the trailer's last 32 bytes give the size of each
/// offset and reference, the object count, the top object and where the offsets are.
fn binary_plist_address(bytes: &[u8]) -> Option<String> {
    let plist = BinaryPlist::read(bytes)?;
    let (keys, values) = plist.dictionary(plist.top)?;
    keys.iter()
        .position(|&key| plist.string(key).as_deref() == Some("URL"))
        .and_then(|at| plist.string(*values.get(at)?))
}

/// A binary property list's objects, found by their offsets.
struct BinaryPlist<'a> {
    bytes: &'a [u8],
    offsets: Vec<usize>,
    reference: usize,
    top: usize,
}

impl<'a> BinaryPlist<'a> {
    fn read(bytes: &'a [u8]) -> Option<Self> {
        let trailer = bytes.get(bytes.len().checked_sub(32)?..)?;
        let (offset_size, reference) = (usize::from(trailer[6]), usize::from(trailer[7]));
        let count = usize::try_from(be(&trailer[8..16])?).ok()?;
        let top = usize::try_from(be(&trailer[16..24])?).ok()?;
        let table = usize::try_from(be(&trailer[24..32])?).ok()?;
        if offset_size == 0 || reference == 0 || count > bytes.len() || top >= count {
            return None;
        }
        let offsets = (0..count)
            .map(|at| {
                let start = table.checked_add(at.checked_mul(offset_size)?)?;
                usize::try_from(be(bytes.get(start..start.checked_add(offset_size)?)?)?).ok()
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            bytes,
            offsets,
            reference,
            top,
        })
    }

    /// The marker byte of object `object` and where its body starts, after its count when the
    /// marker's low half says one follows, with that count.
    fn head(&self, object: usize) -> Option<(u8, usize, usize)> {
        let at = *self.offsets.get(object)?;
        let marker = *self.bytes.get(at)?;
        let low = usize::from(marker & 0x0f);
        if low != 0x0f {
            return Some((marker >> 4, at + 1, low));
        }
        let size_marker = *self.bytes.get(at + 1)?;
        let size = 1usize.checked_shl(u32::from(size_marker & 0x0f))?;
        let count = usize::try_from(be(self.bytes.get(at + 2..at + 2 + size)?)?).ok()?;
        Some((marker >> 4, at + 2 + size, count))
    }

    fn dictionary(&self, object: usize) -> Option<(Vec<usize>, Vec<usize>)> {
        let (kind, body, count) = self.head(object)?;
        if kind != 0xd {
            return None;
        }
        let reference = |at: usize| -> Option<usize> {
            let start = body.checked_add(at.checked_mul(self.reference)?)?;
            usize::try_from(be(self
                .bytes
                .get(start..start.checked_add(self.reference)?)?)?)
            .ok()
        };
        let keys = (0..count).map(reference).collect::<Option<Vec<_>>>()?;
        let values = (count..count.checked_mul(2)?)
            .map(reference)
            .collect::<Option<Vec<_>>>()?;
        Some((keys, values))
    }

    /// Object `object` as text: an ASCII string, or a UTF-16 one.
    fn string(&self, object: usize) -> Option<String> {
        let (kind, body, count) = self.head(object)?;
        match kind {
            0x5 => Some(String::from_utf8_lossy(self.bytes.get(body..body + count)?).into_owned()),
            0x6 => {
                let units: Vec<u16> = self
                    .bytes
                    .get(body..body + count.checked_mul(2)?)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair))
                    .collect();
                Some(String::from_utf16_lossy(&units))
            }
            _ => None,
        }
    }
}

/// A big-endian number of up to eight bytes.
fn be(bytes: &[u8]) -> Option<u64> {
    (bytes.len() <= 8).then(|| {
        bytes
            .iter()
            .fold(0u64, |number, &byte| (number << 8) | u64::from(byte))
    })
}
