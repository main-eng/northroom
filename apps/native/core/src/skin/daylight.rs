//! The light outside where the person is, for a theme that follows the day (ADR-0027): how high
//! the sun stands decides whether the light or the dark theme shows, and lets a theme's picture
//! of the day pass into that of the night as the sun goes down.
//!
//! Where the person is comes from the computer's time zone, whose largest city the system's own
//! table places (`zone.tab`), or one kept here for Windows, which has none: near enough for a
//! sunset, with nothing asked and nothing sent.

#[cfg(not(windows))]
use std::path::Path;

/// The sun's height in degrees where the day's light is whole, and where the night's is. Halfway
/// between them, at 0.8 below nothing, it sets: its upper edge is on the horizon, as the air
/// bends it.
const DAY_FROM: f64 = 5.2;
const NIGHT_FROM: f64 = -6.8;

/// A place on the earth, in degrees north and east.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub north: f64,
    pub east: f64,
}

/// What the sky gives a theme at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    /// How much of the night there is: 0 by day, 1 by night, between them while the sun is low.
    pub night: f32,
    /// How warm a low sun makes it, 0 to 1.
    pub warm: f32,
}

impl Light {
    /// The light of a sun `height` degrees over the horizon.
    fn of(height: f64) -> Self {
        let down = ((DAY_FROM - height) / (DAY_FROM - NIGHT_FROM)).clamp(0.0, 1.0);
        let night = down * down * (3.0 - 2.0 * down);
        Self::by(night as f32)
    }

    /// The light where `night` of it is the night's.
    pub fn by(night: f32) -> Self {
        let night = night.clamp(0.0, 1.0);
        Self {
            night,
            warm: 4.0 * night * (1.0 - night),
        }
    }

    pub fn at(seconds: f64, place: Place) -> Self {
        Self::of(sun_height(seconds, place))
    }

    /// Whether the sun is down.
    pub fn is_dark(self) -> bool {
        self.night >= 0.5
    }
}

/// Farther north or south than this the sun may stay up, or down, for days. The day there is that
/// of this far, whose every day still has a whole light and a whole dark.
const FARTHEST: f64 = 59.5;

/// How high the sun stands over `place`, in degrees, `seconds` after 1970: the Astronomical
/// Almanac's low-precision formula, right to a few hundredths of a degree this century.
fn sun_height(seconds: f64, place: Place) -> f64 {
    /// From 1970 to noon on the first of January 2000, in days.
    const TO_2000: f64 = 10_957.5;
    let days = seconds / 86_400.0 - TO_2000;
    let anomaly = (357.529 + 0.985_600_28 * days).to_radians();
    let mean = 280.459 + 0.985_647_36 * days;
    let along = (mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_36 * days).to_radians();
    let ascension = (tilt.cos() * along.sin()).atan2(along.cos());
    let declination = (tilt.sin() * along.sin()).asin();
    let turned = (18.697_374_558 + 24.065_709_824_419_08 * days) * 15.0 + place.east;
    let hour = turned.to_radians() - ascension;
    let north = place.north.clamp(-FARTHEST, FARTHEST).to_radians();
    let height = north.sin() * declination.sin() + north.cos() * declination.cos() * hour.cos();
    height.asin().to_degrees()
}

/// The light where the person is, `seconds` after 1970.
pub fn here(seconds: f64) -> Light {
    Light::at(seconds, place(seconds as i64))
}

/// The light in a check's day, `share` of the way through it from midnight: that of an equinox,
/// halfway round the world from every date line, so each day of a check is the same.
pub fn in_a_check(share: f64) -> Light {
    /// Midnight before the equinox of March 2026.
    const EQUINOX: f64 = 1_773_964_800.0;
    let place = Place {
        north: 0.0,
        east: 0.0,
    };
    Light::at(EQUINOX + share * 86_400.0, place)
}

/// How many seconds the person's clock is ahead of UTC.
fn ahead(seconds: i64) -> f64 {
    crate::list::local(seconds).map_or(0.0, |local| {
        let days = crate::calendar::days_from_civil(
            i64::from(local.year),
            local.month as i64 + 1,
            i64::from(local.day),
        );
        let clock = days * 86_400
            + i64::from(local.hour) * 3600
            + i64::from(local.minute) * 60
            + i64::from(local.second);
        (clock - seconds) as f64
    })
}

/// Where the person is, by their time zone, or by their clock in one that no table places.
fn place(seconds: i64) -> Place {
    zone_s_place().unwrap_or_else(|| {
        let year = crate::list::local(seconds).map_or(1970, |local| i64::from(local.year));
        let begins = |month| crate::calendar::days_from_civil(year, month, 1) * 86_400;
        by_the_clock(ahead(begins(1)), ahead(begins(7)))
    })
}

/// Where a person is whose clock is so many seconds ahead of UTC in `january` and in `july`:
/// how far east is what it says without summer time, which the half of the earth has whose summer
/// it is, and most people live about as far from the equator as this.
fn by_the_clock(january: f64, july: f64) -> Place {
    const FROM_THE_EQUATOR: f64 = 35.0;
    let south = january > july;
    Place {
        north: if south {
            -FROM_THE_EQUATOR
        } else {
            FROM_THE_EQUATOR
        },
        east: (january.min(july) / 240.0).clamp(-180.0, 180.0),
    }
}

/// Windows' names of the time zones, and where each is.
#[cfg(any(windows, test))]
const WINDOWS: &str = include_str!("daylight/windows.tab");

/// The time zone's place, by the name Windows has for it in every language.
#[cfg(windows)]
fn zone_s_place() -> Option<Place> {
    use windows::Win32::System::Time::{
        GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION,
    };
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: the call fills the structure it is given.
    unsafe { GetDynamicTimeZoneInformation(&mut zone) };
    let name = &zone.TimeZoneKeyName;
    let ends = name.iter().position(|unit| *unit == 0);
    let name = String::from_utf16_lossy(&name[..ends.unwrap_or(name.len())]);
    placed(WINDOWS, &name)
}

#[cfg(not(windows))]
const ZONES: &str = "/usr/share/zoneinfo";

/// The time zone's place, by the name in the system's own link to its rules, or else by the rules
/// themselves: some systems keep a copy of them and no link, or link to an old name of the zone.
#[cfg(not(windows))]
fn zone_s_place() -> Option<Place> {
    const CLOCK: &str = "/etc/localtime";
    let zones = Path::new(ZONES);
    let named = std::fs::read_link(CLOCK).ok();
    let named = named.and_then(|link| named_by(&link));
    ["zone.tab", "zone1970.tab"].iter().find_map(|table| {
        let table = std::fs::read_to_string(zones.join(table)).ok()?;
        let placed_by_name = named.as_ref().and_then(|zone| placed(&table, zone));
        placed_by_name.or_else(|| placed(&table, ruled_by(&table, zones, Path::new(CLOCK))?))
    })
}

/// The zone of `table` whose rules, in the folder `zones`, are those in the file `clock`.
#[cfg(not(windows))]
fn ruled_by<'a>(table: &'a str, zones: &Path, clock: &Path) -> Option<&'a str> {
    let rules = std::fs::read(clock).ok()?;
    zones_of(table).map(|(zone, _)| zone).find(|zone| {
        let file = zones.join(zone);
        let long = std::fs::metadata(&file).map_or(0, |found| found.len());
        long == rules.len() as u64 && std::fs::read(file).is_ok_and(|its| its == rules)
    })
}

/// The time zone's name, `America/Chicago`, that `link` leads to.
#[cfg(not(windows))]
fn named_by(link: &Path) -> Option<String> {
    let link = link.to_str()?;
    Some(link.split_once("/zoneinfo/")?.1.to_owned())
}

/// Where `table`, the system's list of time zones, puts `zone`.
fn placed(table: &str, zone: &str) -> Option<Place> {
    let mut zones = zones_of(table);
    degrees(zones.find(|(name, _)| *name == zone)?.1)
}

/// The time zones of `table`, each with where it is as written there.
fn zones_of(table: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = table.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(|line| {
        let mut fields = line.split('\t');
        let at = fields.nth(1)?;
        Some((fields.next()?, at))
    })
}

/// `+415100-0873900`, degrees, minutes and perhaps seconds north and then east, as degrees.
fn degrees(at: &str) -> Option<Place> {
    let split = at[1..].find(['+', '-'])? + 1;
    let of = |text: &str, whole: usize| {
        let (sign, digits) = text.split_at_checked(1)?;
        let part = |from: usize, to: usize| match digits.get(from..to) {
            Some(part) => part.parse::<f64>().ok(),
            None => Some(0.0),
        };
        let value =
            part(0, whole)? + part(whole, whole + 2)? / 60.0 + part(whole + 2, whole + 4)? / 3600.0;
        Some(if sign == "-" { -value } else { value })
    };
    Some(Place {
        north: of(&at[..split], 2)?,
        east: of(&at[split..], 3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHICAGO: Place = Place {
        north: 41.85,
        east: -87.65,
    };

    /// Seconds after 1970 of a moment in UTC.
    fn at(year: i64, month: i64, day: i64, hour: f64) -> f64 {
        crate::calendar::days_from_civil(year, month, day) as f64 * 86_400.0 + hour * 3600.0
    }

    /// The first minute after `from` the sun is down, or up again.
    fn turns(from: f64, place: Place) -> f64 {
        let was = Light::at(from, place).is_dark();
        (0..1440)
            .map(|minute| from + f64::from(minute) * 60.0)
            .find(|at| Light::at(*at, place).is_dark() != was)
            .expect("a day has both")
    }

    #[test]
    fn the_sun_sets_when_the_almanac_says() {
        // Sunset and the next sunrise in Chicago on 23 December 2026: 16:24 and 7:16 CST.
        let noon = at(2026, 12, 23, 18.0);
        let sunset = turns(noon, CHICAGO);
        assert!((sunset - at(2026, 12, 23, 22.4)).abs() < 180.0, "{sunset}");
        let sunrise = turns(sunset, CHICAGO);
        assert!((sunrise - at(2026, 12, 24, 13.267)).abs() < 180.0);
        // And in Sydney on midsummer's day: 20:05 there, 9:05 UTC.
        let sydney = Place {
            north: -33.867,
            east: 151.217,
        };
        let sunset = turns(at(2026, 12, 21, 2.0), sydney);
        assert!((sunset - at(2026, 12, 21, 9.09)).abs() < 180.0);
    }

    #[test]
    fn the_light_goes_smoothly_from_day_to_night_and_is_warm_between() {
        let noon = at(2026, 12, 23, 18.0);
        let mut last = Light::at(noon, CHICAGO);
        assert_eq!((last.night, last.warm), (0.0, 0.0));
        let mut fading = 0;
        for minute in 1..=420 {
            let now = Light::at(noon + f64::from(minute) * 60.0, CHICAGO);
            assert!(now.night >= last.night, "it never turns back");
            assert!(now.night - last.night < 0.03, "no step shows");
            fading += i32::from(now.night > 0.0 && now.night < 1.0);
            last = now;
        }
        assert_eq!((last.night, last.warm), (1.0, 0.0));
        assert!((60..120).contains(&fading), "{fading} minutes");
        assert!(Light::by(0.5).warm > 0.99);
    }

    #[test]
    fn far_north_every_day_still_has_a_light_and_a_dark() {
        let north = Place {
            north: 69.65,
            east: 18.95,
        };
        for month in [6, 12] {
            let nights: Vec<f32> = (0..96)
                .map(|quarter| at(2026, month, 21, f64::from(quarter) / 4.0))
                .map(|at| Light::at(at, north).night)
                .collect();
            assert!(nights.contains(&0.0) && nights.contains(&1.0), "{nights:?}");
        }
    }

    #[test]
    fn a_time_zone_is_placed_by_the_system_s_table() {
        let table = "# a comment\nAU\t-3352+15113\tAustralia/Sydney\tmost\n\
                     US\t+415100-0873900\tAmerica/Chicago\tCentral\n";
        let chicago = placed(table, "America/Chicago").expect("Chicago");
        assert!((chicago.north - 41.85).abs() < 0.001 && (chicago.east + 87.65).abs() < 0.001);
        let sydney = placed(table, "Australia/Sydney").expect("Sydney");
        assert!((sydney.north + 33.867).abs() < 0.001 && (sydney.east - 151.217).abs() < 0.001);
        assert_eq!(placed(table, "Mars/Olympus"), None);
        assert_eq!(placed("X\tnonsense\tMars/Olympus", "Mars/Olympus"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_zone_s_name_comes_from_the_system_s_link() {
        let link = Path::new("/var/db/timezone/zoneinfo/America/Argentina/Ushuaia");
        assert_eq!(named_by(link).as_deref(), Some("America/Argentina/Ushuaia"));
        assert_eq!(named_by(Path::new("/etc/elsewhere")), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_zone_under_an_old_name_or_with_no_name_is_known_by_its_rules() {
        let folder = tempfile::tempdir().expect("folder");
        let zones = folder.path();
        let write = |name: &str, rules: &str| {
            let file = zones.join(name);
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
            std::fs::write(file, rules).expect("written");
        };
        write("America/New_York", "TZif east");
        write("America/Chicago", "TZif cent");
        let table = "US\t+404251-0740023\tAmerica/New_York\n\
                     US\t+415100-0873900\tAmerica/Chicago\n\
                     US\t+394421-1045903\tAmerica/Denver\n";
        write("clock", "TZif cent");
        let found = |clock: &str| ruled_by(table, zones, &zones.join(clock));
        assert_eq!(found("clock"), Some("America/Chicago"));
        write("clock", "TZif else");
        assert_eq!(found("clock"), None);
        assert_eq!(found("no clock"), None);
    }

    #[test]
    fn windows_time_zones_are_placed_by_their_own_names() {
        let near = |zone: &str, north: f64, east: f64| {
            let place = placed(WINDOWS, zone).expect(zone);
            assert!(
                (place.north - north).abs() < 0.5 && (place.east - east).abs() < 0.5,
                "{zone}: {place:?}"
            );
        };
        near("AUS Eastern Standard Time", -33.87, 151.22);
        near("Central Standard Time", 41.85, -87.65);
        near("GMT Standard Time", 51.5, -0.13);
        near("India Standard Time", 22.53, 88.37);
        assert_eq!(placed(WINDOWS, "UTC+12"), None);
        let zones: Vec<_> = zones_of(WINDOWS).collect();
        assert_eq!(zones.len(), 131);
        for (zone, at) in zones {
            assert!(degrees(at).is_some(), "{zone} is at {at}");
        }
    }

    #[test]
    fn a_clock_alone_gives_the_season_and_the_hour_without_summer_time() {
        const HOUR: f64 = 3600.0;
        // Sydney is eleven hours ahead in January and ten in July.
        let sydney = by_the_clock(11.0 * HOUR, 10.0 * HOUR);
        assert_eq!((sydney.north, sydney.east), (-35.0, 150.0));
        // Half past five on midsummer's day there, with the sun up until eight.
        assert!(!Light::at(at(2026, 12, 21, 6.5), sydney).is_dark());
        assert!(Light::at(at(2026, 12, 21, 9.5), sydney).is_dark());
        let chicago = by_the_clock(-6.0 * HOUR, -5.0 * HOUR);
        assert_eq!((chicago.north, chicago.east), (35.0, -90.0));
        let kolkata = by_the_clock(5.5 * HOUR, 5.5 * HOUR);
        assert_eq!((kolkata.north, kolkata.east), (35.0, 82.5));
    }

    #[test]
    fn a_check_s_day_has_its_noon_and_midnight_in_place() {
        assert_eq!(in_a_check(0.0), Light::by(1.0));
        assert_eq!(in_a_check(0.5), Light::by(0.0));
        let sunset = in_a_check(0.758);
        assert!((0.4..0.6).contains(&sunset.night), "{sunset:?}");
    }
}
