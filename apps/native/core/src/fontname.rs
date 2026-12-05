//! What a font calls itself — its family, its style and its full name — read and written as
//! lines of text (ADR-0015). They stand in the font's table of names. Writing them lays that
//! table out again and gives the file its new checks; every other table keeps its bytes.
//!
//! Left out: a signed font, a collection of several, a font packed for the web (WOFF), and
//! a table of names in its second form.

/// The names shown, in order, each with the number its records carry.
const NAMES: [(&str, u16); 3] = [("Family", 1), ("Style", 2), ("Full Name", 4)];
/// What a font file starts with: its kind, then how many tables it holds.
const KINDS: [&[u8; 4]; 3] = [&[0, 1, 0, 0], b"OTTO", b"true"];
const HEADER_BYTES: usize = 12;
/// A table's record in the file's list: its name, its check, where it stands and its length.
const TABLE_RECORD_BYTES: usize = 16;
/// A name's record: who it is for (three numbers), which name it is, its length and where
/// its text stands.
const NAME_RECORD_BYTES: usize = 12;
/// Where the head table holds the check of the whole file, and what the file's parts sum to
/// with it.
const WHOLE_CHECK_AT: usize = 8;
const WHOLE_CHECK: u32 = 0xb1b0_afba;

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The sum of `bytes` as numbers of four bytes, the last padded with nothing.
fn check(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0u32, |sum, four| {
        let mut padded = [0u8; 4];
        padded[..four.len()].copy_from_slice(four);
        sum.wrapping_add(u32::from_be_bytes(padded))
    })
}

/// A table of a font file: its name and where it stands.
struct Table {
    tag: [u8; 4],
    at: std::ops::Range<usize>,
}

/// The tables of the font file `bytes`, in the order they stand in it. `None` when it is not
/// one font, or is signed.
fn tables(bytes: &[u8]) -> Option<Vec<Table>> {
    if !KINDS.iter().any(|kind| bytes.get(..4) == Some(&kind[..])) {
        return None;
    }
    let mut tables = Vec::new();
    for index in 0..usize::from(be16(bytes, 4)?) {
        let record = HEADER_BYTES + index * TABLE_RECORD_BYTES;
        let at = be32(bytes, record + 8)? as usize;
        let at = at..at.checked_add(be32(bytes, record + 12)? as usize)?;
        let held = bytes.get(at.clone())?;
        // A signature block that holds a signature covers the names.
        if &bytes[record..record + 4] == b"DSIG" && be16(held, 4)? > 0 {
            return None;
        }
        tables.push(Table {
            tag: bytes[record..record + 4].try_into().ok()?,
            at,
        });
    }
    tables.sort_by_key(|table| table.at.start);
    Some(tables)
}

/// One record of the table of names: its six numbers' first four, and its text as stored.
struct Named<'a> {
    whom: [u16; 3],
    name: u16,
    text: &'a [u8],
}

impl Named<'_> {
    /// Whether the record's text is stored one byte to the letter (the old Mac's Roman, read
    /// here only when plain ASCII) and not two.
    fn narrow(&self) -> bool {
        self.whom[0] == 1
    }

    fn said(&self) -> Option<String> {
        if self.narrow() {
            return self
                .text
                .is_ascii()
                .then(|| String::from_utf8_lossy(self.text).into_owned());
        }
        let units: Vec<u16> = self
            .text
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| u16::from_be_bytes(*two))
            .collect();
        String::from_utf16(&units).ok()
    }

    /// `text` as this record stores text.
    fn stored(&self, text: &str) -> Option<Vec<u8>> {
        if self.narrow() {
            return text.is_ascii().then(|| text.as_bytes().to_vec());
        }
        Some(text.encode_utf16().flat_map(u16::to_be_bytes).collect())
    }
}

/// The records of the table of names `table`.
fn named(table: &[u8]) -> Option<Vec<Named<'_>>> {
    // Its first form: no list of languages after the records.
    let (count, texts_at) = (usize::from(be16(table, 2)?), usize::from(be16(table, 4)?));
    if be16(table, 0)? != 0 {
        return None;
    }
    (0..count)
        .map(|index| {
            let record = 6 + index * NAME_RECORD_BYTES;
            let at = texts_at + usize::from(be16(table, record + 10)?);
            Some(Named {
                whom: [
                    be16(table, record)?,
                    be16(table, record + 2)?,
                    be16(table, record + 4)?,
                ],
                name: be16(table, record + 6)?,
                text: table.get(at..at + usize::from(be16(table, record + 8)?))?,
            })
        })
        .collect()
}

/// What each of `NAMES` says in `records`. `None` when a name's records do not all say the
/// same, or one says nothing that reads: a change here is made to all of them alike.
fn values(records: &[Named<'_>]) -> Option<[String; NAMES.len()]> {
    let mut values: [Option<String>; NAMES.len()] = Default::default();
    for record in records {
        let Some(name) = NAMES.iter().position(|(_, number)| *number == record.name) else {
            continue;
        };
        let said = record
            .said()
            .filter(|said| !said.contains(char::is_control))?;
        if values[name].get_or_insert_with(|| said.clone()) != &said {
            return None;
        }
    }
    // A font with no family or style to its name is not one whose names are typed over.
    values
        .into_iter()
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}

/// What the font `bytes` calls itself, a line to each of `NAMES`: `Family: Inter`.
pub fn said(bytes: &[u8]) -> Option<String> {
    let tables = tables(bytes)?;
    let names = tables.iter().find(|table| &table.tag == b"name")?;
    let values = values(&named(&bytes[names.at.clone()])?)?;
    Some(
        NAMES
            .iter()
            .zip(&values)
            .map(|((name, _), value)| format!("{name}: {value}\n"))
            .collect(),
    )
}

/// The name each line of `text` gives to `NAMES`, in their order. `None` for a line that names
/// none of them or names one twice, for a name that says nothing plain, and for a name left out.
fn wanted_said(text: &str) -> Option<Vec<&str>> {
    let mut wanted: [Option<&str>; NAMES.len()] = [None; NAMES.len()];
    for line in text.lines() {
        let (name, value) = line.split_once(": ")?;
        let name = NAMES.iter().position(|(known, _)| *known == name)?;
        let plain = !value.is_empty() && !value.contains(char::is_control);
        if !plain || wanted[name].replace(value).is_some() {
            return None;
        }
    }
    wanted.into_iter().collect()
}

/// The table of names that holds `records` with each changed name saying what `wanted` says:
/// its records, then their texts one after another.
fn names_table(records: &[Named<'_>], wanted: &[&str], now: &[String]) -> Option<Vec<u8>> {
    let mut list = Vec::new();
    let mut texts = Vec::new();
    for record in records {
        let stored = match NAMES.iter().position(|(_, number)| *number == record.name) {
            Some(name) if wanted[name] != now[name] => record.stored(wanted[name])?,
            _ => record.text.to_vec(),
        };
        for number in record.whom.iter().chain([&record.name]) {
            list.extend_from_slice(&number.to_be_bytes());
        }
        list.extend_from_slice(&u16::try_from(stored.len()).ok()?.to_be_bytes());
        list.extend_from_slice(&u16::try_from(texts.len()).ok()?.to_be_bytes());
        texts.extend_from_slice(&stored);
    }
    let mut table = vec![0, 0];
    table.extend_from_slice(&(records.len() as u16).to_be_bytes());
    table.extend_from_slice(&u16::try_from(6 + list.len()).ok()?.to_be_bytes());
    table.extend_from_slice(&list);
    table.extend_from_slice(&texts);
    Some(table)
}

/// The font `bytes` laid out again around `table` as its table of names: its header and list
/// of tables, then each of `tables`, padded to four bytes, with its check, and the check of
/// the whole file.
fn laid_out(bytes: &[u8], tables: &[Table], table: &[u8]) -> Option<Vec<u8>> {
    let listed = HEADER_BYTES + tables.len() * TABLE_RECORD_BYTES;
    let mut file = bytes.get(..listed)?.to_vec();
    let mut head_at = None;
    for held in tables {
        let content = if &held.tag == b"name" {
            table
        } else {
            &bytes[held.at.clone()]
        };
        let at = file.len();
        file.extend_from_slice(content);
        file.resize(file.len().next_multiple_of(4), 0);
        if &held.tag == b"head" {
            // The check of the whole file is worked out with nothing standing here.
            file.get_mut(at + WHOLE_CHECK_AT..at + WHOLE_CHECK_AT + 4)?
                .fill(0);
            head_at = Some(at);
        }
        let record = (0..tables.len())
            .map(|index| HEADER_BYTES + index * TABLE_RECORD_BYTES)
            .find(|record| file[*record..*record + 4] == held.tag)?;
        let sum = check(&file[at..]);
        file[record + 4..record + 8].copy_from_slice(&sum.to_be_bytes());
        file[record + 8..record + 12].copy_from_slice(&u32::try_from(at).ok()?.to_be_bytes());
        file[record + 12..record + 16]
            .copy_from_slice(&u32::try_from(content.len()).ok()?.to_be_bytes());
    }
    let whole = WHOLE_CHECK.wrapping_sub(check(&file));
    let head_at = head_at?;
    file[head_at + WHOLE_CHECK_AT..head_at + WHOLE_CHECK_AT + 4]
        .copy_from_slice(&whole.to_be_bytes());
    Some(file)
}

/// The font `bytes` calling itself what the lines of `text` say (`said`): every record of a
/// changed name is written again, for whomever it was written. The file is laid out again
/// around its new table of names, each table as it was and in its order, and its checks are
/// worked out anew.
pub fn with_said(bytes: &[u8], text: &str) -> Option<Vec<u8>> {
    let tables = tables(bytes)?;
    let names = tables.iter().find(|table| &table.tag == b"name")?;
    let records = named(&bytes[names.at.clone()])?;
    let now = values(&records)?;
    let wanted = wanted_said(text)?;
    if wanted.iter().zip(&now).all(|(wanted, now)| wanted == now) {
        return Some(bytes.to_vec());
    }
    let table = names_table(&records, &wanted, &now)?;
    let file = laid_out(bytes, &tables, &table)?;
    let reads_back = said(&file)? == text;
    reads_back.then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font of two tables and no outlines: a head, and names for a Mac and for Windows.
    fn font() -> Vec<u8> {
        let wide = |text: &str| {
            text.encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<u8>>()
        };
        let texts = [
            b"Plain".to_vec(),
            wide("Plain"),
            wide("Bold"),
            wide("Plain Bold"),
        ];
        let whom: [([u16; 3], u16); 4] = [
            ([1, 0, 0], 1),
            ([3, 1, 0x409], 1),
            ([3, 1, 0x409], 2),
            ([3, 1, 0x409], 4),
        ];
        let mut names = vec![0, 0, 0, 4, 0, 6 + 48];
        let mut at = 0u16;
        for ((whom, name), text) in whom.iter().zip(&texts) {
            for number in whom.iter().chain([name]) {
                names.extend_from_slice(&number.to_be_bytes());
            }
            names.extend_from_slice(&(text.len() as u16).to_be_bytes());
            names.extend_from_slice(&at.to_be_bytes());
            at += text.len() as u16;
        }
        names.extend(texts.concat());
        let head = vec![9u8; 54];
        let mut file = vec![0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        let mut at = HEADER_BYTES + 2 * TABLE_RECORD_BYTES;
        for (tag, table) in [(b"head", &head), (b"name", &names)] {
            file.extend_from_slice(tag);
            file.extend_from_slice(&[0; 4]);
            file.extend_from_slice(&(at as u32).to_be_bytes());
            file.extend_from_slice(&(table.len() as u32).to_be_bytes());
            at += table.len().next_multiple_of(4);
        }
        for table in [&head, &names] {
            file.extend_from_slice(table);
            file.resize(file.len().next_multiple_of(4), 0);
        }
        file
    }

    #[test]
    fn a_fonts_names_are_written_for_every_reader_and_its_checks_add_up() {
        let file = font();
        let says = said(&file).expect("said");
        assert_eq!(says, "Family: Plain\nStyle: Bold\nFull Name: Plain Bold\n");
        let renamed = with_said(
            &file,
            "Family: Sturdy\nStyle: Bold\nFull Name: Sturdy Bold\n",
        )
        .expect("renamed");
        assert_eq!(
            said(&renamed).as_deref(),
            Some("Family: Sturdy\nStyle: Bold\nFull Name: Sturdy Bold\n")
        );
        // Both the Mac's record and Windows' say it, and the whole file sums as a font must.
        assert!(renamed.windows(6).any(|text| text == b"Sturdy"));
        assert_eq!(check(&renamed), WHOLE_CHECK);
        // The other table is as it was but for the whole file's check.
        let head = &renamed[HEADER_BYTES + 2 * TABLE_RECORD_BYTES..][..54];
        assert_eq!((&head[..8], &head[12..]), (&[9u8; 8][..], &[9u8; 42][..]));
        // A name the Mac's record cannot hold is refused, as is a line left out.
        assert_eq!(
            with_said(&file, "Family: Štýl\nStyle: Bold\nFull Name: Plain Bold\n"),
            None
        );
        assert_eq!(with_said(&file, "Family: Sturdy\n"), None);
        assert_eq!(said(b"wOFF and so on"), None);
    }
}
