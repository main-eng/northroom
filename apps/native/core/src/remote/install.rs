//! Reaching another computer through SSH (ADR-0019): the command that joins this computer to
//! the host there, and copying the host there when it has none, with what its live pages read.
//!
//! SSH does the signing in, the encryption and the proof of who the other computer is; this
//! module only runs it, with the person's own keys and settings, and never asks them anything:
//! a sign-in that needs a password or a code typed fails, and its words are shown.

use crate::remote::host::{COPY_FOLDER, MISSING, MISSING_STATUS, PROGRAM, VERSION};
use northroom_link::rules::{self, Permit};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The keeper's program, copied beside the host: the host starts each session under one.
const KEEPER: &str = "northroom-keeper";
/// Where the page host's pinned libraries and fonts go in the copies' folder: where a packaged
/// build keeps them beside its programs, and so where the host there looks
/// (`page::host::resources`). A device's live page reads them through the host (`remote::live`).
const RESOURCES: &str = "Resources/SceneHost";
/// The size of a block of a tar archive: each header, and what each file's bytes are padded to.
const TAR_BLOCK: usize = 512;

/// Where a host may be on another computer, the first that is there being run: the one in the
/// app on a Mac, which the app there keeps current, then the copy this computer installs
/// (`host::COPY_FOLDER`), the only place on Linux, where the app is one file with no folder
/// of its own. Each is a fixed place or under the home folder, so no `PATH` is needed: a
/// sign-in that runs one command has only the system's.
const PLACES: &[&str] = &[
    "/Applications/Northroom.app/Contents/MacOS",
    "$HOME/Applications/Northroom.app/Contents/MacOS",
    "$HOME/.local/share/northroom/host",
];

/// How this computer runs SSH.
#[derive(Clone, Debug)]
pub struct Ssh {
    /// `ssh`, or the program a check names in its place (`NR_SSH`), which is given the same
    /// arguments.
    program: OsString,
}

impl Ssh {
    /// The system's `ssh`, or a check's stand-in.
    pub fn of_environment() -> Self {
        let named = std::env::var_os("NR_SSH").filter(|program| !program.is_empty());
        Self {
            program: named.unwrap_or_else(|| OsString::from("ssh")),
        }
    }

    /// A stand-in for `ssh`, for a check.
    pub fn stand_in(program: &Path) -> Self {
        Self {
            program: program.into(),
        }
    }

    /// The command that runs `line` on `target`, with no terminal there and no question asked
    /// here, and that notices within a minute when the other computer has gone quiet.
    pub fn command(&self, _: &Permit, target: &str, line: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=15"])
            .args([
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
            ])
            .arg("--")
            .arg(target)
            .arg(line);
        #[cfg(windows)]
        crate::hide_console(&mut command);
        command
    }

    /// Runs `line` on `target`, feeding it `input`, and returns what it printed. An error is
    /// its last words on its error output.
    pub fn run(&self, target: &str, line: &str, input: &[u8]) -> Result<String, String> {
        let permit = rules::permit().map_err(|closed| closed.to_string())?;
        let mut child = self
            .command(&permit, target, line)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|failed| failed.to_string())?;
        // Fed from a thread of its own: a program that prints before it has read everything
        // would otherwise wait on this one, and this one on it.
        let feeding = child.stdin.take().map(|mut stdin| {
            let input = input.to_vec();
            std::thread::spawn(move || {
                let _ = stdin.write_all(&input);
            })
        });
        let ran = child
            .wait_with_output()
            .map_err(|failed| failed.to_string());
        if let Some(feeding) = feeding {
            let _ = feeding.join();
        }
        let ran = ran?;
        if ran.status.success() {
            return Ok(String::from_utf8_lossy(&ran.stdout).trim().to_owned());
        }
        Err(last_words(&String::from_utf8_lossy(&ran.stderr)))
    }
}

/// The last line of what a program said went wrong, which is the one that says it.
pub fn last_words(said: &str) -> String {
    said.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// `script` as one argument a sign-in's shell hands to `sh` whole, whichever shell that is.
/// The script holds no single quote.
fn for_sh(script: &str) -> String {
    debug_assert!(!script.contains('\''));
    format!("sh -c '{script}'")
}

/// The line that joins a connection to the host on the other computer: the first host found
/// there is run, told which version this computer has; with none it says so and ends with
/// `MISSING_STATUS`.
pub fn connect_line() -> String {
    let places = PLACES
        .iter()
        .map(|place| format!("\"{place}/{PROGRAM}\""))
        .collect::<Vec<_>>()
        .join(" ");
    for_sh(&format!(
        "for p in {places}; do [ -x \"$p\" ] && exec \"$p\" connect --wants {VERSION}; done; \
         echo \"{MISSING}\" >&2; exit {MISSING_STATUS}"
    ))
}

/// What an SSH target is written as for `ssh`: as typed, but for a port after a colon
/// (`user@host:2222`), which `ssh` takes only in its URL form. `None` for what is no target:
/// nothing, more than one word, or an option.
pub fn target_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let typed = typed.strip_prefix("ssh ").map_or(typed, str::trim);
    let plain = !typed.is_empty()
        && !typed.starts_with('-')
        && !typed.chars().any(|c| c.is_whitespace() || c.is_control());
    plain.then_some(())?;
    if typed.starts_with("ssh://") {
        return Some(typed.to_owned());
    }
    let host = typed.rsplit('@').next().unwrap_or(typed);
    // One colon with a number after it is a port; more are an IPv6 address.
    let port = host
        .split_once(':')
        .filter(|(_, port)| !port.contains(':') && port.parse::<u16>().is_ok());
    Some(match port {
        Some(_) => format!("ssh://{typed}"),
        None => typed.to_owned(),
    })
}

/// The name a computer reached at `target` is listed under until the person's own words for
/// it are better known: the host's first label, or the whole of an address in numbers.
pub fn name_of(target: &str) -> String {
    let rest = target.strip_prefix("ssh://").unwrap_or(target);
    let host = rest.rsplit('@').next().unwrap_or(rest);
    let host = match host.split_once(':') {
        Some((name, port)) if !port.contains(':') => name,
        _ => host,
    };
    let numbers = host.parse::<std::net::IpAddr>().is_ok();
    let name = if numbers {
        host
    } else {
        host.split('.').next().unwrap_or(host)
    };
    name.to_owned()
}

/// The folder this program is in, where the host and the keeper are beside the app's.
fn beside() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// What `uname -sm` says here.
fn system_here() -> Result<String, String> {
    let ran = Command::new("uname")
        .arg("-sm")
        .output()
        .map_err(|failed| failed.to_string())?;
    Ok(String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

/// The words that keep what comes on the input in `file` there, and go on only when it is all
/// `length` bytes: a connection cut on the way ends the input as its end does.
fn all_of(file: &str, length: usize) -> String {
    format!("cat > \"{file}\" && test $(wc -c < \"{file}\") -eq {length}")
}

/// The line that takes a program's `length` bytes on its input and puts them at `name` in the
/// copies' folder, in one step once they have all arrived, so a host that runs is never half
/// written.
fn put_line(name: &str, length: usize) -> String {
    let arrived = all_of(&format!("$d/{name}.new"), length);
    for_sh(&format!(
        "d=\"$HOME/{COPY_FOLDER}\" && mkdir -p \"$d\" && {arrived} && \
         chmod 755 \"$d/{name}.new\" && mv -f \"$d/{name}.new\" \"$d/{name}\""
    ))
}

/// The line that takes a tar archive of `length` bytes on its input and unpacks it as `folder`
/// in the copies' folder, in place of what was there only once it has all arrived: `tar` takes
/// an archive cut between two files for a whole one.
fn put_folder_line(folder: &str, length: usize) -> String {
    let arrived = all_of("$d.tar", length);
    for_sh(&format!(
        "d=\"$HOME/{COPY_FOLDER}/{folder}\" && rm -rf \"$d.new\" && mkdir -p \"$d.new\" && \
         {arrived} && tar -xf \"$d.tar\" -C \"$d.new\" && rm -rf \"$d.tar\" \"$d\" && \
         mv \"$d.new\" \"$d\""
    ))
}

/// The files under `folder`, as an archive `tar` takes on any system (POSIX ustar): each file a
/// header block and its bytes, padded to a block, then two empty blocks. A folder is made where
/// a file needs it.
fn archive_of(folder: &Path) -> Result<Vec<u8>, String> {
    let mut archive = Vec::new();
    for (name, path) in files_under(folder, "")? {
        let bytes = std::fs::read(&path)
            .map_err(|failed| format!("{} could not be read: {failed}", path.display()))?;
        let changed = std::fs::metadata(&path)
            .and_then(|stat| stat.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_secs());
        archive.extend(tar_header(&name, bytes.len() as u64, changed)?);
        archive.extend(&bytes);
        archive.resize(archive.len().next_multiple_of(TAR_BLOCK), 0);
    }
    archive.resize(archive.len() + 2 * TAR_BLOCK, 0);
    Ok(archive)
}

/// Every file under `folder`, by name order, each with its path from the archive's top: what
/// `above` names, then its own name.
fn files_under(folder: &Path, above: &str) -> Result<Vec<(String, PathBuf)>, String> {
    let unread =
        |failed: std::io::Error| format!("{} could not be read: {failed}", folder.display());
    let mut entries: Vec<std::fs::DirEntry> = std::fs::read_dir(folder)
        .map_err(unread)?
        .collect::<Result<_, _>>()
        .map_err(unread)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.path();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("{} is not named in text", path.display()))?;
        let named = format!("{above}{name}");
        if path.is_dir() {
            files.extend(files_under(&path, &format!("{named}/"))?);
        } else if path.is_file() {
            files.push((named, path));
        }
    }
    Ok(files)
}

/// A ustar header for the file `name`, `size` bytes long and last changed `changed` seconds
/// after 1970, readable by everyone.
fn tar_header(name: &str, size: u64, changed: u64) -> Result<[u8; TAR_BLOCK], String> {
    let (prefix, rest) =
        split_tar_name(name).ok_or_else(|| format!("{name} is too long a name for an archive"))?;
    let mut header = [0u8; TAR_BLOCK];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, rest.as_bytes());
    put(100, b"0000644\0");
    put(108, b"0000000\0");
    put(116, b"0000000\0");
    put(124, format!("{size:011o}\0").as_bytes());
    put(136, format!("{changed:011o}\0").as_bytes());
    // The sum is taken with its own field as spaces.
    put(148, b"        ");
    put(156, b"0");
    put(257, b"ustar\0");
    put(263, b"00");
    put(345, prefix.as_bytes());
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Ok(header)
}

/// `name` as ustar keeps it: a prefix of at most 155 bytes before a `/`, and the rest of at most
/// 100. `None` when it can't be split so.
fn split_tar_name(name: &str) -> Option<(&str, &str)> {
    if name.len() <= 100 {
        return Some(("", name));
    }
    name.match_indices('/')
        .map(|(at, _)| (&name[..at], &name[at + 1..]))
        .find(|(prefix, rest)| prefix.len() <= 155 && rest.len() <= 100 && !rest.is_empty())
}

/// Copies the page host's libraries and fonts in `resources` to `target`, into the copies'
/// folder beside the host, in place of any copied before.
fn install_resources(ssh: &Ssh, target: &str, resources: &Path) -> Result<(), String> {
    let archive = archive_of(resources)?;
    ssh.run(target, &put_folder_line(RESOURCES, archive.len()), &archive)
        .map(|_| ())
}

/// What `why` starts with when the host could not start for want of a library, before the
/// library's name (`reason`).
pub const NEEDS: &str = "needs:";

/// Why a machine was not reached, from what the program the link ran through `said`: its last
/// line, or, when the system there could not load the host for want of a library, `NEEDS` and
/// that library's name, which the person can act on.
pub fn reason(said: &str) -> String {
    let last = last_words(said);
    let library = last
        .split_once("error while loading shared libraries: ")
        .and_then(|(_, rest)| rest.split(':').next());
    match library {
        Some(library) => format!("{NEEDS}{}", library.trim()),
        None => last,
    }
}

/// The folder, inside the app's own and beside its programs, that holds the hosts for other
/// systems, each in a folder named for what `uname -sm` says there, such as `Linux-x86_64`.
pub const OTHERS: &str = "hosts";

/// Where the host and keeper for a computer that says it runs `there` are, among `places`: a
/// folder of `OTHERS` named for it. This computer's own programs can't run there.
fn for_system(there: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let named = there.replace(' ', "-");
    places
        .iter()
        .map(|place| place.join(OTHERS).join(&named))
        .find(|folder| folder.join(PROGRAM).is_file() && folder.join(KEEPER).is_file())
}

/// Copies Northroom's host and keeper to `target`, into the copies' folder under the home
/// folder there: this computer's own (from `from`, else beside this program) when that
/// computer is of the same system and processor, else the ones kept for its system in
/// `others` (`for_system`). With none for it, the error says which it needs and where they
/// go. A host that runs there is not stopped: the next connection finds the copy newer, and
/// the copy takes its place. The page host's libraries and fonts (`resources`, the same for
/// every system) go beside it; a computer that can't take them still gets its sessions, its
/// live pages without them, and the log says why.
pub fn install_from(
    ssh: &Ssh,
    target: &str,
    from: Option<&Path>,
    others: &[PathBuf],
    resources: &Path,
) -> Result<(), String> {
    let there = last_words(&ssh.run(target, &for_sh("uname -sm"), &[])?);
    let folder = if there == system_here()? {
        from.map(Path::to_path_buf)
            .or_else(beside)
            .ok_or("this program's folder is not known")?
    } else {
        for_system(&there, others).ok_or_else(|| {
            let wanted = others.last().map_or_else(String::new, |place| {
                let folder = place.join(OTHERS).join(there.replace(' ', "-"));
                format!(": put its {PROGRAM} and {KEEPER} in {}", folder.display())
            });
            format!("it runs {there}, and this Northroom has no host for that{wanted}")
        })?
    };
    for name in [KEEPER, PROGRAM] {
        let program = folder.join(name);
        let bytes = std::fs::read(&program)
            .map_err(|failed| format!("{} could not be read: {failed}", program.display()))?;
        ssh.run(target, &put_line(name, bytes.len()), &bytes)?;
    }
    if let Err(failed) = install_resources(ssh, target, resources) {
        eprintln!("ssh\t{target} has no copy of the live pages' libraries and fonts: {failed}");
    }
    Ok(())
}

/// As `install_from`, with the hosts for other systems looked for beside this program and
/// then in the app's own folder.
pub fn install(ssh: &Ssh, target: &str, from: Option<&Path>) -> Result<(), String> {
    let others: Vec<PathBuf> = beside()
        .into_iter()
        .chain([crate::paths::get().support])
        .collect();
    install_from(ssh, target, from, &others, &crate::page::host::resources())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_target_is_one_word_that_is_no_option_and_a_port_takes_ssh_s_url_form() {
        assert_eq!(target_of(" vps ").as_deref(), Some("vps"));
        assert_eq!(target_of("ada@10.0.0.7").as_deref(), Some("ada@10.0.0.7"));
        assert_eq!(
            target_of("ada@10.0.0.7:2222").as_deref(),
            Some("ssh://ada@10.0.0.7:2222")
        );
        assert_eq!(
            target_of("ssh://ada@rohan:2222").as_deref(),
            Some("ssh://ada@rohan:2222")
        );
        // What people copy from a terminal.
        assert_eq!(target_of("ssh ada@rohan").as_deref(), Some("ada@rohan"));
        // An IPv6 address keeps its colons.
        assert_eq!(target_of("ada@fe80::1").as_deref(), Some("ada@fe80::1"));
        assert_eq!(target_of(""), None);
        assert_eq!(target_of("-oProxyCommand=evil"), None);
        assert_eq!(target_of("ada@rohan rm -rf /"), None);
    }

    #[test]
    fn a_computer_is_named_from_its_host_s_first_label_or_its_whole_address() {
        assert_eq!(name_of("vps"), "vps");
        assert_eq!(name_of("ada@rohan.lan"), "rohan");
        assert_eq!(name_of("ssh://ada@rohan.lan:2222"), "rohan");
        assert_eq!(name_of("ada@10.0.0.7"), "10.0.0.7");
        assert_eq!(name_of("ssh://ada@10.0.0.7:2222"), "10.0.0.7");
    }

    #[test]
    fn the_host_for_another_system_is_the_one_kept_in_the_folder_named_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let (bundle, support) = (folder.path().join("bundle"), folder.path().join("support"));
        let places = [bundle, support.clone()];
        assert_eq!(for_system("Linux x86_64", &places), None);
        let kept = support.join(OTHERS).join("Linux-x86_64");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join(PROGRAM), b"host").unwrap();
        // Both programs or neither: a host with no keeper holds no session.
        assert_eq!(for_system("Linux x86_64", &places), None);
        std::fs::write(kept.join(KEEPER), b"keeper").unwrap();
        assert_eq!(for_system("Linux x86_64", &places), Some(kept));
        assert_eq!(for_system("Linux aarch64", &places), None);
    }

    #[test]
    fn a_host_that_could_not_load_names_the_library_it_needs() {
        let said = "/home/ada/.local/share/northroom/host/northroom-host: error while loading \
                    shared libraries: libsqlite3.so.0: cannot open shared object file: No such \
                    file or directory\n";
        assert_eq!(reason(said), "needs:libsqlite3.so.0");
        assert_eq!(
            reason("ssh: connect to host x: refused\n"),
            "ssh: connect to host x: refused"
        );
    }

    #[test]
    fn the_last_line_said_is_the_reason() {
        let said = "Warning: Permanently added 'rohan' to the list of known hosts.\n\
                    ada@rohan: Permission denied (publickey).\n\n";
        assert_eq!(
            last_words(said),
            "ada@rohan: Permission denied (publickey)."
        );
        assert_eq!(last_words(""), "");
    }

    #[test]
    fn the_lines_run_over_ssh_are_one_word_for_any_sign_in_shell() {
        let line = connect_line();
        assert!(line.starts_with("sh -c 'for p in \"/Applications/Northroom.app/"));
        assert!(line.contains(&format!("connect --wants {VERSION}")));
        assert!(line.ends_with("exit 127'"));
        assert_eq!(line.matches('\'').count(), 2);
        assert_eq!(put_line("northroom-host", 9).matches('\'').count(), 2);
    }

    /// A stand-in for `ssh` that runs the line on this computer with `home` as its home
    /// folder, as a sign-in there would. Another program puts it there: Linux starts no file
    /// that is open to be written, and what another test starts meanwhile would hold open what
    /// is written here.
    #[cfg(unix)]
    pub(crate) fn local_ssh(folder: &Path, home: &Path) -> Ssh {
        let program = folder.join("ssh-stand-in");
        // The simulated machine has its own /Applications too. Never run a host
        // installed on the Mac running these tests.
        let script = format!(
            "#!/bin/sh\nfor last; do :; done\n\
             line=$(printf '%s' \"$last\" | sed 's|\"/Applications/|\"$HOME/system/Applications/|g')\n\
             HOME='{}' exec sh -c \"$line\"\n",
            home.display()
        );
        let written = folder.join("ssh-stand-in.sh");
        std::fs::write(&written, script).unwrap();
        let put = Command::new("install")
            .args(["-m", "755"])
            .args([&written, &program])
            .status();
        assert!(put.expect("install runs").success());
        Ssh::stand_in(&program)
    }

    #[cfg(unix)]
    #[test]
    fn the_host_and_its_keeper_are_copied_whole_into_the_home_folder_there() {
        let folder = tempfile::tempdir().unwrap();
        let (home, from) = (folder.path().join("home"), folder.path().join("from"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join(PROGRAM), b"host bytes").unwrap();
        std::fs::write(from.join(KEEPER), b"keeper bytes").unwrap();
        let ssh = local_ssh(folder.path(), &home);
        // With none there, the line says so and ends as the app reads it.
        let missing = ssh.run("far", &connect_line(), &[]).unwrap_err();
        assert_eq!(missing, MISSING);

        install(&ssh, "far", Some(&from)).expect("the same system takes the copy");
        let copies = home.join(COPY_FOLDER);
        assert_eq!(std::fs::read(copies.join(PROGRAM)).unwrap(), b"host bytes");
        assert_eq!(std::fs::read(copies.join(KEEPER)).unwrap(), b"keeper bytes");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(copies.join(PROGRAM))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(!copies.join(format!("{PROGRAM}.new")).exists());
    }

    /// A connection cut on the way ends what is sent early, and half a host took the place of
    /// the one that ran there.
    #[cfg(unix)]
    #[test]
    fn a_copy_cut_on_its_way_leaves_what_was_there() {
        let folder = tempfile::tempdir().unwrap();
        let copies = folder.path().join(COPY_FOLDER);
        std::fs::create_dir_all(copies.join(RESOURCES)).unwrap();
        std::fs::write(copies.join(PROGRAM), b"the host before").unwrap();
        std::fs::write(copies.join(RESOURCES).join("before.js"), b"before").unwrap();
        let ssh = local_ssh(folder.path(), folder.path());

        let whole = b"the host after";
        let line = put_line(PROGRAM, whole.len());
        assert!(ssh.run("far", &line, &whole[..5]).is_err());
        let there = || std::fs::read(copies.join(PROGRAM)).unwrap();
        assert_eq!(there(), b"the host before");
        ssh.run("far", &line, whole).unwrap();
        assert_eq!(there(), whole);

        // Cut where one file ends and the next begins, which `tar` takes for the end.
        let from = folder.path().join("from");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a.js"), b"a").unwrap();
        std::fs::write(from.join("b.js"), b"b").unwrap();
        let archive = archive_of(&from).unwrap();
        let line = put_folder_line(RESOURCES, archive.len());
        assert!(ssh.run("far", &line, &archive[..2 * TAR_BLOCK]).is_err());
        assert!(copies.join(RESOURCES).join("before.js").exists());
        ssh.run("far", &line, &archive).unwrap();
        assert!(copies.join(RESOURCES).join("b.js").exists());
        assert!(!copies.join(format!("{RESOURCES}.tar")).exists());
    }

    /// A device's live page reads the pinned libraries and fonts through the host it reaches.
    /// The host copied to another computer had none beside it, so those pages went without.
    #[cfg(unix)]
    #[test]
    fn the_live_pages_libraries_and_fonts_go_beside_the_host_where_it_looks_for_them() {
        let folder = tempfile::tempdir().unwrap();
        let (home, from) = (folder.path().join("home"), folder.path().join("from"));
        let resources = folder.path().join("SceneHost");
        let long = format!("vendor/{}/{}.js", "a".repeat(70), "b".repeat(60));
        for file in [
            "vendor/three-0.186.0/three.module.js",
            "fonts/Inter-latin.woff2",
            &long,
        ] {
            let path = resources.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, file.as_bytes()).unwrap();
        }
        let font: Vec<u8> = (0..=255).cycle().take(3 * TAR_BLOCK + 7).collect();
        std::fs::write(resources.join("fonts/Inter-latin.woff2"), &font).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join(PROGRAM), b"host bytes").unwrap();
        std::fs::write(from.join(KEEPER), b"keeper bytes").unwrap();
        let ssh = local_ssh(folder.path(), &home);

        install_from(&ssh, "far", Some(&from), &[], &resources).unwrap();
        let copies = home.join(COPY_FOLDER);
        let copied = copies.join(RESOURCES);
        assert_eq!(
            crate::page::host::resources_beside(&copies),
            Some(copied.canonicalize().unwrap()),
            "the host there finds them"
        );
        let read = |file: &str| std::fs::read(copied.join(file)).unwrap();
        assert_eq!(
            read("vendor/three-0.186.0/three.module.js"),
            b"vendor/three-0.186.0/three.module.js"
        );
        assert_eq!(read("fonts/Inter-latin.woff2"), font);
        assert_eq!(read(&long), long.as_bytes());

        // The next copy takes the place of the one before, whole.
        std::fs::remove_file(resources.join("fonts/Inter-latin.woff2")).unwrap();
        std::fs::write(resources.join("vendor/gsap.min.js"), b"gsap").unwrap();
        install_from(&ssh, "far", Some(&from), &[], &resources).unwrap();
        assert!(!copied.join("fonts/Inter-latin.woff2").exists());
        assert_eq!(read("vendor/gsap.min.js"), b"gsap");
        assert!(!copies.join(format!("{RESOURCES}.new")).exists());
    }

    /// Every library and font the app keeps for live pages has a name an archive can hold, so
    /// none is left behind when they are copied to another computer.
    #[test]
    fn every_file_the_app_keeps_for_live_pages_goes_into_an_archive() {
        let archive = archive_of(&crate::page::host::resources()).expect("an archive");
        assert_eq!(archive.len() % TAR_BLOCK, 0);
        assert!(archive.len() > 2 * TAR_BLOCK);
    }

    #[test]
    fn a_name_too_long_for_one_field_is_split_at_a_folder() {
        assert_eq!(split_tar_name("fonts/a.woff2"), Some(("", "fonts/a.woff2")));
        let long = format!("{}/{}", "a".repeat(120), "b".repeat(90));
        assert_eq!(split_tar_name(&long), Some((&long[..120], &long[121..])));
        assert_eq!(split_tar_name(&"c".repeat(101)), None);
    }
}
