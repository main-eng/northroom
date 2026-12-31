//! A notice for a device that is not connected: its words sealed so only that device reads
//! them, and handed to a relay that passes them to the device's maker (Apple, for a phone),
//! which is the one way to reach a phone whose app is not running. The relay and the maker see
//! which device is told and when, never what.

use crate::rules::Permit;
use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use std::time::Duration;

/// A relay that does not answer within this is given up on: the notice is late news by then.
const WAIT: Duration = Duration::from_secs(20);

fn key_of(key: &[u8; 32]) -> Option<LessSafeKey> {
    UnboundKey::new(&CHACHA20_POLY1305, key)
        .ok()
        .map(LessSafeKey::new)
}

/// `plain` sealed with `key` (ChaCha20-Poly1305): twelve random bytes, what they seal, and its
/// tag, which is the form Apple's CryptoKit opens as `ChaChaPoly.SealedBox(combined:)`. A key
/// seals few enough notices that a random nonce never repeats.
pub fn seal(key: &[u8; 32], plain: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let mut sealed = plain.to_vec();
    key_of(key)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut sealed,
        )
        .ok()?;
    Some([nonce.as_slice(), &sealed].concat())
}

/// What `seal` sealed, or `None` when `sealed` is not this key's or was changed.
pub fn unseal(key: &[u8; 32], sealed: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = sealed.split_at_checked(NONCE_LEN)?;
    let mut rest = rest.to_vec();
    let plain = key_of(key)?
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).ok()?,
            Aad::empty(),
            &mut rest,
        )
        .ok()?;
    Some(plain.to_vec())
}

/// What became of a notice handed to the relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Posted {
    /// The device's maker took it.
    Taken,
    /// The device no longer takes notices at this address, so it is not to be tried again.
    Gone,
    /// It did not get through this time.
    Failed(String),
}

fn read_status(status: u16) -> Posted {
    match status {
        200 => Posted::Taken,
        410 => Posted::Gone,
        other => Posted::Failed(format!("the relay answered {other}")),
    }
}

async fn send(url: &str, body: Vec<u8>) -> Result<u16, reqwest::Error> {
    let client = reqwest::Client::builder().timeout(WAIT).build()?;
    let answer = client
        .post(url)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await?;
    Ok(answer.status().as_u16())
}

/// Posts `body`, a JSON message, to the relay at `url` and waits for its answer. Call it off
/// any thread that must not wait.
pub fn post(_: Permit, url: &str, body: Vec<u8>) -> Posted {
    // The process's TLS provider, set once; iroh's links set the same one.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(failed) => return Posted::Failed(failed.to_string()),
    };
    match runtime.block_on(send(url, body)) {
        Ok(status) => read_status(status),
        Err(failed) => Posted::Failed(failed.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_notice_opens_only_with_its_key_and_whole() {
        let sealed = seal(&[7; 32], b"app needs you").unwrap();
        assert_eq!(sealed.len(), 12 + 13 + 16);
        assert_eq!(unseal(&[7; 32], &sealed).unwrap(), b"app needs you");
        assert_eq!(unseal(&[8; 32], &sealed), None);
        let mut changed = sealed.clone();
        changed[20] ^= 1;
        assert_eq!(unseal(&[7; 32], &changed), None);
        assert_eq!(unseal(&[7; 32], &sealed[..5]), None);
        assert_ne!(seal(&[7; 32], b"app needs you").unwrap(), sealed);
    }

    #[test]
    fn the_relay_s_answer_says_whether_to_try_the_address_again() {
        assert_eq!(read_status(200), Posted::Taken);
        assert_eq!(read_status(410), Posted::Gone);
        assert!(matches!(read_status(502), Posted::Failed(_)));
    }
}
