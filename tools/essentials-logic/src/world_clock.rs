//! World Clock logic: bundled city list, lazy IANA zone names, saved clocks,
//! DST flags, working-hour overlap and a meeting planner. Uses jiff with the
//! system time zone database (see D-035).

use std::sync::OnceLock;

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
pub use jiff::Timestamp;
use jiff::civil::Weekday;
use jiff::tz::{Dst, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// One bundled city entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct City {
    /// City name.
    pub city: &'static str,
    /// Country name.
    pub country: &'static str,
    /// IANA zone name.
    pub zone: &'static str,
}

/// Small bundled city-to-zone list for quick search and offline use.
pub const CITIES: &[City] = &[
    City {
        city: "Accra",
        country: "Ghana",
        zone: "Africa/Accra",
    },
    City {
        city: "Addis Ababa",
        country: "Ethiopia",
        zone: "Africa/Addis_Ababa",
    },
    City {
        city: "Amsterdam",
        country: "Netherlands",
        zone: "Europe/Amsterdam",
    },
    City {
        city: "Anchorage",
        country: "United States",
        zone: "America/Anchorage",
    },
    City {
        city: "Athens",
        country: "Greece",
        zone: "Europe/Athens",
    },
    City {
        city: "Auckland",
        country: "New Zealand",
        zone: "Pacific/Auckland",
    },
    City {
        city: "Bangkok",
        country: "Thailand",
        zone: "Asia/Bangkok",
    },
    City {
        city: "Beijing",
        country: "China",
        zone: "Asia/Shanghai",
    },
    City {
        city: "Bengaluru",
        country: "India",
        zone: "Asia/Kolkata",
    },
    City {
        city: "Berlin",
        country: "Germany",
        zone: "Europe/Berlin",
    },
    City {
        city: "Buenos Aires",
        country: "Argentina",
        zone: "America/Argentina/Buenos_Aires",
    },
    City {
        city: "Cairo",
        country: "Egypt",
        zone: "Africa/Cairo",
    },
    City {
        city: "Casablanca",
        country: "Morocco",
        zone: "Africa/Casablanca",
    },
    City {
        city: "Chicago",
        country: "United States",
        zone: "America/Chicago",
    },
    City {
        city: "Denver",
        country: "United States",
        zone: "America/Denver",
    },
    City {
        city: "Dhaka",
        country: "Bangladesh",
        zone: "Asia/Dhaka",
    },
    City {
        city: "Dubai",
        country: "United Arab Emirates",
        zone: "Asia/Dubai",
    },
    City {
        city: "Ho Chi Minh City",
        country: "Vietnam",
        zone: "Asia/Ho_Chi_Minh",
    },
    City {
        city: "Hong Kong",
        country: "China",
        zone: "Asia/Hong_Kong",
    },
    City {
        city: "Honolulu",
        country: "United States",
        zone: "Pacific/Honolulu",
    },
    City {
        city: "Istanbul",
        country: "Turkey",
        zone: "Europe/Istanbul",
    },
    City {
        city: "Jakarta",
        country: "Indonesia",
        zone: "Asia/Jakarta",
    },
    City {
        city: "Johannesburg",
        country: "South Africa",
        zone: "Africa/Johannesburg",
    },
    City {
        city: "Karachi",
        country: "Pakistan",
        zone: "Asia/Karachi",
    },
    City {
        city: "Kuala Lumpur",
        country: "Malaysia",
        zone: "Asia/Kuala_Lumpur",
    },
    City {
        city: "Kyiv",
        country: "Ukraine",
        zone: "Europe/Kyiv",
    },
    City {
        city: "Lagos",
        country: "Nigeria",
        zone: "Africa/Lagos",
    },
    City {
        city: "Lisbon",
        country: "Portugal",
        zone: "Europe/Lisbon",
    },
    City {
        city: "London",
        country: "United Kingdom",
        zone: "Europe/London",
    },
    City {
        city: "Los Angeles",
        country: "United States",
        zone: "America/Los_Angeles",
    },
    City {
        city: "Madrid",
        country: "Spain",
        zone: "Europe/Madrid",
    },
    City {
        city: "Melbourne",
        country: "Australia",
        zone: "Australia/Melbourne",
    },
    City {
        city: "Mexico City",
        country: "Mexico",
        zone: "America/Mexico_City",
    },
    City {
        city: "Moscow",
        country: "Russia",
        zone: "Europe/Moscow",
    },
    City {
        city: "Mumbai",
        country: "India",
        zone: "Asia/Kolkata",
    },
    City {
        city: "Nairobi",
        country: "Kenya",
        zone: "Africa/Nairobi",
    },
    City {
        city: "New York",
        country: "United States",
        zone: "America/New_York",
    },
    City {
        city: "Paris",
        country: "France",
        zone: "Europe/Paris",
    },
    City {
        city: "Perth",
        country: "Australia",
        zone: "Australia/Perth",
    },
    City {
        city: "Phoenix",
        country: "United States",
        zone: "America/Phoenix",
    },
    City {
        city: "Reykjavik",
        country: "Iceland",
        zone: "Atlantic/Reykjavik",
    },
    City {
        city: "Riyadh",
        country: "Saudi Arabia",
        zone: "Asia/Riyadh",
    },
    City {
        city: "Rome",
        country: "Italy",
        zone: "Europe/Rome",
    },
    City {
        city: "Sao Paulo",
        country: "Brazil",
        zone: "America/Sao_Paulo",
    },
    City {
        city: "Seoul",
        country: "South Korea",
        zone: "Asia/Seoul",
    },
    City {
        city: "Shanghai",
        country: "China",
        zone: "Asia/Shanghai",
    },
    City {
        city: "Singapore",
        country: "Singapore",
        zone: "Asia/Singapore",
    },
    City {
        city: "Stockholm",
        country: "Sweden",
        zone: "Europe/Stockholm",
    },
    City {
        city: "Sydney",
        country: "Australia",
        zone: "Australia/Sydney",
    },
    City {
        city: "Taipei",
        country: "Taiwan",
        zone: "Asia/Taipei",
    },
    City {
        city: "Tel Aviv",
        country: "Israel",
        zone: "Asia/Jerusalem",
    },
    City {
        city: "Tokyo",
        country: "Japan",
        zone: "Asia/Tokyo",
    },
    City {
        city: "Toronto",
        country: "Canada",
        zone: "America/Toronto",
    },
    City {
        city: "Vancouver",
        country: "Canada",
        zone: "America/Vancouver",
    },
    City {
        city: "Warsaw",
        country: "Poland",
        zone: "Europe/Warsaw",
    },
    City {
        city: "Zurich",
        country: "Switzerland",
        zone: "Europe/Zurich",
    },
];

/// Search the bundled city list by city, country or zone.
pub fn search_cities(query: &str) -> Vec<&'static City> {
    let needle = query.trim().to_lowercase();
    let mut results: Vec<&'static City> = CITIES
        .iter()
        .filter(|city| {
            needle.is_empty()
                || city.city.to_lowercase().contains(&needle)
                || city.country.to_lowercase().contains(&needle)
                || city.zone.to_lowercase().contains(&needle)
                || city.zone.to_lowercase().replace('_', " ").contains(&needle)
        })
        .collect();
    results.sort_by_key(|city| city.city);
    results
}

/// City name for a zone, if the bundled list has one.
pub fn city_for_zone(zone: &str) -> Option<&'static str> {
    CITIES
        .iter()
        .find(|city| city.zone == zone)
        .map(|city| city.city)
}

/// Load all IANA zone names lazily from the system zone database.
///
/// Reads `/usr/share/zoneinfo/zone.tab` (or `zone1970.tab`), then asks jiff's
/// zone database for available names. Called only when the user searches.
pub fn load_iana_zones() -> Result<Vec<String>, String> {
    static ZONES: OnceLock<Result<Vec<String>, String>> = OnceLock::new();
    ZONES
        .get_or_init(|| {
            let mut names = Vec::new();
            for path in [
                "/usr/share/zoneinfo/zone.tab",
                "/usr/share/zoneinfo/zone1970.tab",
            ] {
                if let Ok(text) = std::fs::read_to_string(path) {
                    for line in text.lines() {
                        if line.starts_with('#') || line.trim().is_empty() {
                            continue;
                        }
                        if let Some(zone) = line.split('\t').nth(2) {
                            let zone = zone.trim();
                            if !zone.is_empty() {
                                names.push(zone.to_string());
                            }
                        }
                    }
                }
            }
            for name in jiff::tz::db().available() {
                names.push(name.as_str().to_string());
            }
            names.sort();
            names.dedup();
            if names.is_empty() {
                Err("no IANA time zone database found on this system".into())
            } else {
                Ok(names)
            }
        })
        .clone()
}

/// Encoded saved clock: `label|zone`.
pub fn encode_clock(label: &str, zone: &str) -> String {
    format!("{label}|{zone}")
}

/// Decode a saved clock into `(label, zone)`.
pub fn decode_clock(entry: &str) -> (String, String) {
    match entry.split_once('|') {
        Some((label, zone)) => (label.to_string(), zone.to_string()),
        None => {
            let label = city_for_zone(entry).unwrap_or(entry).to_string();
            (label, entry.to_string())
        }
    }
}

/// Format an hour and minute in 24-hour or 12-hour style.
pub fn format_time(hour: u8, minute: u8, use_24h: bool) -> String {
    if use_24h {
        format!("{hour:02}:{minute:02}")
    } else {
        let hour12 = match hour % 12 {
            0 => 12,
            other => other,
        };
        let suffix = if hour < 12 { "AM" } else { "PM" };
        format!("{hour12}:{minute:02} {suffix}")
    }
}

/// Check whether an hour falls inside working hours. Ranges that wrap past
/// midnight (for example 22 to 6) are supported.
pub fn is_working_hour(hour: u8, start: u8, end: u8) -> bool {
    let hour = hour % 24;
    let start = start % 24;
    let end = end % 24;
    if start == end {
        false
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// Snapshot of one zone at a timestamp. Display strings are deterministic
/// English so headless output and tests do not depend on the locale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoneTime {
    /// IANA zone name.
    pub zone: String,
    /// Local time, 24-hour (`14:05`) or 12-hour (`2:05 PM`).
    pub time: String,
    /// ISO date (`2026-12-19`).
    pub date: String,
    /// Weekday name.
    pub weekday: String,
    /// UTC offset like `+05:30`.
    pub offset: String,
    /// Zone abbreviation like `IST` or `EST`.
    pub abbreviation: String,
    /// True when daylight saving time is active.
    pub is_dst: bool,
    /// Local hour 0 to 23.
    pub hour: u8,
    /// Local minute 0 to 59.
    pub minute: u8,
    /// True when `hour` is inside the working-hours range.
    pub working: bool,
}

/// Compute the local time of a zone at a timestamp.
pub fn zone_time(
    zone: &str,
    timestamp: Timestamp,
    use_24h: bool,
    work_start: u8,
    work_end: u8,
) -> Result<ZoneTime, String> {
    let time_zone =
        TimeZone::get(zone).map_err(|error| format!("unknown time zone `{zone}`: {error}"))?;
    let info = time_zone.to_offset_info(timestamp);
    let zoned = timestamp.to_zoned_datetime(time_zone.clone());
    let hour = zoned.hour() as u8;
    let minute = zoned.minute() as u8;
    let date = zoned.date();
    Ok(ZoneTime {
        zone: zone.to_string(),
        time: format_time(hour, minute, use_24h),
        date: format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()),
        weekday: weekday_name(date.weekday()).to_string(),
        offset: format!("{}", info.offset()),
        abbreviation: info.abbreviation().to_string(),
        is_dst: info.dst() == Dst::Yes,
        hour,
        minute,
        working: is_working_hour(hour, work_start, work_end),
    })
}

/// Current system zone name, or `UTC` if it cannot be read.
pub fn system_zone() -> String {
    jiff::tz::TimeZone::system()
        .iana_name()
        .unwrap_or("UTC")
        .to_string()
}

/// One hourly slot of the meeting planner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeetingSlot {
    /// Unix timestamp of the slot start.
    pub unix: i64,
    /// Reference time in the first zone.
    pub reference_time: String,
    /// Local times of every zone at this slot.
    pub times: Vec<String>,
    /// Number of zones inside working hours.
    pub working_count: usize,
    /// True when every zone is inside working hours.
    pub all_working: bool,
    /// Zones where DST is active at this slot.
    pub dst_zones: Vec<String>,
}

/// Build 24-hour meeting slots from `start`, one per hour, for a set of zones.
pub fn meeting_slots(
    zones: &[String],
    start: Timestamp,
    hours: u32,
    use_24h: bool,
    work_start: u8,
    work_end: u8,
) -> Result<Vec<MeetingSlot>, String> {
    if zones.is_empty() {
        return Ok(Vec::new());
    }
    let start_second = start.as_second();
    let mut slots = Vec::with_capacity(hours as usize);
    for offset in 0..hours {
        let timestamp = Timestamp::from_second(start_second + i64::from(offset) * 3600)
            .map_err(|error| error.to_string())?;
        let mut times = Vec::with_capacity(zones.len());
        let mut working_count = 0usize;
        let mut dst_zones = Vec::new();
        for zone in zones {
            let snapshot = zone_time(zone, timestamp, use_24h, work_start, work_end)?;
            if snapshot.working {
                working_count += 1;
            }
            if snapshot.is_dst {
                dst_zones.push(snapshot.zone.clone());
            }
            times.push(snapshot.time);
        }
        let reference_time = times.first().cloned().unwrap_or_default();
        slots.push(MeetingSlot {
            unix: timestamp.as_second(),
            reference_time,
            times,
            working_count,
            all_working: working_count == zones.len(),
            dst_zones,
        });
    }
    Ok(slots)
}

/// Parse `9-17` working hour ranges.
pub fn parse_work_hours(text: &str) -> Result<(u8, u8), String> {
    let (start, end) = text
        .trim()
        .split_once('-')
        .ok_or_else(|| "use a range like 9-17".to_string())?;
    let start: u8 = start
        .trim()
        .parse()
        .map_err(|_| "start hour must be 0 to 23".to_string())?;
    let end: u8 = end
        .trim()
        .parse()
        .map_err(|_| "end hour must be 0 to 23".to_string())?;
    if start > 23 || end > 23 {
        return Err("hours must be 0 to 23".into());
    }
    Ok((start, end))
}

/// Tool spec for World Clock.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "world-clock".into(),
        name: "World Clock".into(),
        short_description: "Clocks, DST and meeting overlap across zones".into(),
        long_description: "Shows local time, date, UTC offset and daylight saving state for saved cities and IANA zones. Highlights hours inside working hours and plans meetings across zones. Uses the system time zone database.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "clock".into(),
            "world".into(),
            "time".into(),
            "timezone".into(),
            "zone".into(),
            "meeting".into(),
        ],
        icon: "clock".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "world-clock".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless `--json` mode. Flags: `--zones=A,B`, `--at=<RFC3339>`,
/// `--hours=N`, `--work=9-17`, `--12h`. Stdin (when not empty) adds zones.
pub fn run_headless(stdin: &str, flags: &[String]) -> Result<JsonValue, String> {
    let mut zones: Vec<String> = stdin
        .split(['\n', ','])
        .map(str::trim)
        .filter(|zone| !zone.is_empty())
        .map(str::to_string)
        .collect();
    let mut at: Option<String> = None;
    let mut hours: u32 = 24;
    let mut work = (9u8, 17u8);
    let mut use_24h = true;
    for flag in flags {
        if let Some(value) = flag.strip_prefix("--zones=") {
            zones.extend(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|zone| !zone.is_empty())
                    .map(str::to_string),
            );
        } else if let Some(value) = flag.strip_prefix("--at=") {
            at = Some(value.to_string());
        } else if let Some(value) = flag.strip_prefix("--hours=") {
            hours = value
                .parse()
                .map_err(|_| "--hours must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--work=") {
            work = parse_work_hours(value)?;
        } else if flag == "--12h" {
            use_24h = false;
        } else if flag == "--24h" {
            use_24h = true;
        }
    }
    zones.dedup();
    if zones.is_empty() {
        zones.push(system_zone());
    }
    let timestamp = match at {
        Some(text) => text
            .parse::<Timestamp>()
            .map_err(|error| format!("bad --at timestamp: {error}"))?,
        None => Timestamp::now(),
    };
    let clocks: Vec<ZoneTime> = zones
        .iter()
        .map(|zone| zone_time(zone, timestamp, use_24h, work.0, work.1))
        .collect::<Result<_, _>>()?;
    let slots = meeting_slots(&zones, timestamp, hours, use_24h, work.0, work.1)?;
    Ok(json!({
        "tool": "world-clock",
        "timestamp": timestamp.to_string(),
        "use_24h": use_24h,
        "work_start": work.0,
        "work_end": work.1,
        "clocks": clocks,
        "meeting_slots": slots,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "world-clock");
        assert_eq!(spec.icon, "clock");
    }

    #[test]
    fn bundled_cities_search_and_zone_lookup() {
        assert!(!CITIES.is_empty());
        let results = search_cities("mumbai");
        assert!(results.iter().any(|city| city.zone == "Asia/Kolkata"));
        assert!(
            search_cities("japan")
                .iter()
                .any(|city| city.city == "Tokyo")
        );
        assert!(
            !search_cities("zzzz")
                .iter()
                .any(|city| city.city == "Tokyo")
        );
        assert_eq!(city_for_zone("Europe/Paris"), Some("Paris"));
        let zones = load_iana_zones().unwrap();
        assert!(zones.len() > 200);
        assert!(zones.iter().any(|zone| zone == "Asia/Tokyo"));
        assert!(zones.iter().any(|zone| zone == "America/New_York"));
    }

    #[test]
    fn local_time_and_offsets_are_correct() {
        let ts = at("2026-01-15T12:00:00Z");
        let kolkata = zone_time("Asia/Kolkata", ts, true, 9, 17).unwrap();
        assert_eq!(kolkata.time, "17:30");
        assert_eq!(kolkata.date, "2026-01-15");
        assert_eq!(kolkata.weekday, "Thursday");
        assert_eq!(kolkata.offset, "+05:30");
        assert!(!kolkata.is_dst);
        assert!(!kolkata.working);
        let new_york = zone_time("America/New_York", ts, false, 9, 17).unwrap();
        assert_eq!(new_york.time, "7:00 AM");
        assert_eq!(new_york.offset, "-05");
        assert_eq!(new_york.abbreviation, "EST");
        assert!(!new_york.is_dst);
        assert!(!new_york.working);
        assert!(zone_time("Mars/Olympus", ts, true, 9, 17).is_err());
    }

    #[test]
    fn dst_flag_changes_between_winter_and_summer() {
        let winter =
            zone_time("America/New_York", at("2026-01-15T12:00:00Z"), true, 9, 17).unwrap();
        let summer =
            zone_time("America/New_York", at("2026-07-15T12:00:00Z"), true, 9, 17).unwrap();
        assert!(!winter.is_dst);
        assert!(summer.is_dst);
        assert_eq!(summer.offset, "-04");
        assert_eq!(summer.abbreviation, "EDT");
        let sydney =
            zone_time("Australia/Sydney", at("2026-01-15T12:00:00Z"), true, 9, 17).unwrap();
        assert!(sydney.is_dst);
    }

    #[test]
    fn time_format_and_working_hours_handle_midnight() {
        assert_eq!(format_time(0, 5, true), "00:05");
        assert_eq!(format_time(0, 5, false), "12:05 AM");
        assert_eq!(format_time(12, 0, false), "12:00 PM");
        assert_eq!(format_time(13, 30, false), "1:30 PM");
        assert!(is_working_hour(9, 9, 17));
        assert!(!is_working_hour(17, 9, 17));
        assert!(is_working_hour(23, 22, 6));
        assert!(is_working_hour(5, 22, 6));
        assert!(!is_working_hour(12, 22, 6));
        assert!(!is_working_hour(12, 9, 9));
        assert_eq!(parse_work_hours("9-17").unwrap(), (9, 17));
        assert_eq!(parse_work_hours("22-6").unwrap(), (22, 6));
        assert!(parse_work_hours("25-5").is_err());
    }

    #[test]
    fn meeting_slots_find_overlap_and_dst_zones() {
        let zones = vec![
            "Europe/London".to_string(),
            "Europe/Paris".to_string(),
            "Asia/Kolkata".to_string(),
        ];
        let slots = meeting_slots(&zones, at("2026-07-15T06:00:00Z"), 12, true, 9, 17).unwrap();
        assert_eq!(slots.len(), 12);
        let overlap: Vec<_> = slots.iter().filter(|slot| slot.all_working).collect();
        assert!(!overlap.is_empty());
        for slot in &slots {
            assert_eq!(slot.times.len(), 3);
            assert!(slot.working_count <= 3);
            assert!(!slot.dst_zones.is_empty());
            assert!(slot.dst_zones.iter().any(|zone| zone == "Europe/London"));
        }
        let winter = meeting_slots(&zones, at("2026-01-15T09:00:00Z"), 6, true, 9, 17).unwrap();
        let london_slot = &winter[0];
        assert!(london_slot.times[0] == "09:00");
        assert_eq!(london_slot.working_count, 3);
        let evening = meeting_slots(&zones, at("2026-01-15T15:00:00Z"), 1, true, 9, 17).unwrap();
        assert_eq!(evening[0].working_count, 2);
    }

    #[test]
    fn saved_clock_encoding_roundtrips() {
        let encoded = encode_clock("New York", "America/New_York");
        assert_eq!(
            decode_clock(&encoded),
            ("New York".to_string(), "America/New_York".to_string())
        );
        assert_eq!(
            decode_clock("Asia/Tokyo"),
            ("Tokyo".to_string(), "Asia/Tokyo".to_string())
        );
    }

    #[test]
    fn headless_json_reports_clocks_and_slots() {
        let value = run_headless(
            "Asia/Kolkata",
            &[
                "--zones=Europe/London".into(),
                "--at=2026-01-15T12:00:00Z".into(),
                "--work=9-17".into(),
                "--hours=4".into(),
            ],
        )
        .unwrap();
        assert_eq!(value["tool"], "world-clock");
        assert_eq!(value["clocks"].as_array().unwrap().len(), 2);
        assert_eq!(value["clocks"][0]["time"], "17:30");
        assert_eq!(value["meeting_slots"].as_array().unwrap().len(), 4);
        assert_eq!(value["clocks"][1]["is_dst"], false);
        let value = run_headless(
            "",
            &[
                "--zones=America/New_York".into(),
                "--at=2026-07-15T12:00:00Z".into(),
                "--12h".into(),
            ],
        )
        .unwrap();
        assert_eq!(value["clocks"][0]["time"], "8:00 AM");
        assert_eq!(value["clocks"][0]["is_dst"], true);
        assert!(run_headless("--zones=Bad/Zone", &[]).is_err());
    }
}
