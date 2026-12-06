use super::*;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(10);

/// A host with no relay and the address a device on the same machine dials it at.
fn local_host() -> (Host, Receiver<Event>, Address, Key) {
    let secret = Secret::generate();
    let key = secret.public();
    let (events, happened) = channel();
    let host = Host::start(secret, Relays::None, events).expect("the host starts");
    let mut address = host.address();
    // The host listens on every interface; dial it on this machine.
    address.direct = address
        .direct
        .iter()
        .map(|bound| SocketAddr::from(([127, 0, 0, 1], bound.port())))
        .collect();
    (host, happened, address, key)
}

#[test]
fn a_secret_survives_being_stored() {
    let secret = Secret::generate();
    assert_eq!(
        Secret::from_bytes(&secret.to_bytes()).public(),
        secret.public()
    );
}

#[test]
fn messages_cross_both_ways_and_the_host_learns_who_dialled() {
    let (host, happened, address, host_key) = local_host();
    assert_eq!(address.key, host_key);
    let phone = Secret::generate();
    let phone_key = phone.public();
    let client = Client::connect(phone, Relays::None, address).expect("the phone connects");

    client.send(b"hello".to_vec());
    let Event::Opened { link, peer } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    assert_eq!(peer, phone_key);
    assert_eq!(
        happened.recv_timeout(WAIT),
        Ok(Event::Message {
            link,
            bytes: b"hello".to_vec()
        })
    );

    host.send(link, b"welcome".to_vec());
    assert_eq!(client.receive(WAIT), Some(b"welcome".to_vec()));

    drop(client);
    assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Closed { link }));
}

#[test]
fn a_closed_link_ends_for_the_device() {
    let (host, happened, address, _) = local_host();
    let client =
        Client::connect(Secret::generate(), Relays::None, address).expect("the phone connects");
    client.send(b"let me in".to_vec());
    let Event::Opened { link, .. } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    host.send(link, b"no".to_vec());
    host.close(link);
    assert_eq!(client.receive(WAIT), Some(b"no".to_vec()));
    assert_eq!(client.receive(WAIT), None);
}

#[test]
fn a_large_message_arrives_whole() {
    let (host, happened, address, _) = local_host();
    let client =
        Client::connect(Secret::generate(), Relays::None, address).expect("the phone connects");
    let large: Vec<u8> = (0..1_000_000u32).map(|n| n as u8).collect();
    client.send(large.clone());
    let Event::Opened { link, .. } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    assert_eq!(
        happened.recv_timeout(WAIT),
        Ok(Event::Message { link, bytes: large })
    );
    drop(host);
}

#[test]
fn a_relay_address_must_be_a_url() {
    let (events, _happened) = channel();
    let failed = Host::start(
        Secret::generate(),
        Relays::At("not a url".to_owned()),
        events,
    );
    assert!(failed.is_err());
}

#[cfg(unix)]
#[test]
fn a_link_through_a_program_reaches_this_computer_s_own_socket() {
    let folder = std::env::temp_dir().join(format!("nr-link-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let socket = folder.join("host.sock");
    let (events, happened) = channel();
    let local = local::Local::start(&socket, events).expect("the socket listens");
    // `nc -U` joins its input and output to the socket, as the host's own program does for a
    // connection the person made.
    let mut joined = std::process::Command::new("nc");
    joined.arg("-U").arg(&socket);
    let client = Client::through(joined).expect("the program starts");

    client.send(b"hello".to_vec());
    let Event::OpenedHere { link } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    assert!(local::is_local(link));
    assert_eq!(
        happened.recv_timeout(WAIT),
        Ok(Event::Message {
            link,
            bytes: b"hello".to_vec()
        })
    );
    local.send(link, b"welcome".to_vec());
    assert_eq!(client.receive(WAIT), Some(b"welcome".to_vec()));

    // The host ends the link: the client hears it closed.
    local.close(link);
    assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Closed { link }));
    let mut heard = client.hear(WAIT);
    while matches!(heard, Heard::Message(_)) {
        heard = client.hear(WAIT);
    }
    assert_eq!(heard, Heard::Closed);
    drop(local);
    assert!(!socket.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_program_that_cannot_reach_the_other_end_says_why() {
    let mut failing = std::process::Command::new("sh");
    failing.args(["-c", "echo 'no route to the host' >&2; exit 255"]);
    let client = Client::through(failing).expect("the program starts");
    assert_eq!(client.hear(WAIT), Heard::Closed);
    assert_eq!(client.said(), "no route to the host");
}

#[test]
fn dropping_a_link_through_a_program_ends_the_program() {
    let mut waiting = std::process::Command::new("cat");
    waiting.stdin(std::process::Stdio::piped());
    let client = Client::through(waiting).expect("the program starts");
    let sending = client.sending().expect("the link is open");
    sending.send(b"echoed".to_vec());
    assert_eq!(client.receive(WAIT), Some(b"echoed".to_vec()));
    drop(sending);
    // Returns only once the program has ended.
    drop(client);
}

/// The key exchange a device with `groups` agrees on with a host as this crate makes one.
/// With no `groups` the device is as this crate makes one too.
fn agreed_with(
    groups: Option<Vec<&'static dyn rustls::crypto::SupportedKxGroup>>,
) -> Option<rustls::NamedGroup> {
    runtime().expect("a runtime").block_on(async {
        let host = endpoint(&Secret::generate(), &Relays::None, true)
            .await
            .expect("the host binds");
        let mut address = address_of(&host);
        address.direct = address
            .direct
            .iter()
            .map(|bound| SocketAddr::from(([127, 0, 0, 1], bound.port())))
            .collect();
        let mut builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
        if let Some(kx_groups) = groups {
            builder =
                builder.crypto_provider(std::sync::Arc::new(rustls::crypto::CryptoProvider {
                    kx_groups,
                    ..rustls::crypto::aws_lc_rs::default_provider()
                }));
        }
        let device = builder.bind().await.expect("the device binds");
        let accept = async { host.accept().await.expect("a dial").await };
        let dial = device.connect(dialled(&address).expect("an address"), PROTOCOL);
        let (accepted, connection) = tokio::join!(accept, dial);
        let data = connection
            .expect("the device connects")
            .handshake_data()
            .expect("a finished handshake")
            .downcast::<noq::crypto::rustls::HandshakeData>()
            .expect("a TLS handshake");
        drop(accepted);
        data.negotiated_key_exchange_group
    })
}

#[test]
fn two_of_these_agree_their_keys_the_post_quantum_way() {
    assert_eq!(agreed_with(None), Some(rustls::NamedGroup::X25519MLKEM768));
}

#[test]
fn a_device_from_before_post_quantum_still_connects() {
    let old = vec![rustls::crypto::aws_lc_rs::kx_group::X25519];
    assert_eq!(agreed_with(Some(old)), Some(rustls::NamedGroup::X25519));
}
