//! What the person's running programs use under a folder, as the system says: the program each
//! was started from, the folder it works in and the files it holds open. Any version of the
//! bridge, and any agent's program, is seen alike, since nothing is asked of them.

use std::io;
use std::path::{Path, PathBuf};

/// The paths under `folder`, which is as the system resolves it (`fs::canonicalize`), that the
/// person's running programs were started from, work in or hold open. An error when the
/// system can't list its programs, or can't say what one of the person's uses: then nobody
/// knows what is in use.
pub(super) fn under(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut used = Vec::new();
    for process in system::processes()? {
        let paths = system::paths_of(process)?;
        used.extend(paths.into_iter().filter(|path| path.starts_with(folder)));
    }
    Ok(used)
}

/// Whether the process `id` is running, the person's or anyone's.
pub(super) fn is_running(id: i32) -> bool {
    // SAFETY: signal 0 sends nothing; the call only says whether the process is there.
    let sent = unsafe { libc::kill(id, 0) };
    sent == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Whether `error` says the process went, or is someone else's: either way it holds nothing of
/// the person's.
fn holds_nothing(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ESRCH | libc::EPERM | libc::EACCES)
    ) || error.kind() == io::ErrorKind::NotFound
}

#[cfg(target_os = "macos")]
mod system {
    use super::holds_nothing;
    use std::ffi::{c_char, c_int, OsStr};
    use std::io;
    use std::mem::size_of;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    /// A file a process holds open, with its path: `struct vnode_fdinfowithpath` of
    /// `<sys/proc_info.h>`, which `libc` does not declare.
    #[repr(C)]
    struct OpenFile {
        file: FileInfo,
        vnode: libc::vnode_info_path,
    }

    /// `struct proc_fileinfo` of `<sys/proc_info.h>`.
    #[repr(C)]
    struct FileInfo {
        open_flags: u32,
        status: u32,
        offset: libc::off_t,
        kind: i32,
        guard_flags: u32,
    }

    /// The `proc_pidfdinfo` flavour that answers an `OpenFile` (`PROC_PIDFDVNODEPATHINFO`).
    const OPEN_FILE: c_int = 2;
    /// Room for the processes that start while they are being listed.
    const MORE_PROCESSES: usize = 256;

    /// Every process on the computer.
    pub(super) fn processes() -> io::Result<Vec<i32>> {
        // SAFETY: with no buffer the call writes nothing and says how many processes there are.
        let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        let mut room = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
        loop {
            room += MORE_PROCESSES;
            let mut processes = vec![0_i32; room];
            let bytes = c_int::try_from(room * size_of::<i32>()).map_err(io::Error::other)?;
            // SAFETY: the system writes at most `bytes` bytes into `processes`, which holds
            // that many, and says how many processes it wrote.
            let listed = unsafe { libc::proc_listallpids(processes.as_mut_ptr().cast(), bytes) };
            let listed = usize::try_from(listed).map_err(|_| io::Error::last_os_error())?;
            // A list that filled its room may have left processes out: it is asked again.
            if listed < room {
                processes.truncate(listed);
                return Ok(processes);
            }
        }
    }

    /// What the process `id` was started from, works in and holds open, when it is the
    /// person's; nothing when it went or is someone else's.
    pub(super) fn paths_of(id: i32) -> io::Result<Vec<PathBuf>> {
        match person_s(id) {
            Ok(true) => {}
            Ok(false) => return Ok(Vec::new()),
            Err(error) if holds_nothing(&error) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        }
        let parts: [io::Result<Vec<PathBuf>>; 3] = [
            program_of(id).map(|program| program.into_iter().collect()),
            folder_of(id).map(|folder| folder.into_iter().collect()),
            files_of(id),
        ];
        let mut paths = Vec::new();
        for part in parts {
            match part {
                Ok(found) => paths.extend(found),
                Err(error) if holds_nothing(&error) => return Ok(Vec::new()),
                Err(error) => return Err(error),
            }
        }
        Ok(paths)
    }

    /// Whether the process `id` runs as the person running this.
    fn person_s(id: i32) -> io::Result<bool> {
        // SAFETY: an all-zero `proc_bsdinfo` is a valid value for the call to overwrite.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        asked(id, libc::PROC_PIDTBSDINFO, &mut info)?;
        // SAFETY: `getuid` reads this process's user and can't fail.
        Ok(info.pbi_uid == unsafe { libc::getuid() })
    }

    /// Runs `call`, which says how many bytes it wrote, with the error number cleared first: a
    /// call that writes nothing about a process that has gone sets none, and one that failed
    /// says why. Nothing written and no error is 0.
    fn counted(call: impl FnOnce() -> c_int) -> io::Result<usize> {
        // SAFETY: `__error` points at this thread's error number, which nothing else writes
        // between here and the call.
        unsafe { *libc::__error() = 0 };
        let written = call();
        let error = io::Error::last_os_error();
        match (usize::try_from(written), error.raw_os_error()) {
            (Ok(written), _) if written > 0 => Ok(written),
            (Ok(_), Some(0) | None) => Ok(0),
            _ => Err(error),
        }
    }

    /// Has the system write what it knows of the process `id` as `flavour` into `into`, all of
    /// it, or says why it did not. A process that has gone is `ESRCH`.
    fn asked<T>(id: i32, flavour: c_int, into: &mut T) -> io::Result<()> {
        let size = c_int::try_from(size_of::<T>()).map_err(io::Error::other)?;
        // SAFETY: the system writes at most `size` bytes into `into`, which holds that many.
        let call =
            || unsafe { libc::proc_pidinfo(id, flavour, 0, std::ptr::from_mut(into).cast(), size) };
        match counted(call)? {
            0 => Err(io::Error::from_raw_os_error(libc::ESRCH)),
            written if written == size_of::<T>() => Ok(()),
            written => Err(io::Error::other(format!(
                "the system answered {written} bytes where {} were asked for",
                size_of::<T>()
            ))),
        }
    }

    /// The program the process `id` was started from. A process that has gone is `ESRCH`.
    fn program_of(id: i32) -> io::Result<Option<PathBuf>> {
        let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let room = u32::try_from(path.len()).map_err(io::Error::other)?;
        // SAFETY: the system writes at most `room` bytes into `path`, which holds that many.
        let call = || unsafe { libc::proc_pidpath(id, path.as_mut_ptr().cast(), room) };
        let length = match counted(call)? {
            0 => return Err(io::Error::from_raw_os_error(libc::ESRCH)),
            length => length,
        };
        path.truncate(length);
        Ok(Some(PathBuf::from(OsStr::from_bytes(&path))))
    }

    /// The folder the process `id` works in.
    fn folder_of(id: i32) -> io::Result<Option<PathBuf>> {
        // SAFETY: an all-zero `proc_vnodepathinfo` is a valid value for the call to overwrite.
        let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
        asked(id, libc::PROC_PIDVNODEPATHINFO, &mut info)?;
        Ok(path_of(&info.pvi_cdir.vip_path))
    }

    /// The files the process `id` holds open.
    fn files_of(id: i32) -> io::Result<Vec<PathBuf>> {
        // SAFETY: with no buffer the call writes nothing and says how many bytes the list takes.
        let call =
            || unsafe { libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        let bytes = counted(call)?;
        // Room for what it opens meanwhile.
        let room = bytes / size_of::<libc::proc_fdinfo>() + 32;
        // SAFETY: an all-zero `proc_fdinfo` is a valid value for the call to overwrite.
        let mut open: Vec<libc::proc_fdinfo> = vec![unsafe { std::mem::zeroed() }; room];
        let size =
            c_int::try_from(room * size_of::<libc::proc_fdinfo>()).map_err(io::Error::other)?;
        let buffer = open.as_mut_ptr().cast();
        // SAFETY: the system writes at most `size` bytes into `open`, which holds that many.
        let call = || unsafe { libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, buffer, size) };
        let written = counted(call)?;
        open.truncate(written / size_of::<libc::proc_fdinfo>());
        let files = open
            .iter()
            .filter(|descriptor| descriptor.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32);
        Ok(files
            .filter_map(|descriptor| file_of(id, descriptor.proc_fd))
            .collect())
    }

    /// The path of the file the process `id` holds open as `descriptor`; `None` once it closed
    /// it.
    fn file_of(id: i32, descriptor: i32) -> Option<PathBuf> {
        // SAFETY: an all-zero `OpenFile` is a valid value for the call to overwrite.
        let mut file: OpenFile = unsafe { std::mem::zeroed() };
        let size = c_int::try_from(size_of::<OpenFile>()).ok()?;
        // SAFETY: the system writes at most `size` bytes into `file`, which holds that many.
        let written = unsafe {
            libc::proc_pidfdinfo(
                id,
                descriptor,
                OPEN_FILE,
                std::ptr::from_mut(&mut file).cast(),
                size,
            )
        };
        (written == size)
            .then(|| path_of(&file.vnode.vip_path))
            .flatten()
    }

    /// The path the system wrote into `path`, up to its first nul.
    fn path_of(path: &[[c_char; 32]; 32]) -> Option<PathBuf> {
        let bytes: Vec<u8> = path
            .iter()
            .flatten()
            .map(|&byte| byte as u8)
            .take_while(|&byte| byte != 0)
            .collect();
        (!bytes.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(&bytes)))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::holds_nothing;
    use std::fs;
    use std::io;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    /// Where the system says what its processes are.
    const PROCESSES: &str = "/proc";

    /// Every process on the computer.
    pub(super) fn processes() -> io::Result<Vec<i32>> {
        let listed = fs::read_dir(PROCESSES)?;
        let names = listed.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
        Ok(names.collect())
    }

    /// What the process `id` was started from, works in and holds open, when it is the
    /// person's; nothing when it went or is someone else's.
    pub(super) fn paths_of(id: i32) -> io::Result<Vec<PathBuf>> {
        let process = Path::new(PROCESSES).join(id.to_string());
        match held(&process) {
            Err(error) if holds_nothing(&error) => Ok(Vec::new()),
            held => held,
        }
    }

    fn held(process: &Path) -> io::Result<Vec<PathBuf>> {
        // SAFETY: `getuid` reads this process's user and can't fail.
        if fs::metadata(process)?.uid() != unsafe { libc::getuid() } {
            return Ok(Vec::new());
        }
        let mut paths = vec![
            fs::read_link(process.join("exe"))?,
            fs::read_link(process.join("cwd"))?,
        ];
        for open in fs::read_dir(process.join("fd"))? {
            // A file closed while it was being read holds nothing.
            match fs::read_link(open?.path()) {
                Ok(path) => paths.push(path),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};

    #[test]
    fn a_file_this_program_holds_open_and_the_folder_it_works_in_are_in_use() {
        let folder = tempfile::tempdir().expect("folder");
        let folder = fs::canonicalize(folder.path()).expect("resolved");
        let held = folder.join("held.jsonl");
        let left = folder.join("left.jsonl");
        fs::write(&left, "").expect("a file");
        let open = File::create(&held).expect("held open");
        let used = under(&folder).expect("the system says");
        assert!(used.contains(&held), "{used:?}");
        assert!(!used.contains(&left), "{used:?}");
        drop(open);
        assert!(!under(&folder).expect("the system says").contains(&held));
        // This program was started from somewhere, and works somewhere.
        let program = fs::canonicalize(std::env::current_exe().expect("this program"));
        let program = program.expect("resolved");
        let beside = program.parent().expect("its folder");
        assert!(under(beside).expect("the system says").contains(&program));
    }

    #[test]
    fn a_process_that_ended_is_not_running() {
        assert!(is_running(std::process::id() as i32));
        let mut ended = std::process::Command::new("true").spawn().expect("started");
        let id = ended.id() as i32;
        ended.wait().expect("ended");
        assert!(!is_running(id));
    }
}
