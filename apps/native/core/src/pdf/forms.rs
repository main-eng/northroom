//! A PDF's form fields, and filling one in (ADR-0015). A fill is appended to the file as an
//! incremental update, the way the format means a PDF to be changed: every byte the file had
//! stays where it was, and cutting the update off again gives the file back exactly.
//!
//! A field is filled only when that is the whole change. A document takes no fills when it is
//! encrypted or signed, when its cross-reference table had to be repaired, or when it carries
//! an XFA form or fields that are calculated from others, which this view cannot keep in step.
//! A text field takes one line of Latin text set in the field's own font; a check box is
//! ticked or cleared between the looks the file already holds. Every other kind of field
//! (a choice, a radio group, several lines, a comb, rich text, a script on change) stays as it
//! is.

use super::object::{Dict, Document, Object, Ref};
use super::{open_pages, read_box, shown_frame, Page, PdfError, Result};
use crate::geometry::Rect;

const READ_ONLY: i64 = 1;
const MULTILINE: i64 = 1 << 12;
const PASSWORD: i64 = 1 << 13;
const RADIO: i64 = 1 << 15;
const PUSH_BUTTON: i64 = 1 << 16;
const FILE_SELECT: i64 = 1 << 20;
const COMB: i64 = 1 << 24;
const RICH_TEXT: i64 = 1 << 25;
/// The flags of a text field that takes no fill.
const NOT_ONE_PLAIN_LINE: i64 = READ_ONLY | MULTILINE | PASSWORD | FILE_SELECT | COMB | RICH_TEXT;
/// `SigFlags`: the document holds a signature.
const SIGNATURES_EXIST: i64 = 1;

/// How far a field's inherited entries are looked for up its parents.
const PARENTS_MAX: usize = 32;
/// The text size of a field that leaves it to the viewer, at most.
const AUTO_SIZE_MAX: f64 = 12.0;
/// The space between a field's border and its text.
pub(crate) const PADDING: f64 = 2.0;
/// An offset a cross-reference entry can hold.
const OFFSET_MAX: usize = 9_999_999_999;

/// What a field holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Checked(bool),
}

/// A field of a page that can be filled in: where it shows, in page points from the top left,
/// and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub frame: Rect,
    pub value: Value,
    /// The size a text field sets its text at, in the page's points; a check box has none.
    pub text_size: Option<f64>,
}

/// A fillable field as its file holds it.
struct Held {
    field: Field,
    /// The field's own object.
    reference: Ref,
    dict: Dict,
    /// A check box's name for being ticked.
    on: Option<String>,
}

/// `key` of a field, its own or the nearest parent's.
fn inherited(document: &Document, dict: &Dict, key: &str) -> Object {
    let mut dict = dict.clone();
    for _ in 0..PARENTS_MAX {
        match document.entry(&dict, key) {
            Object::Null => {}
            found => return found,
        }
        match document.entry(&dict, "Parent") {
            Object::Dict(parent) => dict = parent,
            _ => break,
        }
    }
    Object::Null
}

/// The document's form, when its fields can be filled in.
fn form_of(document: &Document) -> Option<Dict> {
    if document.crypt.is_some() || document.repaired {
        return None;
    }
    let Object::Dict(catalog) = document.entry(&document.trailer, "Root") else {
        return None;
    };
    let Object::Dict(form) = document.entry(&catalog, "AcroForm") else {
        return None;
    };
    let signed = document.entry(&form, "SigFlags").as_i64().unwrap_or(0) & SIGNATURES_EXIST != 0;
    let locked = signed || catalog.contains_key("Perms");
    let scripted = form.contains_key("XFA") || form.contains_key("CO");
    (!locked && !scripted).then_some(form)
}

/// A text string as text: UTF-16 after its byte order mark, or one character a byte.
fn text_of(bytes: &[u8]) -> String {
    match bytes {
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// How a text field sets its text: its default appearance's operators with the font size in
/// place, the size, and the font's name.
struct Look {
    operators: String,
    size: f64,
    font: String,
}

/// The look of a text field `height` points tall, from its default appearance (`/Helv 0 Tf 0 g`).
/// A size of 0 leaves the size to the viewer.
fn look_of(appearance: &str, height: f64) -> Option<Look> {
    let mut words: Vec<String> = appearance.split_whitespace().map(str::to_owned).collect();
    let set = words
        .iter()
        .position(|word| word == "Tf")
        .filter(|at| *at >= 2)?;
    let font = words[set - 2].strip_prefix('/')?.to_owned();
    let mut size: f64 = words[set - 1].parse().ok()?;
    if !size.is_finite() || size < 0.0 {
        return None;
    }
    if size == 0.0 {
        size = (height - 2.0 * PADDING).clamp(4.0, AUTO_SIZE_MAX);
    }
    words[set - 1] = number(size);
    Some(Look {
        operators: words.join(" "),
        size,
        font,
    })
}

/// Whether the form's font `name` sets Latin text a byte a character, and whether its bytes
/// above ASCII are Windows Latin's.
fn latin_font(document: &Document, form: &Dict, name: &str) -> Option<bool> {
    let Object::Dict(resources) = document.entry(form, "DR") else {
        return None;
    };
    let Object::Dict(fonts) = document.entry(&resources, "Font") else {
        return None;
    };
    let Object::Dict(font) = document.entry(&fonts, name) else {
        return None;
    };
    let simple = matches!(
        document.entry(&font, "Subtype").as_name(),
        Some("Type1" | "TrueType")
    );
    let base = document.entry(&font, "BaseFont");
    let pictures = base
        .as_name()
        .is_some_and(|base| base.contains("Symbol") || base.contains("Dingbats"));
    if !simple || pictures {
        return None;
    }
    Some(document.entry(&font, "Encoding").as_name() == Some("WinAnsiEncoding"))
}

/// `text` as the bytes a Latin font sets it with; `None` when it holds a character the font
/// cannot be trusted to set.
fn latin_bytes(text: &str, windows: bool) -> Option<Vec<u8>> {
    text.chars()
        .map(|character| match u32::from(character) {
            code @ 0x20..=0x7E => u8::try_from(code).ok(),
            code @ 0xA1..=0xFF if windows => u8::try_from(code).ok(),
            _ => None,
        })
        .collect()
}

/// Whether a widget is the field itself, not one of several widgets of a field, one no script
/// watches, and one that shows upright.
fn stands_alone(document: &Document, dict: &Dict) -> bool {
    let own = document.entry(dict, "Subtype").as_name() == Some("Widget")
        && dict.contains_key("T")
        && !["Kids", "AA", "A", "RV"]
            .iter()
            .any(|key| dict.contains_key(*key));
    let turned = match document.entry(dict, "MK") {
        Object::Dict(look) => document.entry(&look, "R").as_i64().unwrap_or(0) != 0,
        _ => false,
    };
    let hidden = document.entry(dict, "F").as_i64().unwrap_or(0) & super::HIDDEN != 0;
    own && !turned && !hidden
}

/// What a text field `height` points tall holds, and the size it sets it at, when it takes a
/// fill.
fn text_held(document: &Document, form: &Dict, dict: &Dict, height: f64) -> Option<(Value, f64)> {
    let aligned = match inherited(document, dict, "Q") {
        Object::Null => document.entry(form, "Q").as_i64().unwrap_or(0),
        own => own.as_i64().unwrap_or(0),
    };
    let look = look_of(&appearance_text(document, form, dict)?, height)?;
    latin_font(document, form, &look.font)?;
    if aligned != 0 {
        return None;
    }
    let text = match inherited(document, dict, "V") {
        Object::String(bytes) => text_of(&bytes),
        Object::Null => String::new(),
        _ => return None,
    };
    Some((Value::Text(text), look.size))
}

/// Whether a check box is ticked, and its name for being ticked, when it has one look beside
/// `Off`.
fn box_held(document: &Document, dict: &Dict) -> Option<(Value, String)> {
    let Object::Dict(looks) = document.entry(dict, "AP") else {
        return None;
    };
    let Object::Dict(states) = document.entry(&looks, "N") else {
        return None;
    };
    let mut names = states.keys().filter(|name| *name != "Off");
    let (Some(on), None) = (names.next().cloned(), names.next()) else {
        return None;
    };
    let checked = document.entry(dict, "AS").as_name() == Some(on.as_str());
    Some((Value::Checked(checked), on))
}

/// The field a widget annotation is, when it can be filled in.
fn held(document: &Document, form: &Dict, page: &Page, annotation: &Object) -> Option<Held> {
    let Object::Ref(reference) = annotation else {
        return None;
    };
    let Object::Dict(dict) = document.resolve(annotation) else {
        return None;
    };
    if !stands_alone(document, &dict) {
        return None;
    }
    let rectangle = read_box(document, dict.get("Rect")?)?;
    let frame = shown_frame(page.matrix(1.0), rectangle);
    let flags = inherited(document, &dict, "Ff").as_i64().unwrap_or(0);
    let kind = inherited(document, &dict, "FT");
    let (value, on, text_size) = match kind.as_name()? {
        "Tx" if flags & NOT_ONE_PLAIN_LINE == 0 => {
            let (value, size) = text_held(document, form, &dict, frame.height)?;
            (value, None, Some(size))
        }
        "Btn" if flags & (READ_ONLY | RADIO | PUSH_BUTTON) == 0 => {
            let (value, on) = box_held(document, &dict)?;
            (value, Some(on), None)
        }
        _ => return None,
    };
    Some(Held {
        field: Field {
            frame,
            value,
            text_size,
        },
        reference: *reference,
        dict,
        on,
    })
}

/// A field's default appearance: its own, a parent's, or the form's.
fn appearance_text(document: &Document, form: &Dict, dict: &Dict) -> Option<String> {
    let own = match inherited(document, dict, "DA") {
        Object::Null => document.entry(form, "DA"),
        own => own,
    };
    own.as_bytes().map(text_of)
}

/// The fillable fields of `page`, in the order its annotations stand.
fn fields_of(document: &Document, page: &Page) -> Vec<Held> {
    let Some(form) = form_of(document) else {
        return Vec::new();
    };
    page.annotations
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(|annotation| held(document, &form, page, annotation))
        .collect()
}

/// Page `number`'s fields that can be filled in.
pub fn page_fields(bytes: Vec<u8>, password: Option<&[u8]>, number: usize) -> Result<Vec<Field>> {
    let (document, pages) = open_pages(bytes, password)?;
    let page = pages
        .get(number)
        .ok_or_else(|| PdfError::Damaged("The PDF has no such page.".into()))?;
    Ok(fields_of(&document, page)
        .into_iter()
        .map(|held| held.field)
        .collect())
}

// MARK: Writing

/// A number as a PDF writes it: no exponent, at most four decimals.
fn number(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// A string as a PDF writes it in hexadecimal.
fn written_string(bytes: &[u8], out: &mut Vec<u8>) {
    out.push(b'<');
    for byte in bytes {
        out.extend(format!("{byte:02X}").bytes());
    }
    out.push(b'>');
}

/// A name as a PDF writes it, each byte that cannot stand as itself by its number.
fn written_name(name: &str, out: &mut Vec<u8>) {
    out.push(b'/');
    for byte in name.bytes() {
        let plain = byte.is_ascii_graphic() && byte != b'#' && !super::object::is_delimiter(byte);
        if plain {
            out.push(byte);
        } else {
            out.extend(format!("#{byte:02X}").bytes());
        }
    }
}

/// An array as a PDF writes it, a space between its items.
fn written_array(items: &[Object], out: &mut Vec<u8>) -> Option<()> {
    out.push(b'[');
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(b' ');
        }
        written(item, out)?;
    }
    out.push(b']');
    Some(())
}

/// `object` as a PDF writes it. `None` for a stream, which stands only as an object of its
/// own.
fn written(object: &Object, out: &mut Vec<u8>) -> Option<()> {
    match object {
        Object::Null => out.extend(b"null"),
        Object::Bool(value) => out.extend(value.to_string().bytes()),
        Object::Integer(value) => out.extend(value.to_string().bytes()),
        Object::Real(value) => out.extend(number(*value).bytes()),
        Object::String(bytes) => written_string(bytes, out),
        Object::Name(name) => written_name(name, out),
        Object::Array(items) => written_array(items, out)?,
        Object::Dict(dict) => written_dict(dict, out)?,
        Object::Ref(Ref(number, generation)) => {
            out.extend(format!("{number} {generation} R").bytes());
        }
        Object::Stream(_) => return None,
    }
    Some(())
}

/// A dictionary, its keys in order so the same change always writes the same bytes.
fn written_dict(dict: &Dict, out: &mut Vec<u8>) -> Option<()> {
    let mut keys: Vec<&String> = dict.keys().collect();
    keys.sort();
    out.extend(b"<<");
    for key in keys {
        out.push(b' ');
        written(&Object::Name(key.clone()), out)?;
        out.push(b' ');
        written(&dict[key], out)?;
    }
    out.extend(b" >>");
    Some(())
}

/// The operator that sets a colour of `parts` (grey, RGB or CMYK), filling or stroking.
fn colour(parts: &Object, document: &Document, stroking: bool) -> Option<String> {
    let parts: Vec<f64> = match document.resolve(parts) {
        Object::Array(parts) => parts.iter().filter_map(Object::as_f64).collect(),
        _ => return None,
    };
    let operator = match (parts.len(), stroking) {
        (1, false) => "g",
        (1, true) => "G",
        (3, false) => "rg",
        (3, true) => "RG",
        (4, false) => "k",
        (4, true) => "K",
        _ => return None,
    };
    let parts: Vec<String> = parts.into_iter().map(number).collect();
    Some(format!("{} {operator}", parts.join(" ")))
}

/// Adds to `content` what draws the ground and the border a field `width` × `height` names,
/// and gives the border's width: none when the field names no border.
fn ground_and_border(
    document: &Document,
    dict: &Dict,
    (width, height): (f64, f64),
    content: &mut String,
) -> f64 {
    let Object::Dict(marks) = document.entry(dict, "MK") else {
        return 0.0;
    };
    if let Some(ground) = marks
        .get("BG")
        .and_then(|parts| colour(parts, document, false))
    {
        *content += &format!(
            "q {ground} 0 0 {} {} re f Q\n",
            number(width),
            number(height)
        );
    }
    let Some(line) = marks
        .get("BC")
        .and_then(|parts| colour(parts, document, true))
    else {
        return 0.0;
    };
    let border = match document.entry(dict, "BS") {
        Object::Dict(style) => document.entry(&style, "W").as_f64().unwrap_or(1.0),
        _ => 1.0,
    };
    if border > 0.0 {
        *content += &format!(
            "q {line} {} w {} {} {} {} re S Q\n",
            number(border),
            number(border / 2.0),
            number(border / 2.0),
            number(width - border),
            number(height - border)
        );
    }
    border
}

/// The bytes of a text as a PDF writes them between brackets.
fn written_text(text: &[u8], out: &mut Vec<u8>) {
    for byte in text {
        match byte {
            b'(' | b')' | b'\\' => out.extend([b'\\', *byte]),
            0x20..=0x7E => out.push(*byte),
            _ => out.extend(format!("\\{byte:03o}").bytes()),
        }
    }
}

/// What draws a text field `width` × `height` saying `text`: its ground and border as the
/// field names them, then the text on one line in the field's font.
fn text_look(
    document: &Document,
    dict: &Dict,
    look: &Look,
    text: &[u8],
    (width, height): (f64, f64),
) -> Vec<u8> {
    let mut content = String::new();
    let border = ground_and_border(document, dict, (width, height), &mut content);
    let mut out = content.into_bytes();
    out.extend(
        format!(
            "/Tx BMC\nq\n{} {} {} {} re W n\nBT\n{}\n{} {} Td\n(",
            number(border),
            number(border),
            number(width - 2.0 * border),
            number(height - 2.0 * border),
            look.operators,
            number(border + PADDING),
            // The line's capitals sit in the middle of the field.
            number((height - look.size * 0.7) / 2.0),
        )
        .bytes(),
    );
    written_text(text, &mut out);
    out.extend(b") Tj\nET\nQ\nEMC\n");
    out
}

/// An object to append: its number and generation, and its text between `obj` and `endobj`.
type Appended = (Ref, Vec<u8>);

/// `bytes` with `objects` appended as an incremental update: the objects, then a
/// cross-reference section of the kind the file ends with (a table, or a stream), which names
/// the one before it.
fn updated(document: &Document, objects: Vec<Appended>, size: u32) -> Option<Vec<u8>> {
    let bytes = &document.bytes;
    let (previous, table) = last_section(bytes)?;

    let mut out = bytes.clone();
    out.push(b'\n');
    let mut places: Vec<(Ref, usize)> = Vec::new();
    for (reference, body) in objects {
        places.push((reference, out.len()));
        out.extend(format!("{} {} obj\n", reference.0, reference.1).bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    places.sort_by_key(|(reference, _)| reference.0);

    let mut trailer = Dict::new();
    for key in ["Root", "Info", "ID"] {
        if let Some(kept) = document.trailer.get(key) {
            trailer.insert(key.to_owned(), kept.clone());
        }
    }
    trailer.insert(
        "Prev".into(),
        Object::Integer(i64::try_from(previous).ok()?),
    );
    let section = out.len();
    if table {
        written_table(&places, trailer, size, &mut out)?;
    } else {
        written_stream(places, trailer, size, &mut out)?;
    }
    out.extend(format!("\nstartxref\n{section}\n%%EOF\n").bytes());
    Some(out)
}

/// Where the cross-reference section the file `bytes` ends with starts, and whether it is a
/// table.
fn last_section(bytes: &[u8]) -> Option<(usize, bool)> {
    let word = b"startxref";
    let start = bytes
        .windows(word.len())
        .rposition(|window| window == word)?;
    let mut lexer = super::object::Lexer::new(bytes, start + word.len());
    let Some(super::object::Token::Integer(previous)) = lexer.next_token() else {
        return None;
    };
    let previous = usize::try_from(previous)
        .ok()
        .filter(|at| *at < bytes.len())?;
    let mut at = previous;
    while bytes
        .get(at)
        .is_some_and(|byte| super::object::is_white(*byte))
    {
        at += 1;
    }
    Some((previous, bytes[at..].starts_with(b"xref")))
}

/// Adds to `out` a cross-reference table of `places` and its `trailer`, for a file of `size`
/// objects.
fn written_table(
    places: &[(Ref, usize)],
    mut trailer: Dict,
    size: u32,
    out: &mut Vec<u8>,
) -> Option<()> {
    trailer.insert("Size".into(), Object::Integer(i64::from(size)));
    // The head of the list of free objects, which every section of a table restates.
    out.extend(b"xref\n0 1\n0000000000 65535 f \n");
    for (Ref(number, generation), place) in places {
        if *place > OFFSET_MAX {
            return None;
        }
        out.extend(format!("{number} 1\n{place:010} {generation:05} n \n").bytes());
    }
    out.extend(b"trailer\n");
    written_dict(&trailer, out)
}

/// Adds to the end of `out` a cross-reference stream of `places`, which `trailer` heads, as
/// object `size`.
fn written_stream(
    mut places: Vec<(Ref, usize)>,
    mut trailer: Dict,
    size: u32,
    out: &mut Vec<u8>,
) -> Option<()> {
    // The section is an object of its own, and lists itself.
    places.push((Ref(size, 0), out.len()));
    let mut index = Vec::new();
    let mut entries = Vec::new();
    for (Ref(number, generation), place) in &places {
        index.extend([Object::Integer(i64::from(*number)), Object::Integer(1)]);
        entries.push(1);
        entries.extend(u32::try_from(*place).ok()?.to_be_bytes());
        entries.extend(generation.to_be_bytes());
    }
    trailer.insert("Type".into(), Object::Name("XRef".into()));
    trailer.insert("Size".into(), Object::Integer(i64::from(size) + 1));
    trailer.insert("Index".into(), Object::Array(index));
    let widths = [1, 4, 2].map(Object::Integer).to_vec();
    trailer.insert("W".into(), Object::Array(widths));
    trailer.insert(
        "Length".into(),
        Object::Integer(i64::try_from(entries.len()).ok()?),
    );
    out.extend(format!("{size} 0 obj\n").bytes());
    written_dict(&trailer, out)?;
    out.extend(b"\nstream\n");
    out.extend(entries);
    out.extend(b"\nendstream\nendobj");
    Some(())
}

/// The file `bytes` with field `index` of page `number` (as `page_fields` lists them) holding
/// `value`, appended as an update. `None` when nothing changes: there is no such field, it
/// already holds that, it cannot hold it (text its font cannot set, or longer than the field
/// allows), or the file would not read back with that one field changed.
pub fn with_field_set(bytes: &[u8], number: usize, index: usize, value: &Value) -> Option<Vec<u8>> {
    let (document, pages) = open_pages(bytes.to_vec(), None).ok()?;
    let page = pages.get(number)?;
    let form = form_of(&document)?;
    let before = fields_of(&document, page);
    let held = before.get(index)?;
    if held.field.value == *value {
        return None;
    }
    let size = document
        .numbers()
        .into_iter()
        .max()
        .map_or(1, |highest| highest + 1)
        .max(u32::try_from(document.trailer.get("Size")?.as_i64()?).ok()?);
    let mut dict = held.dict.clone();
    let mut objects = Vec::new();
    match (value, &held.on) {
        (Value::Text(text), None) => {
            let frame = held.field.frame;
            objects.push(text_set(&document, &form, &mut dict, frame, text, size)?);
        }
        (Value::Checked(checked), Some(on)) => {
            let state = Object::Name(if *checked { on.clone() } else { "Off".into() });
            dict.insert("V".into(), state.clone());
            dict.insert("AS".into(), state);
        }
        (Value::Text(_), Some(_)) | (Value::Checked(_), None) => return None,
    }
    let mut body = Vec::new();
    written_dict(&dict, &mut body)?;
    objects.push((held.reference, body));
    let next = size + u32::try_from(objects.len()).ok()? - 1;
    let file = updated(&document, objects, next)?;

    // The file reads back as it was, but for this field.
    let (again, pages) = open_pages(file.clone(), None).ok()?;
    let after = fields_of(&again, pages.get(number)?);
    let only_this =
        !again.repaired && file.starts_with(bytes) && only_changed(&before, &after, index, value);
    only_this.then_some(file)
}

/// Sets the text field `dict`, which shows in `frame`, to say `text`, and gives the look that
/// draws it, to append as object `size`. `None` when the field cannot hold the text.
fn text_set(
    document: &Document,
    form: &Dict,
    dict: &mut Dict,
    frame: Rect,
    text: &str,
    size: u32,
) -> Option<Appended> {
    let look = look_of(&appearance_text(document, form, dict)?, frame.height)?;
    let set = latin_bytes(text, latin_font(document, form, &look.font)?)?;
    let limit = inherited(document, dict, "MaxLen").as_i64();
    if limit.is_some_and(|limit| i64::try_from(set.len()).map_or(true, |length| length > limit)) {
        return None;
    }
    let content = text_look(document, dict, &look, &set, (frame.width, frame.height));
    let mut stream = Dict::new();
    stream.insert("Type".into(), Object::Name("XObject".into()));
    stream.insert("Subtype".into(), Object::Name("Form".into()));
    let corners = [0.0, 0.0, frame.width, frame.height]
        .map(Object::Real)
        .to_vec();
    stream.insert("BBox".into(), Object::Array(corners));
    stream.insert("Resources".into(), form.get("DR")?.clone());
    stream.insert(
        "Length".into(),
        Object::Integer(i64::try_from(content.len()).ok()?),
    );
    let mut body = Vec::new();
    written_dict(&stream, &mut body)?;
    body.extend(b"\nstream\n");
    body.extend(content);
    body.extend(b"\nendstream");
    let mut looks = Dict::new();
    looks.insert("N".into(), Object::Ref(Ref(size, 0)));
    dict.insert("AP".into(), Object::Dict(looks));
    dict.insert("V".into(), Object::String(set));
    Some((Ref(size, 0), body))
}

/// Whether the fields `after` are the fields `before`, but for field `index` holding `value`.
fn only_changed(before: &[Held], after: &[Held], index: usize, value: &Value) -> bool {
    after.len() == before.len()
        && after
            .iter()
            .zip(before)
            .enumerate()
            .all(|(at, (new, old))| {
                new.field.frame == old.field.frame
                    && (new.field.value
                        == if at == index {
                            value.clone()
                        } else {
                            old.field.value.clone()
                        })
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF of `objects` (numbered from 1, the first the catalog) ending in a cross-reference
    /// table.
    fn pdf_of(objects: &[&str]) -> Vec<u8> {
        let mut bytes = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).into_bytes());
        }
        let table = bytes.len();
        bytes.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
        for offset in offsets {
            bytes.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        let size = objects.len() + 1;
        bytes.extend(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes(),
        );
        bytes
    }

    const FONT: &str =
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";
    const BOX_LOOK: &str =
        "<< /Type /XObject /Subtype /Form /BBox [0 0 12 12] /Length 0 >>\nstream\n\nendstream";

    /// A form of one page: a name, a ticked box, a field of several lines and a centred one.
    fn form(extra: &str) -> Vec<u8> {
        let catalog = format!(
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R 5 0 R 8 0 R 9 0 R] \
             /DA (/Helv 0 Tf 0 g) /DR << /Font << /Helv 6 0 R >> >> {extra} >> >>"
        );
        pdf_of(&[
            &catalog,
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] \
             /Annots [4 0 R 5 0 R 8 0 R 9 0 R] >>",
            "<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /Rect [10 70 110 90] \
             /MK << /BC [0] /BG [1 1 0.8] >> /MaxLen 12 >>",
            "<< /Type /Annot /Subtype /Widget /FT /Btn /T (agree) /Rect [10 40 22 52] \
             /V /Yes /AS /Yes /AP << /N << /Yes 7 0 R /Off 7 0 R >> >> >>",
            FONT,
            BOX_LOOK,
            "<< /Type /Annot /Subtype /Widget /FT /Tx /T (notes) /Ff 4096 /Rect [10 10 110 30] >>",
            "<< /Type /Annot /Subtype /Widget /FT /Tx /T (total) /Q 1 /Rect [120 10 190 30] >>",
        ])
    }

    fn values(bytes: &[u8]) -> Vec<Value> {
        page_fields(bytes.to_vec(), None, 0)
            .expect("fields")
            .into_iter()
            .map(|field| field.value)
            .collect()
    }

    fn text(text: &str) -> Value {
        Value::Text(text.into())
    }

    #[test]
    fn a_page_lists_the_fields_that_can_be_filled_and_where_they_show() {
        let fields = page_fields(form(""), None, 0).expect("fields");
        // The field of several lines and the centred one take no fill.
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].frame, Rect::new(10.0, 10.0, 100.0, 20.0));
        assert_eq!(fields[0].value, text(""));
        assert_eq!(fields[1].value, Value::Checked(true));
    }

    #[test]
    fn a_fill_is_appended_and_cutting_it_off_gives_the_file_back() {
        let before = form("");
        let named = with_field_set(&before, 0, 0, &text("Ada (L)")).expect("named");
        assert!(named.starts_with(&before) && named.len() > before.len());
        assert_eq!(values(&named), [text("Ada (L)"), Value::Checked(true)]);
        let cleared = with_field_set(&named, 0, 1, &Value::Checked(false)).expect("cleared");
        assert!(cleared.starts_with(&named));
        assert_eq!(values(&cleared), [text("Ada (L)"), Value::Checked(false)]);
        assert_eq!(&cleared[..before.len()], &before[..]);
        // The field draws what it says, in its font, over its own ground.
        let look = String::from_utf8_lossy(&named[before.len()..]).into_owned();
        assert!(look.contains("1 1 0.8 rg 0 0 100 20 re f"), "{look}");
        assert!(look.contains("/Helv 12 Tf 0 g"), "{look}");
        assert!(look.contains("(Ada \\(L\\)) Tj"), "{look}");
        let page = crate::pdf::render_layer(named, None, 0, 0).expect("drawn");
        assert!(!page.is_empty());
    }

    #[test]
    fn what_a_field_cannot_hold_changes_nothing() {
        let before = form("");
        assert_eq!(with_field_set(&before, 0, 0, &text("")), None);
        assert_eq!(with_field_set(&before, 0, 0, &text("thirteen char")), None);
        assert_eq!(with_field_set(&before, 0, 0, &text("日本")), None);
        assert_eq!(with_field_set(&before, 0, 0, &Value::Checked(true)), None);
        assert_eq!(with_field_set(&before, 0, 1, &Value::Checked(true)), None);
        assert_eq!(with_field_set(&before, 0, 2, &text("x")), None);
        assert!(with_field_set(&before, 0, 0, &text("Zoë")).is_some());
    }

    #[test]
    fn a_signed_scripted_or_repaired_document_lists_no_fields() {
        assert!(values(&form("/SigFlags 3")).is_empty());
        assert!(values(&form("/XFA []")).is_empty());
        assert!(values(&form("/CO [4 0 R]")).is_empty());
        let mut damaged = form("");
        let table = damaged
            .windows(9)
            .rposition(|window| window == b"startxref");
        damaged.truncate(table.expect("startxref"));
        assert!(values(&damaged).is_empty());
    }

    #[test]
    fn a_file_that_ends_in_a_cross_reference_stream_is_updated_with_one() {
        // The table's place, read as a stream: an update's own section is a stream, so a
        // second fill on top of a first written as a stream reads back.
        let before = form("");
        let once = with_field_set(&before, 0, 0, &text("one")).expect("once");
        let mut streamed = once[..before.len()].to_vec();
        let (document, _) = open_pages(before.clone(), None).expect("open");
        let field = Object::Dict(
            fields_of(&document, &open_pages(before.clone(), None).unwrap().1[0])[0]
                .dict
                .clone(),
        );
        let mut body = Vec::new();
        written(&field, &mut body).expect("written");
        // Rewrites the first update by hand as a stream section, then fills again on top.
        let place = streamed.len() + 1;
        streamed.extend(b"\n4 0 obj\n");
        streamed.extend(body);
        streamed.extend(b"\nendobj\n");
        let section = streamed.len();
        let mut entries = Vec::new();
        for offset in [place, section] {
            entries.push(1);
            entries.extend(u32::try_from(offset).unwrap().to_be_bytes());
            entries.extend([0, 0]);
        }
        let previous = String::from_utf8_lossy(&before);
        let previous = previous
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_owned();
        streamed.extend(
            format!(
                "10 0 obj\n<< /Type /XRef /Size 11 /W [1 4 2] /Index [4 1 10 1] /Root 1 0 R \
                 /Prev {previous} /Length {} >>\nstream\n",
                entries.len()
            )
            .bytes(),
        );
        streamed.extend(entries);
        streamed.extend(format!("\nendstream\nendobj\nstartxref\n{section}\n%%EOF\n").bytes());
        assert_eq!(values(&streamed), [text(""), Value::Checked(true)]);
        let filled = with_field_set(&streamed, 0, 0, &text("two")).expect("filled");
        assert!(filled.starts_with(&streamed));
        assert!(String::from_utf8_lossy(&filled[streamed.len()..]).contains("/Type /XRef"));
        assert_eq!(values(&filled), [text("two"), Value::Checked(true)]);
    }
}
