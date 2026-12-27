//! Staying reachable on Windows. The programs Windows starts as the person signs in are named in
//! their part of its registry. It starts none again that ended, so `northroom-host stay` sees to
//! that itself, and the app starts it too as it opens (`app_opened`).

use super::{host, Told, LABEL};
use crate::Relock;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{HANDLE, WIN32_ERROR};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
    PowerSettingRegisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY,
    RRF_RT_REG_BINARY,
};
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, POWER_REQUEST_CONTEXT_VERSION,
};
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

/// Where Windows keeps what it starts as the person signs in.
const STARTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where it keeps which of those the person switched off in its own settings.
const ALLOWED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Where a check's is kept, which Windows never starts.
const CHECKS: &str = r"Software\Northroom\Checks";

impl Told {
    pub(super) fn here() -> Option<Self> {
        let support = crate::paths::get().support;
        let (folder, label) = if crate::remote::host::serves_the_person_s_own_folder() {
            // The name Windows lists it by in its settings.
            (STARTED, "Northroom".to_owned())
        } else {
            (CHECKS, super::check_s_label(&support)?)
        };
        Some(Self {
            place: PathBuf::from(folder),
            label,
        })
    }

    /// Where it is, and its name there.
    fn named(&self) -> [HSTRING; 2] {
        [self.place.as_os_str().into(), self.label.as_str().into()]
    }

    pub(super) fn is_there(&self) -> bool {
        let [place, label] = self.named();
        // SAFETY: only asks whether the value is there, and is given nowhere to put it.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &place,
                &label,
                RRF_RT_ANY,
                None,
                None,
                None,
            )
        };
        found.is_ok() && !self.is_switched_off()
    }

    /// Whether the person switched it off in Windows's own settings, which leaves it where it is:
    /// the first byte of what is kept there is odd then.
    fn is_switched_off(&self) -> bool {
        let mut kept = [0u8; 12];
        let mut size = kept.len() as u32;
        let label: HSTRING = self.label.as_str().into();
        // SAFETY: writes at most `size` bytes into `kept`, which holds that many.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(ALLOWED),
                &label,
                RRF_RT_REG_BINARY,
                None,
                Some(kept.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        read.is_ok() && kept[0] & 1 == 1
    }

    pub(super) fn write(&self, command: &[String]) -> std::io::Result<()> {
        let [place, label] = self.named();
        let line = HSTRING::from(line(command));
        let bytes = (line.len() + 1) * size_of::<u16>();
        // SAFETY: reads the line and the nought after it, which is all of `bytes`.
        let kept = unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(ALLOWED), &label);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &place,
                &label,
                REG_SZ.0,
                Some(line.as_ptr().cast()),
                u32::try_from(bytes).unwrap_or_default(),
            )
        };
        refused(kept)
    }
}

fn refused(said: WIN32_ERROR) -> std::io::Result<()> {
    if said.is_ok() {
        return Ok(());
    }
    Err(std::io::Error::from_raw_os_error(said.0.cast_signed()))
}

/// `command` as the line Windows starts it by. No path holds a quote.
fn line(command: &[String]) -> String {
    let quoted = command.iter().map(|word| format!("\"{word}\""));
    quoted.collect::<Vec<_>>().join(" ")
}

pub(super) fn start(_: &Told) -> Result<(), String> {
    let logs = crate::paths::get().logs;
    let started = crate::remote::host::start_apart(&host("stay")?, &logs);
    started.map(|_| ()).map_err(|failed| failed.to_string())
}

pub(super) fn stop(told: &Told) {
    let [place, label] = told.named();
    // SAFETY: only takes the value of this name away.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &place, &label) };
    if !crate::remote::host::stop_staying(&crate::paths::get().support) {
        eprintln!("stay\t{LABEL} did not stop");
    }
}

/// What keeps this computer from going to sleep, from when it was first asked for.
struct Awake {
    request: HANDLE,
    /// It is wanted still.
    wanted: bool,
    plugged_in: bool,
}

// SAFETY: the request is the process's, for any of its threads to use.
unsafe impl Send for Awake {}

static AWAKE: Mutex<Option<Awake>> = Mutex::new(None);

impl Awake {
    fn hold(&self) {
        // SAFETY: sets or clears what this process asks for by a request it holds.
        let held = unsafe {
            match self.wanted && self.plugged_in {
                true => PowerSetRequest(self.request, PowerRequestSystemRequired),
                false => PowerClearRequest(self.request, PowerRequestSystemRequired),
            }
        };
        // Clearing what was not set fails, and changes nothing.
        if let (Err(why), true) = (held, self.wanted && self.plugged_in) {
            eprintln!("stay\tthis computer may go to sleep: {why}");
        }
    }
}

/// Windows says what the computer runs on, now and whenever that changes.
unsafe extern "system" fn power_changed(
    _: *const std::ffi::c_void,
    _: u32,
    setting: *const std::ffi::c_void,
) -> u32 {
    /// `SYSTEM_POWER_CONDITION`'s `PoAc`: from the wall.
    const FROM_THE_WALL: u8 = 0;
    // SAFETY: Windows gives the setting that was registered for, which is alive for this call. Its
    // value is a number whose first byte is all of it.
    let runs_on = unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() };
    if let (Some(runs_on), Some(awake)) = (runs_on, AWAKE.relock().as_mut()) {
        awake.plugged_in = runs_on.Data[0] == FROM_THE_WALL;
        awake.hold();
    }
    0
}

/// Keeps a computer that is plugged in from going to sleep while this program runs.
pub fn keep_awake() {
    if let Some(awake) = AWAKE.relock().as_mut() {
        awake.wanted = true;
        return awake.hold();
    }
    let kept = requested().and_then(|request| {
        *AWAKE.relock() = Some(Awake {
            request,
            wanted: true,
            plugged_in: false,
        });
        // With the lock let go: Windows says what it runs on before this returns.
        follow_power()
    });
    if let Err(why) = kept {
        eprintln!("stay\tthis computer may go to sleep: {why}");
    }
}

/// Lets it go to sleep again.
pub(super) fn let_sleep() {
    if let Some(awake) = AWAKE.relock().as_mut() {
        awake.wanted = false;
        awake.hold();
    }
}

/// Has Windows say what the computer runs on (`power_changed`), for as long as this program runs.
fn follow_power() -> windows::core::Result<()> {
    let asks = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(power_changed),
        Context: std::ptr::null_mut(),
    };
    let mut registered = std::ptr::null_mut();
    // SAFETY: what is asked with is read before this returns, and the function it names is there
    // for as long as the program.
    unsafe {
        PowerSettingRegisterNotification(
            &GUID_ACDC_POWER_SOURCE,
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw const asks).cast_mut().cast()),
            &raw mut registered,
        )
    }
    .ok()
}

/// Asks nothing yet. It says why, which `powercfg /requests` lists.
fn requested() -> windows::core::Result<HANDLE> {
    let mut why = HSTRING::from("Northroom stays reachable").to_vec();
    why.push(0);
    let context = REASON_CONTEXT {
        Version: POWER_REQUEST_CONTEXT_VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: PWSTR(why.as_mut_ptr()),
        },
    };
    // SAFETY: the reason outlives the call, which copies it.
    unsafe { PowerCreateRequest(&raw const context) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_is_told_what_to_start_and_no_longer() {
        let told = Told {
            place: PathBuf::from(CHECKS),
            label: format!("test-{}", std::process::id()),
        };
        assert!(!told.is_there());
        let command = [r"C:\A & B\northroom-host.exe".to_owned(), "stay".to_owned()];
        told.write(&command).expect("kept");
        assert!(told.is_there());
        assert_eq!(line(&command), r#""C:\A & B\northroom-host.exe" "stay""#);
        let [place, label] = told.named();
        // SAFETY: only takes the test's own value away.
        let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &place, &label) };
        assert!(gone.is_ok() && !told.is_there());
    }

    #[test]
    fn a_computer_is_kept_awake_while_that_is_wanted() {
        keep_awake();
        let wanted = || AWAKE.relock().as_ref().map(|awake| awake.wanted);
        assert_eq!(wanted(), Some(true));
        let_sleep();
        assert_eq!(wanted(), Some(false));
        keep_awake();
        assert_eq!(wanted(), Some(true));
        let_sleep();
    }
}
