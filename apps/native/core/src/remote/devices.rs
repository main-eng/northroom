//! The phones paired with this computer and this computer's own key, kept in one file in the
//! app's folder. A device is paired once, by reading a code off this screen (`pairing`), and
//! stays paired until the person forgets it. The file holds a private key, so only the person
//! may read it.

use crate::remote::set::Gone;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The file's name in the app's folder.
pub const FILE: &str = "phone-link.json";
/// The longest name a device is listed under.
const NAME_MOST: usize = 60;

/// A device's or this computer's key: 32 bytes, written as 64 hex digits.
pub type Key = [u8; 32];

pub fn key_hex(key: &Key) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads a key written by `key_hex`.
pub fn parse_key_hex(text: &str) -> Option<Key> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

/// A paired device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its public key, as `key_hex` writes it.
    pub key: String,
    /// What the device called itself when it paired.
    pub name: String,
    /// Where it takes notices while it is not connected, once it has said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notify: Option<Notify>,
    /// When it was last connected, in seconds since 1970, once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<u64>,
    /// When it was paired last (`set::Member::joined`).
    #[serde(default, skip_serializing_if = "is_unknown")]
    pub joined: u64,
}

fn is_unknown(when: &u64) -> bool {
    *when == 0
}

/// Where a device takes notices while it is not connected (`northroom_link::notice`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notify {
    /// The address its maker knows it by: for a phone, Apple's device token, as hex.
    pub token: String,
    /// Whether the token is one of Apple's test service, as an app run from Xcode has.
    pub sandbox: bool,
    /// The key its notices are sealed with, 32 bytes as hex. Only this computer and the device
    /// have it.
    pub key: String,
}

impl Notify {
    /// What a device said, when it is a token a maker could have given and a whole key.
    pub fn read(token: &str, sandbox: bool, key: &str) -> Option<Self> {
        let hex = |text: &str| text.bytes().all(|byte| byte.is_ascii_hexdigit());
        let fits = (64..=200).contains(&token.len()) && hex(token) && parse_key_hex(key).is_some();
        fits.then(|| Self {
            token: token.to_ascii_lowercase(),
            sandbox,
            key: key.to_owned(),
        })
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    secret: String,
    devices: Vec<Device>,
    /// When this computer was itself paired last, by a code of its own or another's.
    #[serde(default, skip_serializing_if = "is_unknown")]
    joined: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone: Vec<Gone>,
}

/// This computer's key and its paired devices, saved as they change.
pub struct Devices {
    path: PathBuf,
    secret: Key,
    devices: Vec<Device>,
    joined: u64,
    /// The devices the person took out, on this computer or another.
    gone: Vec<Gone>,
}

/// A device's name as listed: without control characters or outer spaces, at most `NAME_MOST`
/// characters, and never empty.
fn normalize_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let short: String = clean.trim().chars().take(NAME_MOST).collect();
    if short.is_empty() {
        "Phone".to_owned()
    } else {
        short
    }
}

fn read(path: &Path) -> Option<(Key, Kept)> {
    let kept: Kept = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some((parse_key_hex(&kept.secret)?, kept))
}

/// Writes `bytes` to `path` so that only the person can read them, replacing the file whole.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let (_, staged) = stage_private(path, bytes)?;
    std::fs::rename(staged, path)
}

/// As `write_private`, for a file with a key in it: the bytes are on the disk before they take
/// the place of the last ones. A power cut can else leave an empty file, and with it a new key
/// that no paired device knows.
pub(crate) fn write_keys(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let (file, staged) = stage_private(path, bytes)?;
    file.sync_all()?;
    std::fs::rename(staged, path)
}

/// Writes `bytes` beside `path`, where only the person can read them.
fn stage_private(path: &Path, bytes: &[u8]) -> std::io::Result<(std::fs::File, PathBuf)> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let staged = path.with_extension("writing");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&staged)?;
    std::io::Write::write_all(&mut file, bytes)?;
    Ok((file, staged))
}

impl Devices {
    /// What `path` keeps. With no readable file there, this computer takes the key `fresh`
    /// makes and has no devices; the file is written when the first device pairs.
    pub fn open(path: &Path, fresh: impl FnOnce() -> Key) -> Self {
        let (secret, kept) = read(path).unwrap_or_else(|| (fresh(), Kept::default()));
        Self {
            path: path.to_owned(),
            secret,
            devices: kept.devices,
            joined: kept.joined,
            gone: kept.gone,
        }
    }

    /// This computer's private key.
    pub fn secret(&self) -> Key {
        self.secret
    }

    pub fn list(&self) -> &[Device] {
        &self.devices
    }

    pub fn is_paired(&self, key: &Key) -> bool {
        let key = key_hex(key);
        self.devices.iter().any(|device| device.key == key)
    }

    /// Whether the device with the key written `key` is let in, as one paired at `joined` or later.
    pub fn lets_in(&self, key: &str, joined: u64) -> bool {
        let mut devices = self.devices.iter();
        devices.any(|device| device.key == key && device.joined >= joined)
    }

    /// Pairs the device with `key` now, or renames it when it is already paired. The person's
    /// devices need not have the same time: that is later than when it was taken out, if it was, or
    /// those that go by that would leave it out.
    pub fn pair(&mut self, key: &Key, name: &str) -> std::io::Result<()> {
        let now = crate::remote::set::now();
        let left = self.taken_out_at(&key_hex(key));
        self.comes_in(now);
        self.let_in(
            key,
            name,
            now.max(left.map_or(0, |left| left.saturating_add(1))),
        )
    }

    /// Lets in the device with `key`, which was paired at `joined` with this computer or with
    /// another of the person's.
    pub fn let_in(&mut self, key: &Key, name: &str, joined: u64) -> std::io::Result<()> {
        let key = key_hex(key);
        self.gone.retain(|gone| gone.key != key);
        let before = self.take(&key);
        self.devices.push(Device {
            key,
            name: normalize_name(name),
            seen: before.as_ref().and_then(|device| device.seen),
            joined: before
                .as_ref()
                .map_or(joined, |device| device.joined.max(joined)),
            notify: before.and_then(|device| device.notify),
        });
        self.save()
    }

    /// When this computer was itself paired last.
    pub fn joined(&self) -> u64 {
        self.joined
    }

    /// The person just paired this computer with another, by that one's code.
    pub fn joins(&mut self) -> std::io::Result<()> {
        self.comes_in(crate::remote::set::now());
        self.save()
    }

    /// This computer was itself paired `now`, unless it knows devices of the person's already: it
    /// is one of theirs since before then. One that was taken out, and has not heard, would else
    /// come back by pairing another.
    fn comes_in(&mut self, now: u64) {
        if self.devices.is_empty() {
            self.joined = self.joined.max(now);
        }
    }

    /// Another device of the person's says this computer was paired last at `when`.
    pub fn joined_at(&mut self, when: u64) -> std::io::Result<()> {
        if when <= self.joined {
            return Ok(());
        }
        self.joined = when;
        self.save()
    }

    pub fn gone(&self) -> &[Gone] {
        &self.gone
    }

    /// When the device with the key written `key` was taken out, if it was.
    pub fn taken_out_at(&self, key: &str) -> Option<u64> {
        let gone = self.gone.iter().filter(|gone| gone.key == key);
        gone.map(|gone| gone.when).max()
    }

    /// Whether the device with the key written `key` was taken out, and not paired since: one that
    /// says it `joined` later was.
    pub fn is_gone(&self, key: &str, joined: u64) -> bool {
        self.taken_out_at(key).is_some_and(|when| when >= joined)
    }

    /// The person takes the device with `key` out here and now, whatever time it says it was
    /// paired at: the clock of another device may be ahead.
    pub fn forgets(&mut self, key: &Key) -> std::io::Result<()> {
        let key = key_hex(key);
        let device = self.devices.iter().find(|device| device.key == key);
        let joined = device.map_or(0, |device| device.joined);
        let when = crate::remote::set::now().max(joined);
        self.takes_out(&key, when).map(|_| ())
    }

    /// The person took the device with the key written `key` out at `when`: it is let in no more,
    /// unless it was paired later than that. Whether that is news here.
    pub fn takes_out(&mut self, key: &str, when: u64) -> std::io::Result<bool> {
        let paired_since = |device: &Device| device.key == key && device.joined > when;
        if self.is_gone(key, when) || self.devices.iter().any(paired_since) {
            return Ok(false);
        }
        self.gone.retain(|gone| gone.key != key);
        self.gone.push(Gone {
            key: key.to_owned(),
            when,
        });
        self.devices.retain(|device| device.key != key);
        self.save().map(|()| true)
    }

    /// The device with `key` is connected `now`, in seconds since 1970, or was until now.
    pub fn saw(&mut self, key: &Key, now: u64) -> std::io::Result<()> {
        /// A link that comes and goes is not written down each time.
        const WRITTEN_EVERY: u64 = 60;
        let key = key_hex(key);
        let device = self.devices.iter_mut().find(|device| device.key == key);
        let Some(device) = device else {
            return Ok(());
        };
        if device
            .seen
            .is_some_and(|seen| now.abs_diff(seen) < WRITTEN_EVERY)
        {
            return Ok(());
        }
        device.seen = Some(now);
        self.save()
    }

    /// Takes the device with the key written `key` off the list.
    fn take(&mut self, key: &str) -> Option<Device> {
        let at = self.devices.iter().position(|device| device.key == key)?;
        Some(self.devices.remove(at))
    }

    /// Keeps where the device with `key` takes notices, or that it takes none.
    pub fn notify(&mut self, key: &Key, notify: Option<Notify>) -> std::io::Result<()> {
        let key = key_hex(key);
        if !self.devices.iter().any(|device| device.key == key) {
            return Ok(());
        }
        let mut changed = false;
        for device in &mut self.devices {
            let wanted = if device.key == key {
                notify.clone()
            } else if device.notify.as_ref().map(|n| &n.token) == notify.as_ref().map(|n| &n.token)
            {
                // A phone that paired again is a new device with the address it had: the
                // old one would get every notice twice, sealed with a key the phone threw away.
                None
            } else {
                continue;
            };
            changed |= device.notify != wanted;
            device.notify = wanted;
        }
        if changed {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Forgets `token` wherever it is kept: its maker said nothing is there any more.
    pub fn forget_token(&mut self, token: &str) -> std::io::Result<()> {
        let kept = |device: &&mut Device| device.notify.as_ref().is_some_and(|n| n.token == token);
        let mut found = false;
        for device in self.devices.iter_mut().filter(kept) {
            device.notify = None;
            found = true;
        }
        if found {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Forgets the device with `key`. It must pair again to connect.
    pub fn forget(&mut self, key: &Key) -> std::io::Result<()> {
        let key = key_hex(key);
        self.devices.retain(|device| device.key != key);
        self.save()
    }

    fn save(&self) -> std::io::Result<()> {
        let kept = Kept {
            secret: key_hex(&self.secret),
            devices: self.devices.clone(),
            joined: self.joined,
            gone: self.gone.clone(),
        };
        write_keys(&self.path, &serde_json::to_vec_pretty(&kept)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_reads_back_from_its_hex() {
        let key: Key = std::array::from_fn(|index| index as u8 * 7);
        assert_eq!(parse_key_hex(&key_hex(&key)), Some(key));
        assert_eq!(parse_key_hex("abc"), None);
        assert_eq!(parse_key_hex(&"zz".repeat(32)), None);
        assert_eq!(parse_key_hex(&"é".repeat(32)), None);
    }

    #[test]
    fn a_paired_device_is_still_paired_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let mut devices = Devices::open(&path, || [7; 32]);
        assert!(!path.exists());
        devices.pair(&[1; 32], "  My\u{7} phone ").unwrap();

        let reopened = Devices::open(&path, || [9; 32]);
        assert_eq!(reopened.secret(), [7; 32]);
        assert!(reopened.is_paired(&[1; 32]));
        assert!(!reopened.is_paired(&[2; 32]));
        assert_eq!(reopened.list()[0].name, "My phone");
    }

    #[test]
    fn pairing_again_renames_and_forgetting_unpairs() {
        let folder = tempfile::tempdir().unwrap();
        let mut devices = Devices::open(&folder.path().join(FILE), || [7; 32]);
        devices.pair(&[1; 32], "Old").unwrap();
        devices.pair(&[1; 32], "").unwrap();
        assert_eq!(devices.list().len(), 1);
        assert_eq!(devices.list()[0].name, "Phone");
        devices.forget(&[1; 32]).unwrap();
        assert!(!devices.is_paired(&[1; 32]));
    }

    #[test]
    fn a_phone_that_paired_again_takes_its_address_from_the_device_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let mut devices = Devices::open(&folder.path().join(FILE), || [7; 32]);
        devices.pair(&[1; 32], "Was").unwrap();
        devices.pair(&[2; 32], "Is").unwrap();
        devices.pair(&[3; 32], "Other").unwrap();
        let old = Notify::read(&"ab".repeat(32), true, &key_hex(&[5; 32])).unwrap();
        let new = Notify::read(&"ab".repeat(32), true, &key_hex(&[6; 32])).unwrap();
        let other = Notify::read(&"cd".repeat(32), true, &key_hex(&[8; 32])).unwrap();
        devices.notify(&[1; 32], Some(old)).unwrap();
        devices.notify(&[3; 32], Some(other.clone())).unwrap();
        devices.notify(&[2; 32], Some(new.clone())).unwrap();
        let kept: Vec<_> = devices.list().iter().map(|d| d.notify.clone()).collect();
        assert_eq!(kept, [None, Some(new), Some(other.clone())]);
        // One that stops taking notices leaves the others as they are.
        devices.notify(&[2; 32], None).unwrap();
        assert_eq!(devices.list()[2].notify, Some(other));
    }

    #[test]
    fn where_a_device_takes_notices_is_kept_until_its_maker_says_it_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let mut devices = Devices::open(&path, || [7; 32]);
        devices.pair(&[1; 32], "Phone").unwrap();
        let token = "AB".repeat(32);
        let notify = Notify::read(&token, true, &key_hex(&[5; 32])).unwrap();
        assert_eq!(notify.token, "ab".repeat(32));
        devices.notify(&[1; 32], Some(notify.clone())).unwrap();
        // A device nobody paired keeps nothing, and pairing again keeps what was said.
        devices.notify(&[2; 32], Some(notify.clone())).unwrap();
        devices.pair(&[1; 32], "Renamed").unwrap();
        let reopened = Devices::open(&path, || [9; 32]);
        assert_eq!(reopened.list().len(), 1);
        assert_eq!(reopened.list()[0].notify, Some(notify));
        devices.forget_token(&"ab".repeat(32)).unwrap();
        assert_eq!(Devices::open(&path, || [9; 32]).list()[0].notify, None);
        // Not a token, and not a key.
        assert_eq!(Notify::read("abc", true, &key_hex(&[5; 32])), None);
        assert_eq!(
            Notify::read(&"zz".repeat(32), true, &key_hex(&[5; 32])),
            None
        );
        assert_eq!(Notify::read(&token, true, "short"), None);
    }

    /// The clock of one is an hour ahead of the others'.
    #[test]
    fn a_device_is_taken_out_and_paired_again_whatever_time_the_others_have() {
        const HOUR: u64 = 3_600_000;
        let folder = tempfile::tempdir().unwrap();
        let mut here = Devices::open(&folder.path().join("here"), || [7; 32]);
        let mut there = Devices::open(&folder.path().join("there"), || [8; 32]);
        let (phone, ahead) = ([1; 32], crate::remote::set::now() + HOUR);
        for devices in [&mut here, &mut there] {
            devices.let_in(&phone, "Phone", ahead).unwrap();
        }
        here.forgets(&phone).unwrap();
        assert!(!here.is_paired(&phone));
        let gone = here.gone()[0].clone();
        assert!(there.takes_out(&gone.key, gone.when).unwrap());

        here.pair(&phone, "Phone").unwrap();
        assert!(!there.is_gone(&gone.key, here.list()[0].joined));
        // What it hears of when it was itself paired is never older than what it knew.
        here.joined_at(ahead).unwrap();
        here.joined_at(1).unwrap();
        here.joins().unwrap();
        here.pair(&phone, "Phone").unwrap();
        assert_eq!(here.joined(), ahead);
    }

    #[test]
    fn a_computer_that_pairs_another_device_was_itself_paired_no_later() {
        let folder = tempfile::tempdir().unwrap();
        let mut devices = Devices::open(&folder.path().join(FILE), || [7; 32]);
        devices.pair(&[1; 32], "Phone").unwrap();
        let joined = devices.joined();
        assert!(joined > 0);
        std::thread::sleep(std::time::Duration::from_millis(2));
        devices.pair(&[2; 32], "Laptop").unwrap();
        devices.joins().unwrap();
        assert_eq!(devices.joined(), joined);
        // Once it knows nobody, it comes in anew.
        devices.forget(&[1; 32]).unwrap();
        devices.forget(&[2; 32]).unwrap();
        devices.joins().unwrap();
        assert!(devices.joined() > joined);
        // And never earlier than another says it did.
        let ahead = crate::remote::set::now() + 3_600_000;
        devices.joined_at(ahead).unwrap();
        devices.joins().unwrap();
        assert_eq!(devices.joined(), ahead);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_person_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        Devices::open(&path, || [7; 32])
            .pair(&[1; 32], "Phone")
            .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
