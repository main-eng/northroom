//! Changes the text of one run of a Word, PowerPoint or OpenDocument file (ADR-0015): a name,
//! a number, a misspelt word. The file is a zip of XML parts, and a run's text is one stretch
//! of character data in one part (`Origin`). The change replaces those bytes of that part and nothing
//! else: every other part keeps its bytes (`package::with_entry_replaced`), and the changed part
//! must read back as the same tree with that one element's text changed.
//!
//! This is not a word processor. A run keeps its look and its place among the others; text is
//! not added between runs, restyled or moved, and nothing is laid out again in the file. A
//! signed file and one protected against changes take none.
//!
//! Rich text is one text file and not a package: its runs stand in the part with no name, and
//! `rtf` reads and writes them.

use super::Origin;
use crate::package::{
    decode_entities, decode_utf8, parse_xml, with_entry_replaced, ZipArchive, PART_MAX_BYTES,
};
use crate::splice::Splice;

/// Where a package holds its signatures: an Office file's folder, an OpenDocument's part.
const SIGNATURES: [&str; 2] = ["_xmlsignatures/", "meta-inf/documentsignatures.xml"];
/// The part of an OpenDocument file that holds its text.
const OPENDOCUMENT_CONTENT: &str = "content.xml";
/// Words in a part's XML that say the file is protected against changes: Word's document and
/// write protection, PowerPoint's password to modify.
const PROTECTIONS: [(&str, &[&str]); 2] = [
    (
        "word/settings.xml",
        &["documentProtection", "writeProtection"],
    ),
    ("ppt/presentation.xml", &["modifyVerifier"]),
];

/// The XML of part `part` of the package `bytes`, when it is the part's bytes exactly, so that
/// a place in the text is the same place in the file. The part with no name is the file
/// itself, which is rich text.
pub fn part_xml(bytes: &[u8], part: &str) -> Option<String> {
    if part.is_empty() {
        return super::rtf::text_of(bytes);
    }
    let archive = ZipArchive::open(bytes).ok()?;
    let raw = archive.read_entry(part, PART_MAX_BYTES).ok()??;
    let xml = decode_utf8(&raw);
    (xml.as_bytes() == raw.as_slice()).then_some(xml)
}

/// The package `bytes` with `splice` made in the XML of its part `part`.
pub fn with_part_spliced(bytes: &[u8], part: &str, splice: &Splice) -> Option<Vec<u8>> {
    with_part(bytes, part, &splice.applied(&part_xml(bytes, part)?)?)
}

/// The package `bytes` with `text` as its part `part`.
pub fn with_part(bytes: &[u8], part: &str, text: &str) -> Option<Vec<u8>> {
    if part.is_empty() {
        return super::rtf::bytes_of(text);
    }
    with_entry_replaced(bytes, part, text.as_bytes()).ok()
}

/// Whether the text of the package `bytes` can be changed: it is not signed, and not protected
/// against changes.
pub fn takes_changes(bytes: &[u8]) -> bool {
    let Ok(archive) = ZipArchive::open(bytes) else {
        return false;
    };
    let signed = archive.entry_names().any(|name| {
        let name = name.to_ascii_lowercase();
        SIGNATURES.iter().any(|held| name.starts_with(held))
    });
    let protected = PROTECTIONS.iter().any(|(part, words)| {
        archive
            .read_entry(part, PART_MAX_BYTES)
            .ok()
            .flatten()
            .is_some_and(|raw| {
                let xml = decode_utf8(&raw);
                words.iter().any(|word| xml.contains(word))
            })
    });
    !signed && !protected
}

/// The content at `origin` of a part's XML, when it is text and nothing else.
fn held<'a>(xml: &'a str, origin: &Origin) -> Option<&'a str> {
    let content = xml.get(origin.at.clone())?;
    let root = parse_xml(xml).ok()?;
    root.holds_text_at(&origin.at).then_some(content)
}

/// What the run at `origin` of the package `bytes` says, as it is typed over. `None` when the
/// file takes no changes or holds no such text.
pub fn run_text(bytes: &[u8], origin: &Origin) -> Option<String> {
    if origin.part.is_empty() {
        return super::rtf::run_text(bytes, &origin.at);
    }
    if !takes_changes(bytes) {
        return None;
    }
    let xml = part_xml(bytes, &origin.part)?;
    decode_entities(held(&xml, origin)?).ok()
}

/// Whether `text` in place of `said` at `origin` of `xml` reads back with its spaces as
/// typed. An OpenDocument reads a run of white space as one space and its meaning at a
/// stretch's ends hangs on the text around it, so there the ends stay as they were and no two
/// spaces meet. Word drops the spaces at the ends of a `w:t` unless it says
/// `xml:space="preserve"`. PowerPoint keeps every space.
fn spaces_stand(xml: &str, origin: &Origin, said: &str, text: &str) -> bool {
    if &*origin.part == OPENDOCUMENT_CONTENT {
        return !text.contains("  ")
            && text.starts_with(' ') == said.starts_with(' ')
            && text.ends_with(' ') == said.ends_with(' ');
    }
    let tag = xml[..origin.at.start]
        .rfind('<')
        .map_or("", |open| &xml[open..origin.at.start]);
    let outer = text.starts_with(' ') || text.ends_with(' ');
    !outer || !tag.starts_with("<w:t") || tag.contains("xml:space=\"preserve\"")
}

/// A change to one run: the replacement in its part's XML, and the file with it made.
pub struct Change {
    pub splice: Splice,
    pub file: Vec<u8>,
}

/// The change that makes the run at `origin` of the package `bytes` say `text`. `None` when
/// nothing changes: the run already says it, the file takes no changes, the text cannot stand
/// there (a line break or tab, which are elements of their own, or spaces at its ends that the
/// element would drop), or the part would not read back with only that text changed.
pub fn set_run_text(bytes: &[u8], origin: &Origin, text: &str) -> Option<Change> {
    if origin.part.is_empty() {
        let splice = super::rtf::with_run_text(bytes, &origin.at, text)?;
        let file = with_part_spliced(bytes, "", &splice)?;
        return Some(Change { splice, file });
    }
    let said = run_text(bytes, origin)?;
    if said == text || text.chars().any(char::is_control) {
        return None;
    }
    let xml = part_xml(bytes, &origin.part)?;
    if !spaces_stand(&xml, origin, &said, text) {
        return None;
    }
    let splice = Splice {
        at: origin.at.start,
        removed: held(&xml, origin)?.to_owned(),
        inserted: text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;"),
    };
    let after = splice.applied(&xml)?;
    let (before, changed) = (parse_xml(&xml).ok()?, parse_xml(&after).ok()?);
    if !before.differs_only_in_text(&changed, &origin.at, text) {
        return None;
    }
    let file = with_entry_replaced(bytes, &origin.part, after.as_bytes()).ok()?;
    Some(Change { splice, file })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "<?xml version=\"1.0\"?><w:document xmlns:w=\"w\"><w:body>\
        <w:p><w:r><w:t>Dear Ms </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">Lovelase</w:t></w:r>\
        <w:r><w:t>, A &amp; B</w:t></w:r></w:p></w:body></w:document>";

    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let parts: Vec<(&str, &[u8])> = parts
            .iter()
            .map(|(name, xml)| (*name, xml.as_bytes()))
            .collect();
        crate::package::tests::zip_of(&parts, false)
    }

    fn origin(xml: &str, text: &str) -> Origin {
        let at = xml.find(text).expect("the text");
        Origin {
            part: "word/document.xml".into(),
            at: at..at + text.len(),
        }
    }

    #[test]
    fn one_run_changes_and_every_other_byte_of_the_part_stays() {
        let file = package(&[
            ("word/document.xml", BODY),
            ("word/styles.xml", "<w:styles/>"),
        ]);
        let name = origin(BODY, "Lovelase");
        assert_eq!(run_text(&file, &name).as_deref(), Some("Lovelase"));
        let change = set_run_text(&file, &name, "Lovelace <QC>").expect("changed");
        let after = part_xml(&change.file, "word/document.xml").expect("part");
        assert_eq!(after, BODY.replace("Lovelase", "Lovelace &lt;QC&gt;"));
        assert_eq!(
            part_xml(&change.file, "word/styles.xml").as_deref(),
            Some("<w:styles/>")
        );
        // Taking the change back gives the part back exactly.
        let back = with_part_spliced(&change.file, &name.part, &change.splice.reversed());
        assert_eq!(
            part_xml(&back.expect("back"), &name.part).as_deref(),
            Some(BODY)
        );
        // Escaped text is typed over as it reads.
        assert_eq!(
            run_text(&file, &origin(BODY, ", A &amp; B")).as_deref(),
            Some(", A & B")
        );
    }

    #[test]
    fn text_that_cannot_stand_in_the_run_changes_nothing() {
        let file = package(&[("word/document.xml", BODY)]);
        let name = origin(BODY, "Lovelase");
        assert!(set_run_text(&file, &name, "Lovelase").is_none());
        assert!(set_run_text(&file, &name, "two\nlines").is_none());
        assert!(set_run_text(&file, &name, " kept ").is_some());
        // An element that does not keep its outer spaces takes none.
        let last = origin(BODY, ", A &amp; B");
        assert!(set_run_text(&file, &last, ", A and B ").is_none());
        assert!(set_run_text(&file, &last, ", A and B").is_some());
        // A place that is not one element's text is no run.
        let mut wide = name.clone();
        wide.at.end += 12;
        assert!(run_text(&file, &wide).is_none());
        let mut inside = name;
        inside.at.start += 1;
        assert!(run_text(&file, &inside).is_none());
    }

    #[test]
    fn a_stretch_between_an_opendocument_paragraphs_spans_changes_alone() {
        let content = "<office:text><text:p>Dear <text:span>Ada</text:span> of Lovelase, hi</text:p></office:text>";
        let file = package(&[("content.xml", content)]);
        let at = content.find(" of Lovelase, hi").expect("the text");
        let place = Origin {
            part: "content.xml".into(),
            at: at..at + " of Lovelase, hi".len(),
        };
        assert_eq!(run_text(&file, &place).as_deref(), Some(" of Lovelase, hi"));
        let change = set_run_text(&file, &place, " of Lovelace, hi").expect("changed");
        assert_eq!(
            part_xml(&change.file, "content.xml"),
            Some(content.replace("Lovelase", "Lovelace"))
        );
        // Spaces an OpenDocument would read differently are not written.
        assert!(set_run_text(&file, &place, "of Lovelace, hi").is_none());
        assert!(set_run_text(&file, &place, " of  Lovelace, hi").is_none());
        assert!(set_run_text(&file, &place, " of Lovelace, hi ").is_none());
    }

    #[test]
    fn a_signed_or_protected_file_takes_no_changes() {
        let name = origin(BODY, "Lovelase");
        let signed = package(&[
            ("word/document.xml", BODY),
            ("_xmlsignatures/sig1.xml", "<s/>"),
        ]);
        assert!(run_text(&signed, &name).is_none());
        let settings = "<w:settings><w:documentProtection w:edit=\"readOnly\"/></w:settings>";
        let protected = package(&[("word/document.xml", BODY), ("word/settings.xml", settings)]);
        assert!(run_text(&protected, &name).is_none());
    }
}
