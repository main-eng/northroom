//! What both sides share: the bytes that name a connection, and a descriptor sent over a
//! socket with a message (`SCM_RIGHTS`).

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;

/// The first byte of a control connection.
pub(crate) const CONTROL: u8 = b'C';
/// The first byte of a data connection.
pub(crate) const DATA: u8 = b'D';

/// Room for one descriptor's control message, aligned as its header needs.
type Room = [u64; 4];

/// How many bytes of `Room` one descriptor's control message takes.
fn room_bytes() -> usize {
    // SAFETY: computes a size from a constant; reads no memory.
    unsafe { libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as usize }
}

/// A message header for one piece of data at `data` and one descriptor's room at `room`.
fn header(data: &mut libc::iovec, room: &mut Room) -> libc::msghdr {
    // SAFETY: an all-zero header is a valid one: no name, no data, no control.
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = data;
    message.msg_iovlen = 1;
    message.msg_control = room.as_mut_ptr().cast();
    message.msg_controllen = room_bytes() as _;
    message
}

/// Sends `bytes` on `stream` with `descriptor`, which the other side receives as one of its own.
pub(crate) fn send_with(stream: &UnixStream, bytes: &[u8], descriptor: RawFd) -> io::Result<()> {
    let mut data = libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    };
    let mut room: Room = [0; 4];
    let message = header(&mut data, &mut room);
    // SAFETY: the header points at `room`, which is aligned for a control header and large
    // enough for one descriptor (`room_bytes`), so the first header and its data are inside it.
    unsafe {
        let first = libc::CMSG_FIRSTHDR(&message);
        (*first).cmsg_level = libc::SOL_SOCKET;
        (*first).cmsg_type = libc::SCM_RIGHTS;
        (*first).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(first).cast::<RawFd>(), descriptor);
    }
    // SAFETY: `message` points at `data` and `room`, both alive for the call, and `data` at
    // `bytes`, which the call only reads.
    let sent = unsafe { libc::sendmsg(stream.as_raw_fd(), &message, 0) };
    match usize::try_from(sent) {
        Err(_) => Err(io::Error::last_os_error()),
        Ok(sent) if sent == bytes.len() => Ok(()),
        Ok(_) => Err(io::Error::other("the message was sent only in part")),
    }
}

/// The descriptor that came with `message`, as one this process now owns and closes when a
/// program is started.
fn descriptor_in(message: &libc::msghdr) -> Option<OwnedFd> {
    // SAFETY: the system filled `message`'s control room, so its first header, when there is
    // one, lies inside that room with its data after it.
    let received = unsafe {
        let first = libc::CMSG_FIRSTHDR(message);
        if first.is_null()
            || (*first).cmsg_level != libc::SOL_SOCKET
            || (*first).cmsg_type != libc::SCM_RIGHTS
        {
            return None;
        }
        std::ptr::read_unaligned(libc::CMSG_DATA(first).cast::<RawFd>())
    };
    // SAFETY: a descriptor received this way is open and belongs to nobody else here.
    let owned = unsafe { OwnedFd::from_raw_fd(received) };
    // SAFETY: sets a flag on a descriptor this function owns.
    unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    Some(owned)
}

/// Reads into `buffer` from `stream`, and the descriptor sent with what was read, if one was.
/// Returns how many bytes were read; none means the other side closed.
pub(crate) fn receive_with(
    stream: &UnixStream,
    buffer: &mut [u8],
) -> io::Result<(usize, Option<OwnedFd>)> {
    let mut data = libc::iovec {
        iov_base: buffer.as_mut_ptr().cast(),
        iov_len: buffer.len(),
    };
    let mut room: Room = [0; 4];
    let mut message = header(&mut data, &mut room);
    // SAFETY: `message` points at `data` and `room`, both alive for the call, and `data` at
    // `buffer`, which the call fills no further than its length.
    let read = unsafe { libc::recvmsg(stream.as_raw_fd(), &mut message, 0) };
    let read = usize::try_from(read).map_err(|_| io::Error::last_os_error())?;
    Ok((read, descriptor_in(&message)))
}

/// Sets or clears `flag` among `descriptor`'s status flags.
pub(crate) fn set_status(descriptor: RawFd, flag: libc::c_int, on: bool) -> io::Result<()> {
    // SAFETY: reads the flags of a descriptor the caller holds open.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    let flags = if on { flags | flag } else { flags & !flag };
    // SAFETY: sets the flags of a descriptor the caller holds open.
    if unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Has `descriptor` closed when this process starts a program.
pub(crate) fn close_on_start(descriptor: RawFd) {
    // SAFETY: sets a flag on a descriptor the caller holds open.
    unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
}

/// The words of one line: what it says, then up to three numbers. `None` for a line that is
/// not text.
pub(crate) fn words(line: &[u8]) -> Option<Vec<&str>> {
    let line = std::str::from_utf8(line).ok()?;
    Some(line.split_ascii_whitespace().collect())
}

/// Takes the first line out of `heard`, without the byte that ends it. `None` until a whole
/// line is there.
pub(crate) fn take_line(heard: &mut Vec<u8>) -> Option<Vec<u8>> {
    let end = heard.iter().position(|byte| *byte == b'\n')?;
    let mut line: Vec<u8> = heard.drain(..=end).collect();
    line.pop();
    Some(line)
}
