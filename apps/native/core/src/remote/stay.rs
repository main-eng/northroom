//! This computer stays reachable by the devices paired with it while Northroom is closed
//! (ADR-0032), when the person switches that on. The system then starts `northroom-host stay` as
//! the person signs in, and again whenever it ends. That waits while the app is open and serves
//! once it quits (`host::stay`): the system wakes it, so nothing is looked at on a timer.
//!
//! The switch is on while the system has that program's file: it is kept nowhere else. On a Mac
//! it is an agent of `launchd`'s, elsewhere a user's unit of `systemd`'s.
//!
//! A Mac that is plugged in is also kept from going to sleep for as long, since one that sleeps
//! can't be reached. Its screen sleeps as before.

use crate::remote::host::PROGRAM;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What the system knows the program by.
const LABEL: &str = "com.northroom.host";

/// The file that tells the system of the program, and what it is known by there.
struct Told {
    file: PathBuf,
    label: String,
}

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
            let own = crate::drive::selection::metadata_directory(&support, &support);
            let name = own.file_name()?.to_string_lossy().into_owned();
            (support.clone(), format!("{LABEL}.check.{name}"))
        };
        let file = folder.join(format!("{label}.{suffix}"));
        Some(Self { file, label })
    }

    fn write(&self, program: &Path) -> std::io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let named = std::env::vars().filter(|(name, _)| name.starts_with("NR_"));
        // A person's own has none; a check's runs with the check's folders.
        let variables: Vec<(String, String)> = named.collect();
        let program = program.to_string_lossy();
        let text = if cfg!(target_os = "macos") {
            agent(&self.label, &program, &variables)
        } else {
            unit(&program, &variables)
        };
        std::fs::write(&self.file, text)
    }
}

fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;");
    text.replace('<', "&lt;").replace('>', "&gt;")
}

/// The agent as `launchd` reads it (`launchd.plist(5)`). `KeepAlive` starts it again when it ends,
/// as it does each time the app takes its place.
fn agent(label: &str, program: &str, variables: &[(String, String)]) -> String {
    let variables: String = variables
        .iter()
        .map(|(name, value)| {
            let (name, value) = (escaped(name), escaped(value));
            format!("    <key>{name}</key><string>{value}</string>\n")
        })
        .collect();
    let (label, program) = (escaped(label), escaped(program));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>AssociatedBundleIdentifiers</key><string>com.northroom.app</string>
  <key>ProgramArguments</key><array><string>{program}</string><string>stay</string></array>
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
fn unit(program: &str, variables: &[(String, String)]) -> String {
    let quoted = |text: &str| {
        let text = text.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{}\"", text.replace('%', "%%"))
    };
    let variables: String = variables
        .iter()
        .map(|(name, value)| format!("Environment={}\n", quoted(&format!("{name}={value}"))))
        .collect();
    let program = quoted(program);
    format!(
        "[Unit]\nDescription=Northroom, reachable while its window is closed\n\n\
         [Service]\nExecStart={program} stay\nRestart=always\nRestartSec=1\n{variables}\n\
         [Install]\nWantedBy=default.target\n"
    )
}

/// Runs a command of the system's; why not, in its own words, when it fails.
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
    Told::here().is_some_and(|told| told.file.exists())
}

/// Switches it on or off; why not, in words, when the system refused.
pub fn switch(on: bool) -> Result<(), String> {
    let Some(told) = Told::here() else {
        return Ok(());
    };
    // Whatever was there first: it may be of a copy of the app that has gone.
    stop(&told);
    if !on {
        awake(false);
        return Ok(());
    }
    let program = std::env::current_exe().map_err(|failed| failed.to_string())?;
    let program = program.with_file_name(PROGRAM);
    if !program.exists() {
        return Err(format!("{} is not there", program.display()));
    }
    told.write(&program).map_err(|failed| failed.to_string())?;
    if let Err(why) = start(&told) {
        stop(&told);
        return Err(why);
    }
    awake(true);
    Ok(())
}

#[cfg(target_os = "macos")]
fn session() -> String {
    // SAFETY: always succeeds.
    format!("gui/{}", unsafe { libc::getuid() })
}

#[cfg(target_os = "macos")]
fn start(told: &Told) -> Result<(), String> {
    let file = told.file.to_string_lossy();
    run("/bin/launchctl", &["bootstrap", &session(), &file])
}

#[cfg(target_os = "macos")]
fn stop(told: &Told) {
    if std::fs::remove_file(&told.file).is_ok() {
        let known = format!("{}/{}", session(), told.label);
        if let Err(why) = run("/bin/launchctl", &["bootout", &known]) {
            eprintln!("stay\t{why}");
        }
    }
}

#[cfg(not(target_os = "macos"))]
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

#[cfg(not(target_os = "macos"))]
fn stop(told: &Told) {
    if !told.file.exists() {
        return;
    }
    let unit = format!("{}.service", told.label);
    if let Err(why) = run("systemctl", &["--user", "disable", "--now", &unit]) {
        eprintln!("stay\t{why}");
    }
    let _ = std::fs::remove_file(&told.file);
}

/// Keeps a Mac that is plugged in from going to sleep while this program runs, or lets it again:
/// `caffeinate` holds that (`caffeinate(8)`), and ends with this program however that ends.
#[cfg(target_os = "macos")]
pub fn awake(on: bool) {
    use crate::Relock;
    static HELD: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    let mut held = HELD.relock();
    if let Some(mut holds) = held.take_if(|_| !on) {
        let _ = holds.kill();
        let _ = holds.wait();
    }
    if on && held.is_none() {
        let process = std::process::id().to_string();
        let mut holds = Command::new("/usr/bin/caffeinate");
        match holds.args(["-s", "-w", &process]).spawn() {
            Ok(holds) => *held = Some(holds),
            Err(failed) => eprintln!("stay\tthis Mac may go to sleep: {failed}"),
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn awake(_on: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_told_of_a_program_whatever_its_folder_is_called() {
        let program = "/Apps & \"more\"/100%/northroom-host";
        let variables = [("NR_SUPPORT".to_owned(), "/a <b>".to_owned())];
        let agent = agent(LABEL, program, &variables);
        assert!(agent.contains("<string>/Apps &amp; \"more\"/100%/northroom-host</string>"));
        assert!(agent.contains("<key>NR_SUPPORT</key><string>/a &lt;b&gt;</string>"));
        let unit = unit(program, &variables);
        assert!(unit.contains("ExecStart=\"/Apps & \\\"more\\\"/100%%/northroom-host\" stay\n"));
        assert!(unit.contains("Environment=\"NR_SUPPORT=/a <b>\"\n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launchd_can_read_the_agent() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("agent.plist");
        std::fs::write(&file, agent(LABEL, "/A & B/northroom-host", &[])).unwrap();
        run("/usr/bin/plutil", &["-lint", file.to_str().unwrap()]).unwrap();
    }
}
