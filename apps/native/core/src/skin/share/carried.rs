//! A theme of the person's own on its way to another of their computers (ADR-0032), which asks
//! for it part by part. It arrives as it is: with its id, its version and where its photographs
//! were taken, which one sent to someone else (`Sending`) leaves behind.

use super::*;
use std::fs::File;
use std::time::{Duration, UNIX_EPOCH};

/// The most of a file one part holds.
const PART_BYTES: u64 = 512 * 1024;

/// Which theme it is and what it is made of: two computers that say the same have the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    /// The name its changes are kept under (`Skin::key`).
    pub key: String,
    /// What its folder is called, without the ending.
    pub name: String,
    /// `Parcel::content`.
    pub content: String,
    /// When the last of its files was written, in milliseconds since 1970.
    #[serde(default)]
    pub changed: u64,
    /// Someone else sent it, so it is not sent on as the person's own.
    #[serde(default)]
    pub received: bool,
    /// What that was made of as it came, which tells whether it was changed by hand since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came: Option<String>,
}

/// A place in a theme: byte `from` of one of its files, in the order of their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    pub file: usize,
    pub from: u64,
}

/// What a theme holds at `at`, up to `PART_BYTES` of the file called `file`; `next` is where it
/// goes on, unless this ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub at: At,
    pub file: String,
    pub bytes: Vec<u8>,
    pub next: Option<At>,
}

/// Which theme `skin` is, a folder of the person's in `skins`.
pub fn made(skins: &Path, skin: &Skin) -> Option<Made> {
    let key = skin.key().to_owned();
    let ledger = Ledger::look(skins);
    Some(Made {
        name: Path::new(&skin.id).file_stem()?.to_str()?.to_owned(),
        content: Parcel::of(skin).ok()?.content().ok()?,
        changed: written(skin.folder.as_ref()?),
        received: ledger.received.contains_key(&key),
        came: ledger.came(skin).cloned(),
        key,
    })
}

/// The skin in `skins` that is `made`, as it was made: one with no id of its own may have another
/// name here.
pub fn same(skins: &Path, made: &Made) -> Option<Skin> {
    let known = |skin: &Skin| skin.key() == made.key || skin.described.id.is_empty();
    let content = |skin: &Skin| Parcel::of(skin).ok()?.content().ok();
    let mut own = super::super::own(skins).into_iter();
    own.find(|skin| known(skin) && content(skin).as_ref() == Some(&made.content))
}

/// When the last file of the theme in `folder` was written.
fn written(folder: &Path) -> u64 {
    let files = files(folder).unwrap_or_default().into_iter();
    let written =
        files.filter_map(|(inner, _)| folder.join(inner).metadata().ok()?.modified().ok());
    let since = written
        .max()
        .and_then(|last| last.duration_since(UNIX_EPOCH).ok());
    since.map_or(0, |since| since.as_millis() as u64)
}

/// The skin in `skins` that is the theme `made` changed since: files of its were written here later
/// than any it had there.
pub fn newer(skins: &Path, made: &Made) -> Option<Skin> {
    let mut own = super::super::own(skins).into_iter();
    let skin = own.find(|skin| skin.key() == made.key)?;
    (written(skin.folder.as_ref()?) > made.changed).then_some(skin)
}

/// What the theme with `key` in `skins` holds at `at`. Its files go under the names they are held
/// as (`held_as`): the computer that asks may have another use for their own.
pub fn part(skins: &Path, key: &str, at: At) -> Option<Part> {
    let mut own = super::super::own(skins).into_iter();
    let folder = own.find(|skin| skin.key() == key)?.folder?;
    let files = files(&folder).ok()?;
    let inner: Vec<PathBuf> = files.iter().map(|(inner, _)| inner.clone()).collect();
    let held = held_as(&inner);
    let (own, length) = files.get(at.file)?;
    let (bytes, length) = if own == Path::new(FILE) {
        let whole = described(&folder, &inner, &held).ok()?;
        let rest = whole.get(usize::try_from(at.from).ok()?..)?;
        let some = rest.len().min(PART_BYTES as usize);
        (rest[..some].to_vec(), whole.len() as u64)
    } else {
        (read_from(&folder.join(own), at.from).ok()?, *length)
    };
    let upto = at.from + bytes.len() as u64;
    let next = if upto < length && !bytes.is_empty() {
        Some(At { from: upto, ..at })
    } else {
        let file = at.file + 1;
        (file < files.len()).then_some(At { file, from: 0 })
    };
    Some(Part {
        at,
        file: slashed(held.get(at.file)?),
        bytes,
        next,
    })
}

/// The `skin.json` of the theme in `folder`: as it is written, unless a file of its goes under
/// another name than its own.
fn described(folder: &Path, inner: &[PathBuf], held: &[PathBuf]) -> Result<Vec<u8>> {
    let written =
        file_at_most(&folder.join(FILE), super::super::MOST_DESCRIBED).ok_or_else(too_large)?;
    if inner == held {
        return Ok(written);
    }
    let mut described = serde_json::from_slice(&written)?;
    point_at(&mut described, inner, held);
    serde_json::to_vec_pretty(&described).map_err(Error::other)
}

/// What `file` holds from byte `from` on, up to `PART_BYTES` of it.
fn read_from(file: &Path, from: u64) -> Result<Vec<u8>> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = File::open(file)?;
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(PART_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A theme on its way here. Dropped before it is whole, nothing is left of it.
pub struct Coming {
    skins: PathBuf,
    made: Made,
    parcel: Parcel,
    _staging: Staging,
    /// Where it goes on, and the file that is of.
    wants: At,
    writing: Option<File>,
    files: usize,
    bytes: u64,
}

impl Coming {
    pub fn begin(skins: &Path, made: Made) -> Result<Self> {
        let parcel = Parcel::new(skins.join(format!(".{}.installing", new_id())))?;
        Ok(Self {
            skins: skins.to_owned(),
            made,
            _staging: Staging(parcel.folder.clone()),
            parcel,
            wants: At::default(),
            writing: None,
            files: 0,
            bytes: 0,
        })
    }

    /// The theme it is, and the part of it to ask for.
    pub fn wants(&self) -> (&Made, At) {
        (&self.made, self.wants)
    }

    /// Takes `part`, the one it wanted. The id of the skin it is here once that was the last.
    pub fn take(&mut self, part: &Part) -> Result<Option<String>> {
        use std::io::Write as _;
        if part.at.from == 0 {
            let to = self.parcel.place_for(Path::new(&part.file))?;
            self.writing = Some(File::create_new(to)?);
            self.files += 1;
        }
        self.bytes += part.bytes.len() as u64;
        within_limits(self.files, self.bytes)?;
        if let Some(writing) = &mut self.writing {
            writing.write_all(&part.bytes)?;
        }
        match part.next {
            Some(next) => self.wants = next,
            None => return self.arrived().map(Some),
        }
        Ok(None)
    }

    /// Moves it to where it belongs, in the place of the one there is by its key: the person has
    /// changed it since on the other computer. That one is kept until the next takes its place, and
    /// stays where it is when this one can't be put there.
    fn arrived(&mut self) -> Result<String> {
        self.writing = None;
        self.parcel.read_described()?;
        if self.parcel.content()? != self.made.content {
            return Err(Error::other("the theme changed on its way"));
        }
        // As old here as there, so that what is changed of it next is newer on either.
        let changed = UNIX_EPOCH + Duration::from_millis(self.made.changed);
        for (inner, _) in files(&self.parcel.folder)? {
            let file = File::options()
                .write(true)
                .open(self.parcel.folder.join(inner))?;
            file.set_modified(changed)?;
        }
        let key = &self.made.key;
        let mut own = super::super::own(&self.skins).into_iter();
        let had = own.find(|skin| skin.key() == key);
        // A name none had: what was read of the last one's pictures is kept by their paths.
        let folder = free(&file_name(&self.made.name), &names(&self.skins));
        let mut ledger = Ledger::read(&self.skins);
        let was = if self.made.received {
            ledger.received.entry(key.clone())
        } else {
            ledger.carried.entry(key.clone())
        };
        let was = was.or_default();
        match &had {
            Some(had) => replace(&self.skins, &had.id, &self.parcel.folder, &folder, was)?,
            None => std::fs::rename(&self.parcel.folder, self.skins.join(&folder))?,
        }
        let came = self.made.came.clone();
        was.came.extend(came.map(|came| (folder.clone(), came)));
        let previous = was.previous.clone();
        was.came
            .retain(|name, _| *name == folder || *name == previous);
        if let Err(error) = ledger.write(&self.skins) {
            if let Some(had) = &had {
                let previous = self.skins.join(PREVIOUS).join(&had.id);
                move_back(&previous, &self.skins.join(&had.id));
            }
            move_back(&self.skins.join(&folder), &self.parcel.folder);
            return Err(error);
        }
        Ok(folder)
    }
}
