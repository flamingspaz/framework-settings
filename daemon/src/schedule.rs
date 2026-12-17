// SPDX-License-Identifier: GPL-3.0-or-later
//! Weekly charge schedule. Each entry changes the charge limit, the charge
//! rate limit or both at a local time on some weekdays. A change lasts until
//! the next one, or until the user sets the value by hand.
//!
//! Like a systemd timer with `Persistent=true`, a change that came due while
//! the laptop was off or asleep is applied as soon as the daemon notices.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::ec::Dict;
use crate::Daemon;

/// Weekday names as stored and sent over D-Bus, in `tm_wday` order from Monday
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const DAY: i64 = 24 * 60 * 60;
/// How far back to look for missed changes. The schedule repeats every week,
/// so anything older has been replaced by a later change.
const LOOKBACK: i64 = 8 * DAY;
const MAX_ENTRIES: usize = 32;

/// Longest wait between checks. The timer doesn't run during suspend and
/// doesn't follow changes to the clock or time zone, so check now and then.
const MAX_WAIT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Weekdays, from [`DAYS`]
    pub days: Vec<String>,
    /// Local time, "HH:MM"
    pub time: String,
    /// Charge limit in percent
    pub limit: Option<u8>,
    /// Charge rate limit in C (1.0 = no limit)
    pub rate: Option<f64>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub enabled: bool,
    pub entries: Vec<Entry>,
    /// Unix time up to which changes have been applied; `None` applies the
    /// change in effect now
    pub applied_until: Option<i64>,
}

/// The values that scheduled changes set; the latest change wins
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Due {
    pub limit: Option<u8>,
    pub rate: Option<f64>,
}

impl Due {
    pub const fn is_empty(&self) -> bool {
        self.limit.is_none() && self.rate.is_none()
    }
}

impl Schedule {
    /// Changes that came due since the last call, marking them applied.
    pub fn take_due(&mut self, now: i64) -> Due {
        if !self.enabled {
            return Due::default();
        }
        // A clock that went back leaves the mark in the future; start over from now
        let from = self
            .applied_until
            .unwrap_or(now - LOOKBACK)
            .clamp(now - LOOKBACK, now);
        self.applied_until = Some(now);
        due(&self.entries, from, now)
    }

    /// Unix time of the next change after `now`
    pub fn next(&self, now: i64) -> Option<i64> {
        if !self.enabled {
            return None;
        }
        events(&self.entries, now, now + LOOKBACK)
            .first()
            .map(|&(time, _)| time)
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn parse_time(time: &str) -> Option<(i32, i32)> {
    let (h, m) = time.split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

/// Read one entry as the KCM sends it: `days` (as), `time` (s), and optionally
/// `limit` (i) and `rate` (d), where a negative value means "don't change".
pub fn parse_entry(d: &Dict) -> Result<Entry, String> {
    let days = d
        .get("days")
        .and_then(|v| <Vec<String>>::try_from(v.try_clone().ok()?).ok())
        .ok_or("Each schedule needs a list of days")?;
    let time = d
        .get("time")
        .and_then(|v| <&str>::try_from(v).ok())
        .ok_or("Each schedule needs a time")?
        .to_owned();
    let limit = match d.get("limit").map(i32::try_from) {
        None => None,
        Some(Ok(l)) if l < 0 => None,
        Some(Ok(l)) => {
            Some(u8::try_from(l).map_err(|_| "Charge limit must be between 25% and 100%")?)
        }
        Some(Err(_)) => return Err("The charge limit must be an integer".into()),
    };
    let rate = match d.get("rate").map(f64::try_from) {
        None => None,
        Some(Ok(r)) if r < 0.0 => None,
        Some(Ok(r)) => Some(r),
        Some(Err(_)) => return Err("The charge speed must be a number".into()),
    };
    Ok(Entry {
        days,
        time,
        limit,
        rate,
    })
}

/// Check entries before saving. A disabled schedule may hold unfinished
/// entries, but values that are there must be in range.
pub fn validate(enabled: bool, entries: &[Entry]) -> Result<(), String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!("At most {MAX_ENTRIES} schedules are supported"));
    }
    if enabled && entries.is_empty() {
        return Err("Add at least one schedule".into());
    }
    let mut seen = Vec::new();
    for e in entries {
        if e.limit.is_some_and(|l| !(25..=100).contains(&l)) {
            return Err("Charge limit must be between 25% and 100%".into());
        }
        if e.rate.is_some_and(|r| !(0.1..=1.0).contains(&r)) {
            return Err("Charge speed must be between 0.1C and 1.0C".into());
        }
        if let Some(day) = e.days.iter().find(|d| !DAYS.contains(&d.as_str())) {
            return Err(format!("Unknown weekday '{day}'"));
        }
        if !enabled {
            continue;
        }
        if e.days.is_empty() || parse_time(&e.time).is_none() {
            return Err("Each schedule needs at least one day and a time in HH:MM format".into());
        }
        if e.limit.is_none() && e.rate.is_none() {
            return Err("Each schedule needs a charge limit, a charge speed, or both".into());
        }
        for day in &e.days {
            let key = (day.as_str(), e.time.as_str());
            if seen.contains(&key) {
                return Err("The same weekday and time can't be scheduled more than once".into());
            }
            seen.push(key);
        }
    }
    Ok(())
}

/// Unix time of `hour:minute` local time, `offset` days after the local day
/// `at` falls on, with that day's index in [`DAYS`].
fn local_time(at: i64, offset: i32, hour: i32, minute: i32) -> Option<(i64, usize)> {
    let t = libc::time_t::try_from(at).ok()?;
    // SAFETY: `libc::tm` is plain old data, so all zeroes is a valid value
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers come from live locals; localtime_r only writes to `tm`
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return None;
    }
    tm.tm_mday += offset;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    tm.tm_sec = 0;
    // Let mktime work out whether daylight saving time applies on that day
    tm.tm_isdst = -1;
    // SAFETY: `tm` is a valid, initialized struct; mktime normalizes it in place
    let time = unsafe { libc::mktime(&mut tm) };
    if time == -1 {
        return None;
    }
    let day = usize::try_from((tm.tm_wday + 6) % 7).ok()?;
    // time_t is only 32 bits on some targets
    #[allow(clippy::useless_conversion)]
    Some((i64::from(time), day))
}

extern "C" {
    // POSIX; not in the libc crate
    fn tzset();
}

/// Scheduled changes after `from` up to and including `to`, oldest first,
/// as (unix time, entry index).
fn events(entries: &[Entry], from: i64, to: i64) -> Vec<(i64, usize)> {
    // Pick up time zone changes made since the daemon started
    // SAFETY: tzset takes no arguments; the daemon changes no TZ variable that could race it
    unsafe { tzset() };
    let span = i32::try_from((to - from) / DAY + 2).unwrap_or(i32::MAX);
    let mut out = Vec::new();
    for (index, e) in entries.iter().enumerate() {
        let Some((hour, minute)) = parse_time(&e.time) else {
            continue;
        };
        for offset in -span..=1 {
            let Some((time, day)) = local_time(to, offset, hour, minute) else {
                continue;
            };
            if time > from && time <= to && e.days.iter().any(|d| d == DAYS[day]) {
                out.push((time, index));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn due(entries: &[Entry], from: i64, to: i64) -> Due {
    events(entries, from, to)
        .into_iter()
        .fold(Due::default(), |due, (_, index)| Due {
            limit: entries[index].limit.or(due.limit),
            rate: entries[index].rate.or(due.rate),
        })
}

/// Apply scheduled changes as they come due, for as long as the daemon runs.
pub async fn run(daemon: Daemon) {
    loop {
        let due = daemon.take_scheduled_changes();
        daemon.apply_scheduled_changes(due).await;
        let now = now();
        // A second late, so the change is due when we look
        let wait = daemon.next_scheduled_change(now).map_or(MAX_WAIT, |next| {
            Duration::from_secs(u64::try_from(next - now + 1).unwrap_or(0)).min(MAX_WAIT)
        });
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = daemon.0.schedule_changed.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Tests set the process-wide TZ variable, so they take turns
    static TZ: Mutex<()> = Mutex::new(());

    fn with_tz<T>(tz: &str, f: impl FnOnce() -> T) -> T {
        let _guard = TZ.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("TZ", tz);
        f()
    }

    /// Monday 2026-12-14 00:00 UTC
    const MON: i64 = 1_797_206_400;
    const H: i64 = 60 * 60;

    fn entry(days: &[&str], time: &str, limit: Option<u8>, rate: Option<f64>) -> Entry {
        Entry {
            days: days.iter().map(|d| (*d).to_owned()).collect(),
            time: time.to_owned(),
            limit,
            rate,
        }
    }

    fn weekdays() -> Vec<Entry> {
        let days = ["Mon", "Tue", "Wed", "Thu", "Fri"];
        vec![
            entry(&days, "22:00", None, Some(0.3)),
            entry(&days, "07:00", Some(80), Some(1.0)),
        ]
    }

    fn schedule(entries: Vec<Entry>) -> Schedule {
        Schedule {
            enabled: true,
            entries,
            applied_until: None,
        }
    }

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("07:05"), Some((7, 5)));
        assert_eq!(parse_time("23:59"), Some((23, 59)));
        for bad in ["24:00", "7:00", "07:60", "+7:00", "0700", "", "07:00:00"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn latest_change_wins() {
        with_tz("UTC", || {
            let due = due(&weekdays(), MON + 6 * H, MON + 23 * H);
            assert_eq!(
                due,
                Due {
                    limit: Some(80),
                    rate: Some(0.3)
                }
            );
            assert!(super::due(&weekdays(), MON + 8 * H, MON + 21 * H).is_empty());
        });
    }

    #[test]
    fn next_change_skips_days_without_entries() {
        with_tz("UTC", || {
            let s = schedule(weekdays());
            assert_eq!(s.next(MON + 8 * H), Some(MON + 22 * H));
            // Friday night's next change is Monday morning
            let friday = MON + 4 * DAY;
            assert_eq!(s.next(friday + 22 * H), Some(MON + 7 * DAY + 7 * H));
        });
    }

    #[test]
    fn new_schedule_applies_the_change_in_effect() {
        with_tz("UTC", || {
            let mut s = schedule(weekdays());
            // Saturday noon: Friday 07:00 set the limit, Friday 22:00 the rate
            let saturday = MON + 5 * DAY + 12 * H;
            assert_eq!(
                s.take_due(saturday),
                Due {
                    limit: Some(80),
                    rate: Some(0.3)
                }
            );
            assert!(s.take_due(saturday + H).is_empty());
            // Monday morning's change comes due once
            let monday = MON + 7 * DAY + 7 * H;
            assert_eq!(
                s.take_due(monday),
                Due {
                    limit: Some(80),
                    rate: Some(1.0)
                }
            );
            assert!(s.take_due(monday).is_empty());
        });
    }

    #[test]
    fn missed_changes_apply_after_sleep() {
        with_tz("UTC", || {
            let mut s = schedule(weekdays());
            s.applied_until = Some(MON + 21 * H);
            // Asleep from 21:00 until 06:00 the next day
            assert_eq!(
                s.take_due(MON + 30 * H),
                Due {
                    limit: None,
                    rate: Some(0.3)
                }
            );
        });
    }

    #[test]
    fn clock_going_back_applies_nothing() {
        with_tz("UTC", || {
            let mut s = schedule(weekdays());
            s.applied_until = Some(MON + 30 * DAY);
            assert!(s.take_due(MON + 23 * H).is_empty());
            assert_eq!(s.applied_until, Some(MON + 23 * H));
        });
    }

    #[test]
    fn disabled_schedule_does_nothing() {
        with_tz("UTC", || {
            let mut s = schedule(weekdays());
            s.enabled = false;
            assert!(s.take_due(MON + 23 * H).is_empty());
            assert_eq!(s.next(MON), None);
        });
    }

    #[test]
    fn follows_daylight_saving_time() {
        if !std::path::Path::new("/usr/share/zoneinfo/Europe/Berlin").exists() {
            eprintln!("Skipping: no time zone data");
            return;
        }
        with_tz("Europe/Berlin", || {
            // Clocks go back on Sunday 2026-10-25, so 08:00 local is 07:00 UTC
            // instead of the 06:00 UTC it was the day before
            let s = schedule(vec![entry(&["Sat", "Sun"], "08:00", Some(80), None)]);
            let saturday_8am = 1_792_821_600; // 2026-10-24 06:00 UTC
            assert_eq!(s.next(saturday_8am - H), Some(saturday_8am));
            assert_eq!(s.next(saturday_8am), Some(saturday_8am + 25 * H));
        });
    }

    #[test]
    fn validates_entries() {
        let ok = weekdays();
        assert!(validate(true, &ok).is_ok());
        assert!(validate(true, &[]).is_err());
        assert!(validate(false, &[]).is_ok());

        let bad = [
            entry(&["Mon"], "7:00", Some(80), None),
            entry(&[], "07:00", Some(80), None),
            entry(&["Monday"], "07:00", Some(80), None),
            entry(&["Mon"], "07:00", Some(20), None),
            entry(&["Mon"], "07:00", None, Some(0.05)),
            entry(&["Mon"], "07:00", None, None),
        ];
        for e in bad {
            assert!(validate(true, std::slice::from_ref(&e)).is_err(), "{e:?}");
        }
        // Unfinished entries can be kept while the schedule is off, but not
        // out-of-range values
        assert!(validate(false, &[entry(&[], "7:", None, None)]).is_ok());
        assert!(validate(false, &[entry(&["Mon"], "07:00", Some(20), None)]).is_err());

        let twice = [
            entry(&["Mon", "Tue"], "07:00", Some(80), None),
            entry(&["Tue"], "07:00", None, Some(0.5)),
        ];
        assert!(validate(true, &twice).is_err());
    }
}
