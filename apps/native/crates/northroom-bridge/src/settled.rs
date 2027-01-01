//! Which version of its package an agent is started at: the newest that has been out for two
//! days. Now and then somebody publishes a package in its maker's name, or one that it needs,
//! and that is mostly found within hours. npm is told the same of all it fetches for an agent
//! (`start::no_project`).
//!
//! It takes npm's list of a package's versions to know, a few megabytes, and a session waits for
//! no update (`ready`). So the bridge asks behind its session, and keeps the version the next
//! ones start at. Until one is kept it is the one the app was made with (`registry::least`).
//! npm itself could choose, given the range: that held up every start of every session by a
//! second and more (npm 11.21, 2026-12-31), since it asks anew for a range each time.

use crate::calendar::iso_time;
use crate::registry::{least, parts, How, Listed};
use crate::start;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const OUT_FOR: Duration = Duration::from_secs(2 * 24 * 60 * 60);
/// How long a version is gone by before npm is asked whether there is a later one.
const ASKED_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Where npm says which versions of a package there are, and when each came out.
const PACKAGES: &str = "https://registry.npmjs.org/";
/// The longest npm's answer may take, in seconds.
const PATIENCE: &str = "60";
/// What follows an agent's id in the name of the file, in the programs' folder, that has the
/// version of its package a session starts.
const KEPT: &str = ".version";

/// The time two days before `now`, as npm reads one: nothing that came out after it is fetched.
pub(crate) fn before(now: SystemTime) -> String {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    iso_time(since.saturating_sub(OUT_FOR).as_millis() as u64)
}

/// `listed` at the version a session starts now. An agent with a program of its own is as listed.
pub(crate) fn started(mut listed: Listed, keeps_in: &Path) -> Listed {
    if let (How::Package(_), Some(least)) = (&listed.how, least(&listed.id)) {
        let kept = fs::read_to_string(file(&listed.id, keeps_in)).unwrap_or_default();
        let kept = later(&kept, least);
        // The registry goes back to an earlier version when a later one is bad.
        let most = later(&listed.version, least);
        let version = if later(kept, most) == most {
            kept
        } else {
            most
        };
        listed.version = version.to_owned();
    }
    listed
}

/// The later of two versions: `other`, where `one` is none.
fn later<'a>(one: &'a str, other: &'a str) -> &'a str {
    if parts(one) > parts(other) {
        one
    } else {
        other
    }
}

fn file(agent: &str, keeps_in: &Path) -> PathBuf {
    start::programs(keeps_in).join(format!("{agent}{KEPT}"))
}

/// Keeps the version of `listed`, as the registry lists it, that the sessions after this start
/// at. It is asked for again once the one kept is a while old.
pub(crate) fn settle(listed: &Listed, keeps_in: &Path) -> Result<(), String> {
    let (How::Package(package), Some(least)) = (&listed.how, least(&listed.id)) else {
        return Ok(());
    };
    let kept = file(&listed.id, keeps_in);
    let has_it = fs::read_to_string(&kept).is_ok_and(|version| version == listed.version);
    if has_it || is_fresh(&kept) {
        return Ok(());
    }
    let asked = kept.with_extension(format!("asked-{}", std::process::id()));
    let address = format!("{PACKAGES}{}", package.replace('/', "%2f"));
    let said = start::fetch(&address, &asked, Some(PATIENCE))
        .and_then(|()| start::read(&asked).ok_or_else(|| "it is not JSON".to_owned()));
    let _ = fs::remove_file(&asked);
    let said = said.map_err(|why| format!("npm did not say what {package} there is: {why}"))?;
    let version = newest(&said, (least, &listed.version), &before(SystemTime::now()));
    let version = version.unwrap_or(least);
    start::put_whole(&kept, version).map_err(|error| error.to_string())
}

fn is_fresh(file: &Path) -> bool {
    let written = fs::metadata(file).and_then(|about| about.modified());
    written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < ASKED_EVERY))
}

/// The newest version in what npm `said` of a package, from `least` to `most`, that came out no
/// later than `before` and that its maker did not take back.
fn newest<'a>(said: &'a Value, (least, most): (&str, &str), before: &str) -> Option<&'a str> {
    let versions = said.get("versions")?.as_object()?;
    let came_out = said.get("time")?;
    let settled = versions.iter().filter(|(version, about)| {
        let at = came_out.get(version).and_then(Value::as_str);
        let taken_back = about.get("deprecated").is_some_and(|why| why != false);
        at.is_some_and(|at| at <= before) && !taken_back
    });
    let within = parts(least)..=parts(most);
    let settled = settled.filter_map(|(version, _)| {
        let numbers = parts(version)?;
        within
            .contains(&Some(numbers))
            .then_some((numbers, version))
    });
    Some(settled.max()?.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grok(version: &str) -> Listed {
        Listed {
            id: "grok-build".to_owned(),
            name: "Grok".to_owned(),
            version: version.to_owned(),
            how: How::Package("@xai-official/grok"),
            arguments: Vec::new(),
        }
    }

    #[test]
    fn a_version_is_started_once_it_has_been_out_for_two_days() {
        let now = UNIX_EPOCH + Duration::from_millis(1_798_761_599_999);
        assert_eq!(before(now), "2026-12-29T23:59:59.999Z");
        let said = json!({
            "versions": { "1.0.9": {}, "1.0.122": {}, "1.0.123": { "deprecated": "Broken." },
                "1.0.124": {}, "1.0.125": {}, "1.1.0-beta.1": {}, "1.1.0": {} },
            "time": { "created": "2026-01-01T00:00:00.000Z",
                "1.0.9": "2026-12-20T00:00:00.000Z", "1.0.121": "2026-12-26T00:00:00.000Z",
                "1.0.122": "2026-12-27T23:20:00.000Z", "1.0.123": "2026-12-28T00:00:00.000Z",
                "1.0.124": "2026-12-29T23:59:59.999Z", "1.0.125": "2026-12-30T00:00:00.000Z",
                "1.1.0-beta.1": "2026-12-28T00:00:00.000Z", "1.1.0": "2026-12-28T00:00:00.000Z" },
        });
        let newest = |least, most| newest(&said, (least, most), &before(now));
        assert_eq!(newest("1.0.9", "1.0.125"), Some("1.0.124"));
        assert_eq!(newest("1.0.9", "1.0.123"), Some("1.0.122"));
        // Not one the registry does not list yet, nor one older than the app was made with.
        assert_eq!(newest("1.0.9", "1.1.0"), Some("1.1.0"));
        assert_eq!(newest("1.0.125", "1.0.130"), None);
        assert_eq!(super::newest(&json!({}), ("1.0.9", "2.0.0"), "2027"), None);
    }

    #[test]
    fn a_session_starts_the_version_kept_and_goes_back_with_the_registry() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        let least = least("grok-build").expect("its own");
        let started = |listed: &str| started(grok(listed), keeps_in).version;
        // Nothing is kept yet: how long the listed one has been out is not known.
        assert_eq!(started("1.0.900"), least);
        fs::create_dir_all(start::programs(keeps_in)).expect("folder");
        fs::write(file("grok-build", keeps_in), "1.0.890").expect("kept");
        assert_eq!(started("1.0.900"), "1.0.890");
        assert_eq!(started("1.0.880"), "1.0.880", "the later one is bad");
        assert_eq!(started("0.0.1"), least);
        // One kept before the app was updated, and one that is none.
        for odd in ["0.0.1", "", "latest"] {
            fs::write(file("grok-build", keeps_in), odd).expect("kept");
            assert_eq!(started("1.0.900"), least, "{odd}");
        }
    }

    #[test]
    fn npm_is_asked_once_in_a_while_and_for_packages_alone() {
        let folder = tempfile::tempdir().expect("folder");
        let keeps_in = folder.path();
        fs::create_dir_all(start::programs(keeps_in)).expect("folder");
        let kept = file("grok-build", keeps_in);
        fs::write(&kept, "1.0.890").expect("kept");
        assert_eq!(settle(&grok("1.0.900"), keeps_in), Ok(()));
        let long_ago = SystemTime::now() - ASKED_EVERY;
        let written = fs::File::options().write(true).open(&kept);
        let written = written.and_then(|file| file.set_modified(long_ago));
        written.expect("made older");
        assert!(!is_fresh(&kept));
        // The one listed is the one kept: there is nothing later to ask for.
        assert_eq!(settle(&grok("1.0.890"), keeps_in), Ok(()));
        let program = Listed {
            id: "opencode".to_owned(),
            ..grok("1.0.900")
        };
        assert_eq!(settle(&program, keeps_in), Ok(()));
        assert_eq!(fs::read_to_string(&kept).expect("kept"), "1.0.890");
    }
}
