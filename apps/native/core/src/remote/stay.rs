//! This computer stays reachable by the devices paired with it while Northroom is closed
//! (ADR-0032), when the person switches that on. The system then starts `northroom-host stay` as
//! the person signs in, and again whenever it ends. That waits while the app is open and serves
//! once it quits (`host::stay`): the system wakes it, so nothing is looked at on a timer.
//!
//! The switch is on while the system has that program's file: it is kept nowhere else. On a Mac
//! it is an agent of `launchd`'s, on Linux a user's unit of `systemd`'s. Windows keeps a line in
//! its registry in place of a file, and starts the program only as the person signs in (`windows`).
//!
//! On Linux the app is one file, an AppImage, whose programs are only there while it runs. The
//! system is told of that file, which starts the program in it (`scripts/linux/AppRun`).
//!
//! A Mac or a Windows computer that is plugged in is also kept from going to sleep for as long,
//! since one that sleeps can't be reached. Its screen sleeps as before.

use crate::remote::host::PROGRAM;
#[cfg(not(windows))]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::keep_awake;
#[cfg(windows)]
use windows::{let_sleep, start, stop};

/// What the system knows the program by.
const LABEL: &str = "com.northroom.host";

/// The file that tells the system of the program, or the place in Windows' registry, and what it is
/// known by there.
struct Told {
    place: PathBuf,
    label: String,
}

/// What a check's is known by. `None` for a folder with no name.
fn check_s_label(support: &Path) -> Option<String> {
    let own = crate::drive::selection::metadata_directory(support, support);
    let name = own.file_name()?.to_string_lossy();
    Some(format!("{LABEL}.check.{name}"))
}

#[cfg(not(windows))]
impl Told {
    /// `None` where the system has no such thing, or the person no home folder. A check's is its
    /// own, in its folder, so that it never touches the person's.
    fn here() -> Option<Self> {
        let folder = if cfg!(target_os = "macos") {
            "Library/LaunchAgents"
        } else if cfg!(target_os = "linux") {
            ".config/systemd/user"
        } else {
            return None;
        };
        let suffix = if cfg!(target_os = "macos") {
            "plist"
        } else {
            "service"
        };
        let support = crate::paths::get().support;
        let (folder, label) = if crate::remote::host::serves_the_person_s_own_folder() {
            let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
            (Path::new(&home).join(folder), LABEL.to_owned())
        } else {
            let label = check_s_label(&support)?;
            (support, label)
        };
        let place = folder.join(format!("{label}.{suffix}"));
        Some(Self { place, label })
    }

    fn is_there(&self) -> bool {
        self.place.exists()
    }

    fn write(&self, command: &[String]) -> std::io::Result<()> {
        if let Some(folder) = self.place.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // A person's own has none; a check's runs with the check's folders.
        let variables = checks_own(std::env::vars_os());
        let text = if cfg!(target_os = "macos") {
            agent(&self.label, command, &variables)
        } else {
            unit(command, &variables)
        };
        std::fs::write(&self.place, text)
    }
}

/// Those of `variables` that a check sets. Another program's may be in no known letters.
#[cfg(not(windows))]
fn checks_own(variables: impl Iterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    let read = variables
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    read.filter(|(name, _)| name.starts_with("NR_")).collect()
}

/// The program's name as this system has it.
fn own_name() -> String {
    format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX)
}

/// What starts `northroom-host` to do what `word` says, as it is found from `beside`, a program of
/// the app's in the same folder; or by the `appimage` that folder is in only while it runs.
fn host_command(
    beside: &Path,
    appimage: Option<PathBuf>,
    word: &str,
) -> Result<Vec<String>, String> {
    let program = appimage
        .clone()
        .unwrap_or_else(|| beside.with_file_name(own_name()));
    if !program.exists() {
        return Err(format!("{} is not there", program.display()));
    }
    let named = appimage.map(|_| PROGRAM.to_owned());
    let command = [program.to_string_lossy().into_owned()].into_iter();
    Ok(command.chain(named).chain([word.to_owned()]).collect())
}

/// The program and the words that start `northroom-host` to do what `word` says, wherever the app
/// is by then: an update takes the place of the app's file.
pub fn host(word: &str) -> Result<Vec<String>, String> {
    let program = std::env::current_exe().map_err(|failed| failed.to_string())?;
    host_command(&program, appimage(), word)
}

/// The AppImage this program runs from.
#[cfg(target_os = "linux")]
fn appimage() -> Option<PathBuf> {
    let (_, file, _) = crate::update::package::running();
    (!file.is_empty()).then(|| file.into())
}

#[cfg(not(target_os = "linux"))]
fn appimage() -> Option<PathBuf> {
    None
}

#[cfg(any(not(windows), test))]
fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;");
    text.replace('<', "&lt;").replace('>', "&gt;")
}

/// The agent as `launchd` reads it (`launchd.plist(5)`). `KeepAlive` starts it again when it ends,
/// as it does each time the app takes its place.
#[cfg(any(not(windows), test))]
fn agent(label: &str, command: &[String], variables: &[(String, String)]) -> String {
    let variables: String = variables
        .iter()
        .map(|(name, value)| {
            let (name, value) = (escaped(name), escaped(value));
            format!("    <key>{name}</key><string>{value}</string>\n")
        })
        .collect();
    let label = escaped(label);
    let word = |word: &String| format!("<string>{}</string>", escaped(word));
    let command: String = command.iter().map(word).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>AssociatedBundleIdentifiers</key><string>com.northroom.app</string>
  <key>ProgramArguments</key><array>{command}</array>
  <key>EnvironmentVariables</key><dict>
{variables}  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// The unit as `systemd` reads it (`systemd.service(5)`), where a `%` and a quote are its own.
#[cfg(any(not(windows), test))]
fn unit(command: &[String], variables: &[(String, String)]) -> String {
    let quoted = |text: &str| {
        let text = text.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{}\"", text.replace('%', "%%"))
    };
    let variables: String = variables
        .iter()
        .map(|(name, value)| format!("Environment={}\n", quoted(&format!("{name}={value}"))))
        .collect();
    let command: Vec<String> = command.iter().map(|word| quoted(word)).collect();
    let command = command.join(" ");
    format!(
        "[Unit]\nDescription=Northroom, reachable while its window is closed\n\n\
         [Service]\nExecStart={command}\nRestart=always\nRestartSec=1\n{variables}\n\
         [Install]\nWantedBy=default.target\n"
    )
}

/// Runs a command of the system's; why not, in its own words, when it fails.
#[cfg(not(windows))]
fn run(program: &str, arguments: &[&str]) -> Result<(), String> {
    let ran = Command::new(program).args(arguments).output();
    let ran = ran.map_err(|failed| format!("{program}: {failed}"))?;
    if ran.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&ran.stderr).trim().to_owned();
    Err(format!("{program} {}: {said}", arguments.join(" ")))
}

/// Whether this computer has a way to stay reachable.
pub fn can() -> bool {
    Told::here().is_some()
}

/// Whether it stays reachable while the app is closed.
pub fn is_on() -> bool {
    Told::here().is_some_and(|told| told.is_there())
}

/// The app opened, and serves this computer's devices itself.
pub fn app_opened() {
    if let Some(told) = Told::here().filter(Told::is_there) {
        rules_changed();
        // One that ended is started again by nothing else. One that is there stays the only one.
        if cfg!(windows) {
            if let Err(why) = start(&told) {
                eprintln!("stay\t{why}");
            }
        }
    }
}

/// Keeps this computer from going to sleep only while its rules let it be reached. The switch stays
/// as it is: it is the person's, and holds again once the rules do.
pub fn rules_changed() {
    if is_on() && crate::rules::allow_links() {
        keep_awake();
    } else {
        let_sleep();
    }
}

/// Switches it off.
pub fn switch_off() {
    if let Some(told) = Told::here() {
        stop(&told);
        let_sleep();
    }
}

/// Switches it on; why not, in words, when the system refused.
pub fn switch_on() -> Result<(), String> {
    let Some(told) = Told::here() else {
        return Ok(());
    };
    // Whatever was there first: it may be of a copy of the app that has gone.
    stop(&told);
    let command = host("stay")?;
    told.write(&command).map_err(|failed| failed.to_string())?;
    if let Err(why) = start(&told) {
        stop(&told);
        return Err(why);
    }
    keep_awake();
    Ok(())
}

#[cfg(target_os = "macos")]
fn session() -> String {
    // SAFETY: always succeeds.
    format!("gui/{}", unsafe { libc::getuid() })
}

#[cfg(target_os = "macos")]
fn start(told: &Told) -> Result<(), String> {
    let file = told.place.to_string_lossy();
    run("/bin/launchctl", &["bootstrap", &session(), &file])
}

#[cfg(target_os = "macos")]
fn stop(told: &Told) {
    if std::fs::remove_file(&told.place).is_ok() {
        let known = format!("{}/{}", session(), told.label);
        if let Err(why) = run("/bin/launchctl", &["bootout", &known]) {
            eprintln!("stay\t{why}");
        }
    }
}

#[cfg(target_os = "linux")]
fn start(told: &Told) -> Result<(), String> {
    let unit = format!("{}.service", told.label);
    run("systemctl", &["--user", "daemon-reload"])?;
    run("systemctl", &["--user", "enable", "--now", &unit])?;
    // So it runs before the person signs in, and after they sign out. Some systems let only an
    // administrator say so: it then runs while they are signed in.
    if let Err(why) = run("loginctl", &["enable-linger"]) {
        eprintln!("stay\t{why}");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn stop(told: &Told) {
    if !told.is_there() {
        return;
    }
    let unit = format!("{}.service", told.label);
    if let Err(why) = run("systemctl", &["--user", "disable", "--now", &unit]) {
        eprintln!("stay\t{why}");
    }
    let _ = std::fs::remove_file(&told.place);
}

/// What keeps this Mac from going to sleep, while something does.
#[cfg(target_os = "macos")]
static AWAKE: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

/// Lets a Mac go to sleep again (`keep_awake`).
#[cfg(target_os = "macos")]
fn let_sleep() {
    use crate::Relock;
    if let Some(mut holds) = AWAKE.relock().take() {
        let _ = holds.kill();
        let _ = holds.wait();
    }
}

/// Keeps a Mac that is plugged in from going to sleep while this program runs: `caffeinate` holds
/// that (`caffeinate(8)`), and ends with this program however that ends.
#[cfg(target_os = "macos")]
pub fn keep_awake() {
    use crate::Relock;
    let mut held = AWAKE.relock();
    if held.is_none() {
        let process = std::process::id().to_string();
        let mut holds = Command::new("/usr/bin/caffeinate");
        match holds.args(["-s", "-w", &process]).spawn() {
            Ok(holds) => *held = Some(holds),
            Err(failed) => eprintln!("stay\tthis Mac may go to sleep: {failed}"),
        }
    }
}

#[cfg(target_os = "linux")]
fn let_sleep() {}

#[cfg(target_os = "linux")]
pub fn keep_awake() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_told_of_a_program_whatever_its_folder_is_called() {
        let program = "/Apps & \"more\"/100%/northroom-host";
        let variables = [("NR_SUPPORT".to_owned(), "/a <b>".to_owned())];
        let command = [program.to_owned(), "stay".to_owned()];
        let agent = agent(LABEL, &command, &variables);
        assert!(agent.contains(
            "<string>/Apps &amp; \"more\"/100%/northroom-host</string><string>stay</string>"
        ));
        assert!(agent.contains("<key>NR_SUPPORT</key><string>/a &lt;b&gt;</string>"));
        let unit = unit(&command, &variables);
        assert!(unit.contains("ExecStart=\"/Apps & \\\"more\\\"/100%%/northroom-host\" \"stay\"\n"));
        assert!(unit.contains("Environment=\"NR_SUPPORT=/a <b>\"\n"));
    }

    /// An AppImage's programs are in a folder that goes with the app, and is another each time.
    #[test]
    fn the_system_is_told_of_the_file_that_is_still_there_once_the_app_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let app = folder.path().join("mount/app/northroom");
        let appimage = folder.path().join("Northroom.AppImage");
        assert!(host_command(&app, None, "stay").is_err(), "none there");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(app.with_file_name(own_name()), "").unwrap();
        let program = app.with_file_name(own_name()).display().to_string();
        assert_eq!(
            host_command(&app, None, "stay").unwrap(),
            [&program, "stay"]
        );
        assert!(host_command(&app, Some(appimage.clone()), "stay").is_err());
        std::fs::write(&appimage, "").unwrap();
        let command = host_command(&app, Some(appimage.clone()), "stay").unwrap();
        let appimage = appimage.display().to_string();
        assert_eq!(command, [&appimage, PROGRAM, "stay"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_variable_in_no_known_letters_stops_nothing() {
        use std::os::unix::ffi::OsStringExt;
        let odd = || OsString::from_vec(vec![b'a', 0xff]);
        let variables = [
            ("OTHER".into(), odd()),
            (odd(), "b".into()),
            ("NR_SUPPORT".into(), "/a".into()),
            ("HOME".into(), "/b".into()),
        ];
        let ours = checks_own(variables.into_iter());
        assert_eq!(ours, [("NR_SUPPORT".to_owned(), "/a".to_owned())]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launchd_can_read_the_agent() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("agent.plist");
        std::fs::write(
            &file,
            agent(LABEL, &["/A & B/northroom-host".to_owned()], &[]),
        )
        .unwrap();
        run("/usr/bin/plutil", &["-lint", file.to_str().unwrap()]).unwrap();
    }
}
