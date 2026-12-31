//! How long a key typed on one computer takes to be seen from the other, over a made-up road
//! between the two: so far, so fast, so much waiting room and so much loss. Run by name
//! (`cargo test --release far -- --ignored --nocapture`): it is a timing run, not a check.

use super::*;
use std::io::{Read, Write};
use std::net::UdpSocket;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

static APART: AtomicBool = AtomicBool::new(false);

/// Whether a host is to have only IPv6 and a device only IPv4: the two, which would otherwise
/// find each other on this one machine, then have no way to meet but the road, which has both.
pub(crate) fn apart() -> bool {
    APART.load(Ordering::Relaxed)
}

/// A road between two computers, the same both ways.
#[derive(Clone, Copy)]
struct Road {
    /// There and back, with nothing else on the road.
    round_trip: Duration,
    bits_a_second: f64,
    /// How long what waits at the narrow place may take to pass; more is dropped, as a home
    /// router does.
    waits: Duration,
    /// Of a thousand packets, how many are lost.
    lost: u32,
}

/// One direction of a road: takes packets, hands each on when it would arrive.
fn way(road: Road, mut deliver: impl FnMut(Vec<u8>) + Send + 'static) -> Sender<Vec<u8>> {
    let (put, taken) = channel::<Vec<u8>>();
    let (due, waiting) = channel::<(Instant, Vec<u8>)>();
    std::thread::spawn(move || {
        let mut free = Instant::now();
        let mut dice = 0x2545_F491_4F6C_DD1Du64;
        for packet in taken {
            let now = Instant::now();
            free = free.max(now);
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            if free - now > road.waits || dice % 1000 < u64::from(road.lost) {
                continue;
            }
            free += Duration::from_secs_f64(packet.len() as f64 * 8.0 / road.bits_a_second);
            let _ = due.send((free + road.round_trip / 2, packet));
        }
    });
    std::thread::spawn(move || {
        for (due, packet) in waiting {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            deliver(packet);
        }
    });
    put
}

/// Lays `road` in front of the host at `host`; the address to dial instead of the host's.
fn lay(road: Road, host: SocketAddr) -> SocketAddr {
    let near = UdpSocket::bind("127.0.0.1:0").expect("a socket");
    let far = UdpSocket::bind("[::1]:0").expect("a socket");
    far.connect(host).expect("the host's address");
    let address = near.local_addr().expect("bound");
    let client = Arc::new(Mutex::new(None));
    let (sends, answers) = (
        far.try_clone().expect("a socket"),
        near.try_clone().expect("a socket"),
    );
    let there = way(road, move |packet| drop(sends.send(&packet)));
    let answered = Arc::clone(&client);
    let back = way(road, move |packet| {
        if let Some(client) = *answered.lock().unwrap() {
            let _ = answers.send_to(&packet, client);
        }
    });
    std::thread::spawn(move || {
        let mut buffer = [0u8; 65536];
        while let Ok((read, from)) = near.recv_from(&mut buffer) {
            *client.lock().unwrap() = Some(from);
            let _ = there.send(buffer[..read].to_vec());
        }
    });
    std::thread::spawn(move || {
        let mut buffer = [0u8; 65536];
        while let Ok(read) = far.recv(&mut buffer) {
            let _ = back.send(buffer[..read].to_vec());
        }
    });
    address
}

/// How much a connection such as SSH takes in before it makes the end that writes wait.
const HOLDS_BYTES: f64 = 2.0 * 1024.0 * 1024.0;

/// Carries what `from` says to `to` as `road` would, losing nothing: what is lost there is sent
/// again by the connection itself.
fn pour(road: Road, mut from: UnixStream, mut to: UnixStream) {
    let (due, waiting) = channel::<(Instant, Vec<u8>)>();
    std::thread::spawn(move || {
        for (due, bytes) in waiting {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            if to.write_all(&bytes).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        let holds = Duration::from_secs_f64(HOLDS_BYTES * 8.0 / road.bits_a_second);
        let mut free = Instant::now();
        let mut buffer = [0u8; 4096];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            let now = Instant::now();
            free = free.max(now) + Duration::from_secs_f64(read as f64 * 8.0 / road.bits_a_second);
            let _ = due.send((free + road.round_trip / 2, buffer[..read].to_vec()));
            std::thread::sleep((free - now).saturating_sub(holds));
        }
    });
}

/// Lays `road` in front of the socket at `host`; the socket to join instead.
fn lay_pipe(road: Road, host: &Path) -> PathBuf {
    let near = host.with_extension("far");
    let listener = UnixListener::bind(&near).expect("a socket");
    let host = host.to_path_buf();
    std::thread::spawn(move || {
        let (device, _) = listener.accept().expect("a device");
        let host = UnixStream::connect(host).expect("the host's socket");
        pour(road, device.try_clone().unwrap(), host.try_clone().unwrap());
        pour(road, host, device);
    });
    near
}

/// A host that answers over `road`, and a device joined to it by key or through a program.
fn joined(road: Road, by_key: bool) -> Client {
    if by_key {
        let (host, happened, mut address, _) = local_host();
        address.direct = vec![lay(road, host.endpoint.bound_sockets()[0])];
        answering(happened, move |link, lane, bytes| {
            host.send(link, lane, bytes)
        });
        return Client::connect(leave(), Secret::generate(), Relays::None, address)
            .expect("connects");
    }
    let name = format!("nr-far-{:?}.sock", std::thread::current().id());
    let socket = std::env::temp_dir().join(name.replace(['(', ')'], ""));
    let _ = std::fs::remove_file(socket.with_extension("far"));
    let (events, happened) = channel();
    let local = local::Local::start(leave(), &socket, events).expect("the socket listens");
    answering(happened, move |link, lane, bytes| {
        local.send(link, lane, bytes)
    });
    let mut program = std::process::Command::new("nc");
    program.arg("-U").arg(lay_pipe(road, &socket));
    Client::through(leave(), program).expect("the program starts")
}

const KEY: u8 = b'k';
const READ: u8 = b'r';
const PIECE: usize = 1024 * 1024;

/// Sends back each key, and a piece of a file for each read.
fn answering(happened: Receiver<Event>, send: impl Fn(u64, Lane, Vec<u8>) + Send + 'static) {
    std::thread::spawn(move || {
        for event in happened {
            let Event::Message { link, bytes } = event else {
                continue;
            };
            if bytes[0] == KEY {
                send(link, Lane::Live, bytes);
            } else {
                send(link, Lane::Files, vec![b'd'; PIECE]);
            }
        }
    });
}

/// What a key took to come back, at the middle and at the hundredth worst, in milliseconds,
/// how many came back, and how much of a file came meanwhile, in megabits a second.
struct Took {
    middle: f64,
    worst: f64,
    back: f64,
    copied: f64,
}

/// Types for `seconds`, while a file is copied over the link or not.
fn typed(client: &Client, road: Road, seconds: u64, copying: bool) -> Took {
    client.send(Lane::Live, vec![KEY; 9]);
    assert!(client.receive(WAIT).is_some());
    // The copy gets up to speed first.
    let (reads, gets_ready) = if copying { (2, 2) } else { (0, 0) };
    for _ in 0..reads {
        client.send(Lane::Live, vec![READ]);
    }
    let started = Instant::now() + Duration::from_secs(gets_ready);
    let since = |at: Instant| at.saturating_duration_since(started);
    let (mut sent, mut copied) = (0u64, 0usize);
    let mut took = Vec::new();
    while since(Instant::now()) < Duration::from_secs(seconds) {
        let now = Instant::now();
        if now >= started + Duration::from_millis(40 * sent) {
            sent += 1;
            let at = since(now).as_micros() as u64;
            client.send(Lane::Live, [&[KEY][..], &at.to_be_bytes()].concat());
        }
        let Some(bytes) = client.receive(Duration::from_millis(1)) else {
            continue;
        };
        if bytes[0] == KEY {
            let at = u64::from_be_bytes(bytes[1..9].try_into().unwrap());
            took.push((since(Instant::now()).as_micros() as u64 - at) as f64 / 1000.0);
        } else {
            copied += usize::from(Instant::now() > started) * bytes.len();
            client.send(Lane::Live, vec![READ]);
        }
    }
    took.sort_by(f64::total_cmp);
    let least = took.first().copied().unwrap_or(f64::INFINITY);
    assert!(
        least >= road.round_trip.as_secs_f64() * 1000.0,
        "the road was gone round"
    );
    let at = |part: f64| took.get((took.len() as f64 * part) as usize).copied();
    Took {
        middle: at(0.5).unwrap_or(f64::INFINITY),
        worst: at(0.99).unwrap_or(f64::INFINITY),
        back: took.len() as f64 / sent as f64 * 100.0,
        copied: copied as f64 * 8.0 / seconds as f64 / 1e6,
    }
}

#[test]
#[ignore = "a timing run"]
fn far_keys_come_back() {
    APART.store(true, Ordering::Relaxed);
    println!("link  round trip, loss | alone: middle, 99th | copying on one line: middle, 99th, back, Mbit/s | in lanes: the same");
    for by_key in [true, false] {
        for (round_trip, lost) in [(1, 0), (20, 0), (60, 0), (120, 0), (60, 10)] {
            if !by_key && lost > 0 {
                continue;
            }
            let road = Road {
                round_trip: Duration::from_millis(round_trip),
                bits_a_second: 20e6,
                waits: Duration::from_millis(100),
                lost,
            };
            compared(road, by_key);
        }
    }
}

/// Prints what keys took over `road` alone, beside a copy on one line, and in lanes.
fn compared(road: Road, by_key: bool) {
    let run = move |copying: bool, lanes: bool| {
        let client = joined(road, by_key);
        if lanes {
            client.open_lanes(&[Lane::Logs, Lane::Files]);
        }
        typed(&client, road, 6, copying)
    };
    let [alone, line, lanes] = std::thread::scope(|all| {
        let runs = [(false, false), (true, false), (true, true)];
        runs.map(|(copying, lanes)| all.spawn(move || run(copying, lanes)))
            .map(|run| run.join().unwrap())
    });
    print!("{}", if by_key { "key " } else { "pipe" });
    print!("  {:>4} ms", road.round_trip.as_millis());
    print!(" {:>4}%", f64::from(road.lost) / 10.0);
    print!(" | {:>6.0} {:>6.0}", alone.middle, alone.worst);
    for took in [line, lanes] {
        let Took {
            middle,
            worst,
            back,
            copied,
        } = took;
        print!(" | {middle:>6.0} {worst:>6.0} {back:>4.0}% {copied:>5.1}");
    }
    println!();
}
