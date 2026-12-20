//! The names rule: what a programmer writes one way and says another, written as it is said.
//! "v1.13.0" is "version 1 point 13 point 0", "2026-12-19" is "December 19, 2026",
//! "--add-dir" is "dash dash add dir", "/mode" is "slash mode", "client.rs" is
//! "client dot R S", "GPUI" is "G P U I", "cta_color" is "cta color", "40x" is "40 times",
//! "~25" is "about 25", "3-4%" is "3 to 4%", "7.5 GB" is "7.5 gigabytes".
//!
//! Each reader below knows one such form and says nothing of any other word; a word no reader
//! knows is said as written.

/// The words on either side of a word, as written.
#[derive(Clone, Copy)]
pub struct Near<'a> {
    pub before: Option<&'a str>,
    pub after: Option<&'a str>,
}

/// A reader of one form: what is said for `word`, or none when the word is not of its form.
type Reads = fn(&str) -> Option<String>;

/// The readers of a word by itself, the first that knows the word saying it.
const READERS: [Reads; 18] = [
    address, either, path, hash, colour, date, about, version, times, measured, flag, command,
    skill, file, snake, numbered, compound, plain,
];
/// The readers of a name inside another: a file's, or one of two words joined.
const NAMERS: [Reads; 3] = [snake, compound, plain];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// A month is shortened to this many letters, or September to four.
const MONTH_SHORT: usize = 3;
const SEPTEMBER_SHORT: &str = "Sept";
/// A unit as written after a number, and its word for one and for more.
const UNITS: [(&str, &str, &str); 11] = [
    ("GB", "gigabyte", "gigabytes"),
    ("MB", "megabyte", "megabytes"),
    ("KB", "kilobyte", "kilobytes"),
    ("TB", "terabyte", "terabytes"),
    ("kHz", "kilohertz", "kilohertz"),
    ("Hz", "hertz", "hertz"),
    ("ms", "millisecond", "milliseconds"),
    ("s", "second", "seconds"),
    ("min", "minute", "minutes"),
    ("px", "pixel", "pixels"),
    ("fps", "frame a second", "frames a second"),
];
const ONE: &str = "1";
/// A name said in a way of its own.
const KNOWN: [(&str, &str); 18] = [
    ("JSON", "jason"),
    ("JSONL", "jason L"),
    ("README", "read me"),
    ("JPEG", "jay peg"),
    ("YAML", "yamel"),
    ("TOML", "tomel"),
    ("WASM", "wazzem"),
    ("ASCII", "askey"),
    ("macOS", "mac O S"),
    ("iOS", "i O S"),
    ("ffmpeg", "F F M peg"),
    ("rustfmt", "rust format"),
    ("stdin", "standard in"),
    ("stdout", "standard out"),
    ("stderr", "standard error"),
    ("npm", "N P M"),
    ("wgpu", "W G P U"),
    ("sudo", "sue doo"),
];
/// Short words in capitals that are said as words. Any other word of up to `SPELT_TO`
/// capitals is letters to spell ("CLI", "GPUI"), as is a longer one with no vowel ("HTTPS").
const WORDS: [&str; 96] = [
    "AIR", "ALL", "ALSO", "AM", "AN", "AND", "ANY", "ARE", "AS", "AT", "BACK", "BAD", "BE", "BETA",
    "BIG", "BOTH", "BUG", "BUT", "BY", "CAN", "DID", "DO", "DOES", "DONE", "EACH", "EDIT", "END",
    "EVEN", "FAIL", "FAST", "FIX", "FOR", "FREE", "FROM", "GET", "GIF", "GO", "GOOD", "HAS",
    "HAVE", "HEAD", "HERE", "HOW", "IF", "IN", "INFO", "IS", "IT", "JUST", "KEEP", "LAST", "MAC",
    "MAIN", "MAY", "MORE", "MOST", "MUST", "MY", "NASA", "NEW", "NEXT", "NO", "NONE", "NOT",
    "NOTE", "NOW", "NULL", "OF", "OFF", "OK", "OLD", "ON", "ONE", "ONLY", "OPEN", "OR", "OUT",
    "PASS", "PIN", "PM", "RAM", "RUN", "SAFE", "SAME", "SHA", "SKIP", "SO", "SOC", "STOP", "THE",
    "TO", "TODO", "TRUE", "UP", "US", "YES",
];
const SPELT_TO: usize = 4;
const VOWELS: [char; 6] = ['A', 'E', 'I', 'O', 'U', 'Y'];
/// The endings of a file's name. One of `ENDINGS_SAID` is said its own way and one of
/// `ENDINGS_WHOLE` as a word; any other is spelt ("dot R S").
const ENDINGS: [&str; 46] = [
    "ai", "app", "css", "csv", "docx", "env", "gguf", "gif", "gltf", "html", "jpeg", "jpg", "js",
    "json", "jsonl", "lock", "log", "m4a", "md", "mov", "mp4", "onnx", "pdf", "png", "pptx", "py",
    "rs", "sh", "svg", "swift", "toml", "ts", "tsx", "txt", "usdz", "wav", "webp", "xlsx", "yaml",
    "yml", "zip", "c", "h", "go", "rb", "kt",
];
const ENDINGS_SAID: [(&str, &str); 5] = [
    ("json", "jason"),
    ("jsonl", "jason L"),
    ("toml", "tomel"),
    ("yaml", "yamel"),
    ("jpeg", "jay peg"),
];
const ENDINGS_WHOLE: [&str; 8] = ["app", "env", "gif", "lock", "log", "swift", "wav", "zip"];
/// A path is one that starts at one of these, or that has this many slashes, or whose last
/// name is a file's: "start/stop" and "UI/UX" are two words, not a path.
const ROOTS: [&str; 3] = ["~/", "./", "../"];
const DEEP: usize = 2;
/// A name in a path holds letters, numbers and these.
const IN_A_NAME: [char; 7] = ['.', '_', '-', '@', '+', '~', '$'];
/// A commit's hash is this many of the digits and the letters a to f, with both among them.
const HASH: std::ops::RangeInclusive<usize> = 7..=40;
/// What is said for a colour written as its six or three digits.
const HEX_COLOUR: &str = "a hex colour";
const HEX: [usize; 2] = [3, 6];

/// What is said for `word` between the words `near` it.
pub fn said_near(word: &str, near: Near) -> String {
    month(word, near)
        .or_else(|| unit_after(word, near))
        .or_else(|| span(word, near))
        .unwrap_or_else(|| said(word))
}

/// What is said for `word` by itself.
fn said(word: &str) -> String {
    said_by(&READERS, word)
}

/// What is said for a name inside another.
fn named(word: &str) -> String {
    said_by(&NAMERS, word)
}

fn said_by(readers: &[Reads], word: &str) -> String {
    readers
        .iter()
        .find_map(|read| read(word))
        .unwrap_or_else(|| word.to_owned())
}

fn digits(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|digit| digit.is_ascii_digit())
}

/// A number as written: "7.5", "1,513".
fn number(word: &str) -> bool {
    word.starts_with(|first: char| first.is_ascii_digit())
        && word
            .chars()
            .all(|digit| digit.is_ascii_digit() || matches!(digit, '.' | ','))
}

fn spelt(letters: &str) -> String {
    let mut out = String::with_capacity(letters.len() * 2);
    for letter in letters.chars() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(letter.to_ascii_uppercase());
    }
    out
}

/// "Dec 10" and "10 Dec": the month in full, beside a number.
fn month(word: &str, near: Near) -> Option<String> {
    let short = word.len() == MONTH_SHORT || word == SEPTEMBER_SHORT;
    let name = MONTHS
        .iter()
        .find(|name| short && name.starts_with(word) && **name != word)?;
    let dated = near.after.is_some_and(number)
        || near
            .before
            .is_some_and(|before| before.ends_with(|last: char| last.is_ascii_digit()));
    dated.then(|| (*name).to_owned())
}

/// "7.5 GB": the unit's word, after a number.
fn unit_after(word: &str, near: Near) -> Option<String> {
    let amount = near.before?.trim_start_matches('~');
    if !number(amount) {
        return None;
    }
    unit(word, amount).map(str::to_owned)
}

fn unit(symbol: &str, amount: &str) -> Option<&'static str> {
    let (_, one, many) = UNITS.iter().find(|(known, ..)| *known == symbol)?;
    Some(if amount == ONE { one } else { many })
}

/// "3-4%" and "10-15 minutes": "3 to 4%".
fn span(word: &str, near: Near) -> Option<String> {
    let (from, to) = word.split_once('-')?;
    let counted = to
        .find(|digit: char| !(digit.is_ascii_digit() || digit == '.'))
        .unwrap_or(to.len());
    let (till, of) = to.split_at(counted);
    let measures = of.starts_with(|first: char| first == '%' || first.is_ascii_alphabetic())
        || (of.is_empty() && near.after.is_some_and(worded));
    (number(from) && number(till) && measures).then(|| format!("{from} to {}", said(to)))
}

fn worded(word: &str) -> bool {
    word.starts_with(|first: char| first.is_ascii_alphabetic())
}

/// A bare address is said as its host: "github.com".
fn address(word: &str) -> Option<String> {
    let rest = word
        .strip_prefix("https://")
        .or_else(|| word.strip_prefix("http://"))?;
    let host = rest.split('/').next()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// "UI/UX", "start/stop": the words, one after the other.
fn either(word: &str) -> Option<String> {
    let words: Vec<&str> = word.split('/').collect();
    let lettered = words.len() > 1
        && words.iter().all(|word| {
            !word.is_empty() && word.chars().all(|letter| letter.is_ascii_alphabetic())
        });
    lettered.then(|| {
        words
            .iter()
            .map(|word| named(word))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// A path is said as its last name, and a file's name without the line after it:
/// "core/src/client.rs:724" is "client dot R S".
fn path(word: &str) -> Option<String> {
    let whole = without_line(word);
    if !whole.contains('/') {
        return (whole != word).then(|| said(whole));
    }
    let names: Vec<&str> = whole.split('/').filter(|name| !name.is_empty()).collect();
    let last = *names.last()?;
    let named = names.iter().all(|name| {
        name.chars()
            .all(|sign| sign.is_alphanumeric() || IN_A_NAME.contains(&sign))
    });
    let rooted = ROOTS.iter().any(|root| whole.starts_with(root));
    let deep = whole.matches('/').count() >= DEEP;
    (named && (rooted || deep || ending(last).is_some())).then(|| said(last))
}

/// A file's name without the line named after it ("client.rs:724", "client.rs:12-40"). A
/// time ("11:47") has no file before its colon and stays whole.
fn without_line(word: &str) -> &str {
    let Some((name, line)) = word.split_once(':') else {
        return word;
    };
    let numbered = line.starts_with(|first: char| first.is_ascii_digit())
        && line
            .chars()
            .all(|sign| sign.is_ascii_digit() || matches!(sign, ':' | '-'));
    if numbered && ending(name).is_some() {
        name
    } else {
        word
    }
}

/// The ending of a file's name, when it is one the app knows.
fn ending(name: &str) -> Option<&str> {
    let (_, ending) = name.rsplit_once('.')?;
    let lower = ending.to_ascii_lowercase();
    ENDINGS.contains(&lower.as_str()).then_some(ending)
}

/// A commit's hash is not read.
fn hash(word: &str) -> Option<String> {
    let hex = HASH.contains(&word.len())
        && word
            .chars()
            .all(|sign| sign.is_ascii_digit() || ('a'..='f').contains(&sign));
    let mixed = word.chars().any(|sign| sign.is_ascii_digit())
        && word.chars().any(|sign| sign.is_ascii_alphabetic());
    (hex && mixed).then(String::new)
}

/// "#3EE6FF" is "a hex colour"; "#42" is "number 42".
fn colour(word: &str) -> Option<String> {
    let code = word.strip_prefix('#')?;
    let hex = HEX.contains(&code.len()) && code.chars().all(|sign| sign.is_ascii_hexdigit());
    if digits(code) && code.len() != HEX[1] {
        return Some(format!("number {code}"));
    }
    hex.then(|| HEX_COLOUR.to_owned())
}

/// "2026-12-19" is "December 19, 2026".
fn date(word: &str) -> Option<String> {
    let parts: Vec<&str> = word.split('-').collect();
    let [year, month, day] = parts[..] else {
        return None;
    };
    let shaped =
        year.len() == 4 && month.len() == 2 && day.len() == 2 && digits(year) && digits(day);
    let name = MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?;
    shaped.then(|| format!("{name} {}, {year}", day.trim_start_matches('0')))
}

/// "~25" is "about 25".
fn about(word: &str) -> Option<String> {
    let amount = word.strip_prefix('~')?;
    amount
        .starts_with(|first: char| first.is_ascii_digit())
        .then(|| format!("about {}", said(amount)))
}

/// "v1.13.0" is "version 1 point 13 point 0", and "0.118.1" is "0 point 118 point 1". A
/// number with one point ("7.5") is left to the voice.
fn version(word: &str) -> Option<String> {
    let (lead, numbers, least) = match word.strip_prefix('v') {
        Some(numbers) => ("version ", numbers, 1),
        None => ("", word, 3),
    };
    let parts: Vec<&str> = numbers.split('.').collect();
    let numbered = parts.len() >= least && parts.iter().all(|part| digits(part));
    numbered.then(|| format!("{lead}{}", parts.join(" point ")))
}

/// "40x" is "40 times".
fn times(word: &str) -> Option<String> {
    let amount = word.strip_suffix('x')?;
    number(amount).then(|| format!("{amount} times"))
}

/// "16GB" is "16 gigabytes".
fn measured(word: &str) -> Option<String> {
    let at = word.find(|sign: char| sign.is_ascii_alphabetic())?;
    let (amount, symbol) = word.split_at(at);
    if !number(amount) {
        return None;
    }
    Some(format!("{amount} {}", unit(symbol, amount)?))
}

/// "--add-dir" is "dash dash add dir".
fn flag(word: &str) -> Option<String> {
    let name = word.strip_prefix("--")?;
    worded(name).then(|| {
        let words = name.replace('-', " ").replace('=', " equals ");
        format!("dash dash {words}")
    })
}

/// "/mode" is "slash mode".
fn command(word: &str) -> Option<String> {
    let name = word.strip_prefix('/')?;
    let lettered = name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_'));
    lettered.then(|| format!("slash {name}"))
}

/// "$review" is "dollar review". A price ("$99") is left to the voice.
fn skill(word: &str) -> Option<String> {
    let name = word.strip_prefix('$')?;
    let lettered = worded(name)
        && name
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_'));
    lettered.then(|| format!("dollar {name}"))
}

/// "client.rs" is "client dot R S", and ".env" is "dot env".
fn file(word: &str) -> Option<String> {
    let (stem, written) = word.rsplit_once('.')?;
    ending(word)?;
    let mut said: Vec<String> = stem
        .split('.')
        .filter(|name| !name.is_empty())
        .map(named)
        .collect();
    said.push(ending_said(written));
    let dot = if stem.is_empty() { "dot " } else { "" };
    Some(format!("{dot}{}", said.join(" dot ")))
}

fn ending_said(ending: &str) -> String {
    let lower = ending.to_ascii_lowercase();
    if let Some((_, said)) = ENDINGS_SAID.iter().find(|(known, _)| *known == lower) {
        return (*said).to_owned();
    }
    if ENDINGS_WHOLE.contains(&lower.as_str()) {
        return lower;
    }
    spelt(ending)
}

/// "cta_color" is "cta color".
fn snake(word: &str) -> Option<String> {
    let words: Vec<&str> = word.split('_').filter(|word| !word.is_empty()).collect();
    let lettered = word.contains('_')
        && !words.is_empty()
        && words
            .iter()
            .all(|word| word.chars().all(|sign| sign.is_ascii_alphanumeric()));
    lettered.then(|| {
        words
            .iter()
            .map(|word| named(word))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// "ADR-0022" is "A D R 22".
fn numbered(word: &str) -> Option<String> {
    let (name, number) = word.split_once('-')?;
    if !(capitals(name) && digits(number)) {
        return None;
    }
    let number = number.trim_start_matches('0');
    let number = if number.is_empty() { "0" } else { number };
    Some(format!(
        "{} {number}",
        plain(name).unwrap_or_else(|| name.to_owned())
    ))
}

/// "CLI-only" is "C L I-only": words joined by hyphens, where one of them is said another way.
fn compound(word: &str) -> Option<String> {
    let words: Vec<&str> = word.split('-').collect();
    let lettered = words.len() > 1
        && words
            .iter()
            .all(|word| !word.is_empty() && word.chars().all(|sign| sign.is_ascii_alphanumeric()));
    if !lettered || !words.iter().any(|word| plain(word).is_some()) {
        return None;
    }
    let said: Vec<String> = words
        .iter()
        .map(|word| plain(word).unwrap_or_else(|| (*word).to_owned()))
        .collect();
    Some(said.join("-"))
}

/// A name said in a way of its own, or capitals that are spelt.
fn plain(word: &str) -> Option<String> {
    let known = KNOWN.iter().find(|(known, _)| *known == word);
    known
        .map(|(_, said)| (*said).to_owned())
        .or_else(|| letters(word))
}

fn capitals(word: &str) -> bool {
    word.len() > 1 && word.chars().all(|letter| letter.is_ascii_uppercase())
}

/// "GPUI" is "G P U I", and "APIs" is "A P I's". "NOT" and "RAM" are words.
fn letters(word: &str) -> Option<String> {
    let (name, many) = match word.strip_suffix('s') {
        Some(name) if capitals(name) => (name, "'s"),
        _ => (word, ""),
    };
    let spells = capitals(name)
        && !WORDS.contains(&name)
        && (name.len() <= SPELT_TO || !name.contains(VOWELS));
    spells.then(|| format!("{}{many}", spelt(name)))
}
