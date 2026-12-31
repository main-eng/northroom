use super::*;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(10);

/// Leave to link, on a computer whose rules forbid nothing.
fn leave() -> Permit {
    rules::permit().expect("this computer's rules allow links")
}

/// A host with no relay and the address a device on the same machine dials it at.
fn local_host() -> (Host, Receiver<Event>, Address, Key) {
    let secret = Secret::generate();
    let key = secret.public();
    let (events, happened) = channel();
    let host = Host::start(leave(), secret, Relays::None, events).expect("the host starts");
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
    let client =
        Client::connect(leave(), phone, Relays::None, address).expect("the phone connects");

    client.send(Lane::Live, b"hello".to_vec());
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

    host.send(link, Lane::Live, b"welcome".to_vec());
    assert_eq!(client.receive(WAIT), Some(b"welcome".to_vec()));

    drop(client);
    assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Closed { link }));
}

/// A device that reached a host before dials the address it had, so a host that starts again must
/// be there: else every way to it goes through a relay first.
#[test]
fn a_host_that_starts_again_is_where_it_was() {
    let secret = Secret::generate();
    let start = || {
        let (events, _) = channel();
        Host::start(leave(), secret.clone(), Relays::None, events).expect("the host starts")
    };
    let ports = |host: &Host| -> Vec<u16> {
        let sockets = host.endpoint.bound_sockets();
        sockets.iter().map(SocketAddr::port).collect()
    };
    let before = start();
    let was = ports(&before);
    assert!(was.contains(&port_of(&secret.public())), "{was:?}");
    // With its port taken, as by another copy of the program, a host still starts.
    let other = start();
    assert!(ports(&other).iter().all(|port| !was.contains(port)));
    drop((before, other));
    assert_eq!(ports(&start()), was);
}

#[test]
fn a_closed_link_ends_for_the_device() {
    let (host, happened, address, _) = local_host();
    let client = Client::connect(leave(), Secret::generate(), Relays::None, address)
        .expect("the phone connects");
    client.send(Lane::Live, b"let me in".to_vec());
    let Event::Opened { link, .. } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    host.send(link, Lane::Live, b"no".to_vec());
    host.close(link);
    assert_eq!(client.receive(WAIT), Some(b"no".to_vec()));
    assert_eq!(client.receive(WAIT), None);
}

#[test]
fn a_large_message_arrives_whole() {
    let (host, happened, address, _) = local_host();
    let client = Client::connect(leave(), Secret::generate(), Relays::None, address)
        .expect("the phone connects");
    let large: Vec<u8> = (0..1_000_000u32).map(|n| n as u8).collect();
    client.send(Lane::Live, large.clone());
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
        leave(),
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
    let local = local::Local::start(leave(), &socket, events).expect("the socket listens");
    // `nc -U` joins its input and output to the socket, as the host's own program does for a
    // connection the person made.
    let mut joined = std::process::Command::new("nc");
    joined.arg("-U").arg(&socket);
    let client = Client::through(leave(), joined).expect("the program starts");

    client.send(Lane::Live, b"hello".to_vec());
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
    local.send(link, Lane::Live, b"welcome".to_vec());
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
    // Its output ends first, and the link must not be heard to close before it said why.
    let says = "exec >&-; sleep 0.2; echo 'no route to the host' >&2; exit 255";
    failing.args(["-c", says]);
    let client = Client::through(leave(), failing).expect("the program starts");
    assert_eq!(client.hear(WAIT), Heard::Closed);
    assert_eq!(client.said(), "no route to the host");
}

#[test]
fn dropping_a_link_through_a_program_ends_the_program() {
    let mut waiting = std::process::Command::new("cat");
    waiting.stdin(std::process::Stdio::piped());
    let client = Client::through(leave(), waiting).expect("the program starts");
    let sending = client.sending();
    sending.send(Lane::Live, b"echoed".to_vec());
    assert_eq!(client.receive(WAIT), Some(b"echoed".to_vec()));
    // Returns only once the program has ended, whoever still holds a way to send.
    drop(client);
    sending.send(Lane::Live, b"late".to_vec());
}

/// The key exchange a device with `groups` agrees on with a host as this crate makes one.
/// With no `groups` the device is as this crate makes one too.
fn agreed_with(
    groups: Option<Vec<&'static dyn rustls::crypto::SupportedKxGroup>>,
) -> Option<rustls::NamedGroup> {
    runtime().expect("a runtime").block_on(async {
        let host = endpoint(&leave(), &Secret::generate(), &Relays::None, true)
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

/// A device and a host's end of its link, with what the host heard.
fn linked() -> (Client, Host, Receiver<Event>, u64) {
    let (host, happened, address, _) = local_host();
    let client =
        Client::connect(leave(), Secret::generate(), Relays::None, address).expect("connects");
    client.send(Lane::Live, b"hello".to_vec());
    let Event::Opened { link, .. } = happened.recv_timeout(WAIT).expect("opened") else {
        panic!("the first event is the link opening");
    };
    assert!(happened.recv_timeout(WAIT).is_ok());
    (client, host, happened, link)
}

#[test]
fn a_large_message_still_comes_whole_while_the_device_keeps_sending() {
    let (client, host, _happened, link) = linked();
    let large: Vec<u8> = (0..MOST_MESSAGE_BYTES).map(|n| (n / 7) as u8).collect();
    for _ in 0..4 {
        host.send(link, Lane::Live, large.clone());
    }
    for _ in 0..4 {
        let started = std::time::Instant::now();
        loop {
            client.send(Lane::Live, b"key".to_vec());
            match client.hear(Duration::from_micros(200)) {
                Heard::Message(bytes) => break assert!(bytes == large),
                Heard::Quiet => assert!(started.elapsed() < WAIT, "it never came"),
                Heard::Closed => panic!("the link broke"),
            }
        }
    }
}

/// Sends down every lane both ways and hears each lane's messages whole and in order.
fn lanes_keep_their_order(
    client: &Client,
    happened: &Receiver<Event>,
    send: impl Fn(Lane, Vec<u8>),
) {
    client.open_lanes(&Lane::PACED);
    let lanes = [Lane::Files, Lane::Logs, Lane::Live, Lane::Output];
    // The host hears of the lanes before it has something for them.
    let said = |lane: usize, n: usize| {
        let length = [300_000, 40_000, 9, 60_000][lane];
        let mut bytes = vec![lane as u8; length];
        bytes[1] = n as u8;
        bytes
    };
    let check = |next: &dyn Fn() -> Vec<u8>| {
        let mut came = [0usize; 4];
        while came != [20; 4] {
            let bytes = next();
            let lane = usize::from(bytes[0]);
            assert!(
                bytes == said(lane, came[lane]),
                "lane {lane}, message {}",
                came[lane]
            );
            came[lane] += 1;
        }
    };
    for n in 0..20 {
        for (at, lane) in lanes.into_iter().enumerate() {
            client.send(lane, said(at, n));
        }
    }
    check(&|| match happened.recv_timeout(WAIT).expect("in time") {
        Event::Message { bytes, .. } => bytes,
        other => panic!("{other:?}"),
    });
    for n in 0..20 {
        for (at, lane) in lanes.into_iter().enumerate() {
            send(lane, said(at, n));
        }
    }
    check(&|| client.receive(WAIT).expect("in time"));
}

#[test]
fn each_lane_keeps_its_order_on_a_link_by_key() {
    let (client, host, happened, link) = linked();
    lanes_keep_their_order(&client, &happened, |lane, bytes| {
        host.send(link, lane, bytes)
    });
}

#[cfg(unix)]
#[test]
fn each_lane_keeps_its_order_through_a_program() {
    let socket = std::env::temp_dir().join(format!("nr-lanes-{}.sock", std::process::id()));
    let (events, happened) = channel();
    let local = local::Local::start(leave(), &socket, events).expect("the socket listens");
    let mut joined = std::process::Command::new("nc");
    joined.arg("-U").arg(&socket);
    let client = Client::through(leave(), joined).expect("the program starts");
    let Ok(Event::OpenedHere { link }) = happened.recv_timeout(WAIT) else {
        panic!("the first event is the link opening");
    };
    lanes_keep_their_order(&client, &happened, |lane, bytes| {
        local.send(link, lane, bytes)
    });
}

#[test]
fn what_was_said_last_arrives_before_a_device_goes() {
    let (client, _host, happened, link) = linked();
    client.send(Lane::Live, vec![1; 2_000_000]);
    client.send(Lane::Live, b"bye".to_vec());
    drop(client);
    let last: Vec<Event> = happened.iter().take(3).collect();
    let bye = b"bye".to_vec();
    assert_eq!(
        last[1..],
        [Event::Message { link, bytes: bye }, Event::Closed { link }]
    );
}

#[cfg(unix)]
pub(crate) mod far;
