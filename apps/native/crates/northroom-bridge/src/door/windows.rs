//! The way in on Windows: a named pipe only the person's programs can open.

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, TokenOwner, TokenUser, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Who may use the pipe: whoever owns it, which is the person, and nobody else.
const OWNER_ALONE: PCWSTR = w!("D:P(A;;GA;;;OW)");
const BUFFER_BYTES: u32 = 64 * 1024;
/// How long a way in that others are just using is waited for.
const BUSY_MOST: Duration = Duration::from_secs(5);

/// What a program that came in is spoken to over.
pub type Stream = Call;

/// One end of the pipe. What was written to it is read by the other end before it closes: the
/// system may drop what is still in a pipe that closes.
pub struct Call(File);

impl io::Read for &Call {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&self.0).read(buffer)
    }
}

impl io::Read for Call {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl io::Write for &Call {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}

impl io::Write for Call {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}

/// A pipe that is listened at, closed when this is dropped.
pub struct Door {
    pub address: PathBuf,
    closed: Arc<AtomicBool>,
}

/// Where the pipe named `name` is, which `keeps_in` has no part in: pipes are in a folder of the
/// system's own.
pub fn address(_keeps_in: &Path, name: &str) -> io::Result<PathBuf> {
    Ok(PathBuf::from(format!(r"\\.\pipe\northroom-{name}")))
}

impl Door {
    /// Listens at the pipe named `name` (`address`). Where a running program listens it is an
    /// error.
    pub fn open(
        keeps_in: &Path,
        name: &str,
        enters: impl Fn(Stream) + Send + 'static,
    ) -> io::Result<Self> {
        let address = address(keeps_in, name)?;
        // Made as the first of its name: were there one, it would be another program's.
        let mut waits = instance(&address, FILE_FLAG_FIRST_PIPE_INSTANCE)?;
        let closed = Arc::new(AtomicBool::new(false));
        let (at, is_closed) = (address.clone(), Arc::clone(&closed));
        std::thread::spawn(move || loop {
            let entered = connected(&waits);
            if is_closed.load(Ordering::SeqCst) {
                return;
            }
            // The next is there before this one is answered, so the name is never without one.
            let Ok(next) = instance(&at, FILE_FLAGS_AND_ATTRIBUTES(0)) else {
                return;
            };
            let call = std::mem::replace(&mut waits, next);
            if entered.is_ok() {
                enters(Call(call));
            }
        });
        Ok(Self { address, closed })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        // What waits for a call is woken by one, and finds this closed.
        let _ = enter(&self.address);
    }
}

/// Another end of the pipe at `address`, for one call.
fn instance(address: &Path, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<File> {
    let name: Vec<u16> = address.as_os_str().encode_wide().chain([0]).collect();
    let mut allows = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the name and the rule are strings that end with a nul. What the system makes of the
    // rule is read as the pipe is made, then freed once. The handle is this one's alone.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            OWNER_ALONE,
            SDDL_REVISION_1,
            &mut allows,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: allows.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX | flags,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER_BYTES,
            BUFFER_BYTES,
            0,
            Some(&attributes),
        );
        let failed = io::Error::last_os_error();
        LocalFree(Some(HLOCAL(allows.0)));
        if pipe.is_invalid() {
            return Err(failed);
        }
        Ok(File::from_raw_handle(pipe.0))
    }
}

/// Waits for a call to come over `pipe`.
fn connected(pipe: &File) -> windows::core::Result<()> {
    // SAFETY: waits on a pipe this holds, with nothing for the system to write to.
    match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
        // It came between the pipe being made and being waited on.
        Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
        connected => connected,
    }
}

/// Whether `pipe` is of whom this program's token has as one of `kinds`, each of which starts with
/// a SID. Whoever makes a pipe owns it, and nobody can say that another does.
fn is_owned_by(pipe: &File, kinds: &[TOKEN_INFORMATION_CLASS]) -> io::Result<bool> {
    let mut token = HANDLE::default();
    let mut owner = PSID::default();
    let mut about = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the token is owned here alone. The system writes who owns the pipe to `about`, which
    // `owner` points into and which is freed once, after its last use. What it writes of the token
    // is no longer than it is told `held` is, whose first word is then a pointer into it.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut about),
        )
        .ok()?;
        let is_it = |kind: &TOKEN_INFORMATION_CLASS| {
            // Twice the longest SID, and as a pointer is laid out.
            let mut held = [0_u64; 20];
            let mut size = size_of_val(&held) as u32;
            let into = Some(held.as_mut_ptr().cast());
            GetTokenInformation(HANDLE(token.as_raw_handle()), *kind, into, size, &mut size).is_ok()
                && EqualSid(owner, *held.as_ptr().cast::<PSID>()).is_ok()
        };
        let is_theirs = kinds.iter().any(is_it);
        LocalFree(Some(HLOCAL(about.0)));
        Ok(is_theirs)
    }
}

/// Comes in at `address`, where a program of the person's listens: anybody of this computer can
/// make a pipe of that name first. An administrator's programs may go by their group.
pub fn enter(address: &Path) -> io::Result<Stream> {
    let pipe = opened(address)?;
    if is_owned_by(&pipe, &[TokenUser, TokenOwner])? {
        Ok(Call(pipe))
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// The pipe at `address`, whoever listens there.
fn opened(address: &Path) -> io::Result<File> {
    let until = Instant::now() + BUSY_MOST;
    loop {
        // Whoever made the pipe is told who this is, and can do nothing as them.
        let opened = File::options()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(address);
        match opened {
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            opened => return opened,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // How far a program is trusted: a SID that nobody is, so it owns nothing. The primary group is
    // no such thing: for a person signed in with a Microsoft account it is the person's own SID.
    use windows::Win32::Security::TokenIntegrityLevel;

    #[test]
    fn a_pipe_is_entered_only_where_whoever_owns_it_is_the_person() {
        let name = format!("owned-{}", std::process::id());
        let door = Door::open(Path::new(""), &name, drop).expect("listening");
        assert!(enter(&door.address).is_ok());
        let pipe = opened(&door.address).expect("a pipe");
        let owned = |kinds: &[TOKEN_INFORMATION_CLASS]| is_owned_by(&pipe, kinds).expect("known");
        assert!(owned(&[TokenIntegrityLevel, TokenUser, TokenOwner]));
        assert!(!owned(&[TokenIntegrityLevel]) && !owned(&[]));
    }
}
