// SPDX-License-Identifier: GPL-3.0-or-later
//! frameworkd: exposes Framework Laptop EC controls on the system bus.
//!
//! Reads are unrestricted, writes are gated by polkit actions
//! (see data/io.github.frameworkkcm.policy).

mod backlight;
mod ec;
mod polkit;
mod schedule;
mod sleep;
mod state;

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use framework_lib::chromium_ec::CrosEc;
use tokio::sync::{watch, Notify};
use zbus::message::Header;
use zbus::Connection;

use ec::{dict, Dict};
use schedule::{Due, Schedule};
use state::{ChargeLimitOverride, State};

const BUS_NAME: &str = "io.github.frameworkkcm.Daemon1";
const OBJECT_PATH: &str = "/io/github/frameworkkcm/Daemon1";

/// Early in boot the EC can accept a charge limit and then drop it, so the
/// re-apply checks it stuck and tries again a few times.
const CHARGE_LIMIT_ATTEMPTS: u32 = 5;
const CHARGE_LIMIT_SETTLE: Duration = Duration::from_secs(2);

/// After resume the touchpad can take a moment to come back, so touchpad
/// settings are retried a few times. Saved values were accepted when they
/// were set, so a failure means the touchpad isn't ready.
const TOUCHPAD_ATTEMPTS: u32 = 5;
const TOUCHPAD_RETRY: Duration = Duration::from_secs(1);

/// The EC can be busy right after resume, so a manual fan setting is sent
/// again a few times before giving up.
const FAN_ATTEMPTS: u32 = 3;
const FAN_RETRY: Duration = Duration::from_secs(1);

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "io.github.frameworkkcm.Error")]
enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotAuthorized(String),
    Failed(String),
}

/// Last fan command we sent; the EC can't report it back. Only changed while
/// holding the EC lock, so it always matches what the EC was last told.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FanControl {
    Auto,
    /// `fan` < 0 means all fans, as in the D-Bus methods
    Duty {
        fan: i32,
        percent: i32,
    },
    Rpm {
        fan: i32,
        rpm: i32,
    },
}

struct Inner {
    ec: Mutex<CrosEc>,
    state: Mutex<State>,
    fan: Mutex<FanControl>,
    /// Keyboard backlight timeout in seconds (0 = off), for the backlight task
    backlight_timeout: watch::Sender<u32>,
    /// Brightness the backlight timeout turned off, to put back on input
    backlight_restore: Mutex<Option<u32>>,
    /// Serializes re-applying the charge limit with the D-Bus methods that change it
    charge_limit_lock: tokio::sync::Mutex<()>,
    /// Serializes touchpad writes, so a re-apply can't undo a newer setting
    touchpad_lock: tokio::sync::Mutex<()>,
    /// Wakes the schedule task when the schedule changes
    schedule_changed: Notify,
}

#[derive(Clone)]
struct Daemon(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic inside framework_lib shouldn't wedge the daemon forever
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Daemon {
    fn new() -> Self {
        let state = State::load();
        let timeout = state.kbd_backlight_timeout.unwrap_or(0);
        Daemon(Arc::new(Inner {
            ec: Mutex::new(CrosEc::new()),
            state: Mutex::new(state),
            fan: Mutex::new(FanControl::Auto),
            backlight_timeout: watch::Sender::new(timeout),
            backlight_restore: Mutex::new(None),
            charge_limit_lock: tokio::sync::Mutex::new(()),
            touchpad_lock: tokio::sync::Mutex::new(()),
            schedule_changed: Notify::new(),
        }))
    }

    /// Run blocking EC work off the async executor, one request at a time.
    async fn with_ec<T, F>(&self, f: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: FnOnce(&CrosEc) -> Result<T, String> + Send + 'static,
    {
        let inner = self.0.clone();
        blocking(move || f(&lock(&inner.ec))).await
    }

    async fn authorize(
        &self,
        conn: &Connection,
        hdr: &Header<'_>,
        action: &str,
    ) -> Result<(), Error> {
        if polkit::check(conn, hdr, action).await? {
            Ok(())
        } else {
            Err(Error::NotAuthorized("Not authorized".into()))
        }
    }

    fn update_state(&self, f: impl FnOnce(&mut State)) {
        let mut state = lock(&self.0.state);
        f(&mut state);
        state.save();
    }

    /// Re-apply settings the hardware forgets or can't report back, after
    /// taking in scheduled changes that came due while off or asleep.
    async fn reapply(&self) {
        let due = self.take_scheduled_changes();
        self.reapply_charge_limits().await;
        // A scheduled change back to full speed has to be sent: after a
        // suspend the EC still has the old limit
        self.reapply_charge_rate(due.rate.is_some()).await;
        // Before the touchpad, so fan control doesn't wait behind its retries
        self.reapply_fan().await;
        self.reapply_touchpad().await;
    }

    /// Send the saved charge rate limit. No limit (1.0) is what the EC starts
    /// with after a reset, so it's only sent when `even_unlimited` is set.
    async fn reapply_charge_rate(&self, even_unlimited: bool) {
        // Read state now, after the charge limit, which can take a while, so
        // we don't put back values that were changed in the meantime
        let state = lock(&self.0.state).clone();
        if let Some(rate) = state
            .charge_rate_limit
            .filter(|r| even_unlimited || *r < 1.0)
        {
            let soc = state.charge_rate_soc;
            restore(
                "charge rate limit",
                self.with_ec(move |ec| ec::set_charge_rate_limit(ec, rate, soc)),
            )
            .await;
        }
    }

    /// Save the values of scheduled changes that have come due since last
    /// time. Returns them; applying them to the EC is up to the caller.
    fn take_scheduled_changes(&self) -> Due {
        let mut state = lock(&self.0.state);
        let due = state.charge_schedule.take_due(schedule::now());
        if due.is_empty() {
            // Not worth a write: nothing came due before the new mark either
            return due;
        }
        log::info!(
            "Scheduled charge change: limit {:?}, rate {:?}",
            due.limit,
            due.rate
        );
        if let Some(limit) = due.limit {
            state.charge_limit = Some(limit);
            // An override keeps 100% until the next boot, then goes to the scheduled limit
            if let Some(o) = state.charge_limit_override.as_mut() {
                o.restore_max = limit;
            }
        }
        if let Some(rate) = due.rate {
            state.charge_rate_limit = Some(rate);
        }
        state.save();
        due
    }

    async fn apply_scheduled_changes(&self, due: Due) {
        if due.limit.is_some() {
            self.reapply_charge_limits().await;
        }
        if due.rate.is_some() {
            self.reapply_charge_rate(true).await;
        }
    }

    fn next_scheduled_change(&self, now: i64) -> Option<i64> {
        lock(&self.0.state).charge_schedule.next(now)
    }

    /// Re-apply haptic intensity and click force, retrying while the touchpad
    /// comes back after resume.
    async fn reapply_touchpad(&self) {
        for attempt in 1..=TOUCHPAD_ATTEMPTS {
            let result = {
                let _guard = self.0.touchpad_lock.lock().await;
                // Read under the lock so a value set meanwhile is the one sent
                let (haptic, click) = {
                    let s = lock(&self.0.state);
                    (s.haptic_intensity, s.click_force.clone())
                };
                if haptic.is_none() && click.is_none() {
                    return;
                }
                blocking(move || {
                    if let Some(v) = haptic {
                        ec::set_haptic_intensity(v as i32)?;
                    }
                    if let Some(force) = click {
                        ec::set_click_force(&force)?;
                    }
                    Ok(())
                })
                .await
            };
            match result {
                Ok(()) => {
                    if attempt > 1 {
                        log::info!("Restored touchpad settings (attempt {attempt})");
                    }
                    return;
                }
                Err(e) if attempt == TOUCHPAD_ATTEMPTS => log::warn!(
                    "Gave up restoring touchpad settings after {TOUCHPAD_ATTEMPTS} attempts: {e:?}"
                ),
                Err(e) => {
                    log::debug!("Failed to restore touchpad settings (attempt {attempt}): {e:?}");
                    tokio::time::sleep(TOUCHPAD_RETRY).await;
                }
            }
        }
    }

    /// Hibernation hands the fans back to the EC, so send a manual fan setting
    /// again. Fan control isn't saved, so only settings made since the daemon
    /// started are sent.
    async fn reapply_fan(&self) {
        for attempt in 1..=FAN_ATTEMPTS {
            let inner = self.0.clone();
            // Read the setting under the EC lock, so a fan method or shutdown
            // that ran first isn't undone
            let result = self
                .with_ec(move |ec| match *lock(&inner.fan) {
                    FanControl::Auto => Ok(()),
                    FanControl::Duty { fan, percent } => ec::set_fan_duty(ec, fan, percent),
                    FanControl::Rpm { fan, rpm } => ec::set_fan_rpm(ec, fan, rpm),
                })
                .await;
            match result {
                Ok(()) => return,
                Err(e) if attempt == FAN_ATTEMPTS => {
                    log::warn!("Gave up restoring fan control after {FAN_ATTEMPTS} attempts: {e:?}")
                }
                Err(e) => {
                    log::debug!("Failed to restore fan control (attempt {attempt}): {e:?}");
                    tokio::time::sleep(FAN_RETRY).await;
                }
            }
        }
    }

    /// Re-apply the charge limit, or the override's 100%.
    async fn reapply_charge_limits(&self) {
        let _guard = self.0.charge_limit_lock.lock().await;
        let state = lock(&self.0.state).clone();
        match &state.charge_limit_override {
            Some(o) if o.boot_id != state::boot_id() => {
                let max = o.restore_max;
                // On failure keep the override so we try again on the next start
                if self
                    .reapply_charge_limit("charge limit after override", max)
                    .await
                {
                    log::info!("Charge limit override ended, restored limit to {max}%");
                    self.update_state(|s| {
                        s.charge_limit = Some(max);
                        s.charge_limit_override = None;
                    });
                }
            }
            // An override from this boot keeps the EC at 100% until reboot.
            // Hibernation keeps the boot ID but the BIOS resets the limit, so
            // put the 100% back.
            Some(_) => {
                self.reapply_charge_limit("charge limit override", 100)
                    .await;
            }
            None => {
                if let Some(max) = state.charge_limit {
                    self.reapply_charge_limit("charge limit", max).await;
                }
            }
        }
    }

    /// Set the charge limit and read it back, retrying until the EC keeps it.
    /// Returns whether it stuck.
    async fn reapply_charge_limit(&self, what: &str, max: u8) -> bool {
        for attempt in 1..=CHARGE_LIMIT_ATTEMPTS {
            if restore(
                what,
                self.with_ec(move |ec| ec::set_charge_limit(ec, i32::from(max))),
            )
            .await
            {
                tokio::time::sleep(CHARGE_LIMIT_SETTLE).await;
                match self.with_ec(ec::charge_limit).await {
                    Ok((_, got)) if got == max => {
                        log::info!("Restored {what} to {max}% (attempt {attempt})");
                        return true;
                    }
                    Ok((_, got)) => log::warn!(
                        "EC reports {what} as {got}% after setting {max}% (attempt {attempt})"
                    ),
                    Err(e) => log::warn!("Failed to read back {what}: {e:?}"),
                }
            } else {
                tokio::time::sleep(CHARGE_LIMIT_SETTLE).await;
            }
        }
        log::warn!("Gave up restoring {what} after {CHARGE_LIMIT_ATTEMPTS} attempts");
        false
    }

    /// Hand fans back to the EC so we never leave them pinned when we exit.
    async fn restore_auto_fan(&self) {
        let inner = self.0.clone();
        // Checked under the EC lock, so a re-apply that runs later sees Auto
        let work = self.with_ec(move |ec| {
            let mut fan = lock(&inner.fan);
            if *fan != FanControl::Auto {
                ec::set_auto_fan(ec, -1)?;
                *fan = FanControl::Auto;
            }
            Ok(())
        });
        restore("automatic fan control", work).await;
    }

    /// Send a fan command and remember it, under the EC lock.
    async fn set_fan<F>(&self, control: FanControl, send: F) -> Result<(), Error>
    where
        F: FnOnce(&CrosEc) -> Result<(), String> + Send + 'static,
    {
        let inner = self.0.clone();
        self.with_ec(move |ec| {
            send(ec)?;
            *lock(&inner.fan) = control;
            Ok(())
        })
        .await
    }
}

/// Run blocking hardware work (EC or HID) off the async executor.
async fn blocking<T, F>(f: F) -> Result<T, Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Failed(format!("Hardware access failed: {e}")))?
        .map_err(Error::Failed)
}

/// Await a re-apply step, logging instead of failing. Returns whether it worked.
async fn restore(what: &str, work: impl Future<Output = Result<(), Error>>) -> bool {
    match work.await {
        Ok(()) => true,
        Err(e) => {
            log::warn!("Failed to restore {what}: {e:?}");
            false
        }
    }
}

#[zbus::interface(name = "io.github.frameworkkcm.Daemon1")]
impl Daemon {
    #[zbus(property)]
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    // ----- Reads --------------------------------------------------------

    async fn get_system_info(&self) -> Result<Dict, Error> {
        let mut info = self.with_ec(|ec| Ok(ec::system_info(ec))).await?;
        info.insert("daemonVersion".into(), ec::val(env!("CARGO_PKG_VERSION")));
        // Under the touchpad lock, so the register reads don't interleave with
        // a haptic setting being sent
        let touchpad = {
            let _guard = self.0.touchpad_lock.lock().await;
            blocking(|| Ok(ec::haptic_touchpad_firmware())).await?
        };
        info.insert(
            "touchpadFirmware".into(),
            ec::val(touchpad.unwrap_or_default()),
        );
        Ok(info)
    }

    async fn get_power(&self) -> Result<Dict, Error> {
        self.with_ec(ec::power).await
    }

    async fn get_charge_settings(&self) -> Result<Dict, Error> {
        let (_, max) = self.with_ec(ec::charge_limit).await?;
        let state = lock(&self.0.state).clone();
        // While overridden the EC is at 100%; report the user's limit instead
        let limit = state
            .charge_limit_override
            .as_ref()
            .map_or(max, |o| o.restore_max);
        Ok(dict! {
            "maxLimit" => limit as i32,
            "overrideActive" => state.charge_limit_override.is_some(),
            "rateLimit" => state.charge_rate_limit.unwrap_or(1.0),
            "rateLimitSoc" => state.charge_rate_soc.unwrap_or(-1.0),
        })
    }

    /// `enabled`, and `entries` with `days`, `time`, `limit` and `rate`
    /// (-1 where an entry leaves the value alone).
    async fn get_charge_schedule(&self) -> Dict {
        let schedule = lock(&self.0.state).charge_schedule.clone();
        let entries: Vec<Dict> = schedule
            .entries
            .into_iter()
            .map(|e| {
                dict! {
                    "days" => e.days,
                    "time" => e.time,
                    "limit" => e.limit.map_or(-1, i32::from),
                    "rate" => e.rate.unwrap_or(-1.0),
                }
            })
            .collect();
        dict! {
            "enabled" => schedule.enabled,
            "entries" => entries,
        }
    }

    /// Returns (sensors, fans, throttle)
    async fn get_thermal(&self) -> Result<(Vec<Dict>, Vec<Dict>, Dict), Error> {
        self.with_ec(ec::thermal).await
    }

    async fn get_fan_control(&self) -> Dict {
        let (mode, value) = match *lock(&self.0.fan) {
            FanControl::Auto => ("auto", 0),
            FanControl::Duty { percent, .. } => ("duty", percent),
            FanControl::Rpm { rpm, .. } => ("rpm", rpm),
        };
        dict! { "mode" => mode, "value" => value }
    }

    async fn get_input(&self) -> Result<Dict, Error> {
        let fp = self.with_ec(|ec| Ok(ec::fp_led(ec))).await?;
        let state = lock(&self.0.state).clone();
        let (fp_percent, fp_level) = fp
            .as_ref()
            .map(|(p, l)| (*p as i32, l.clone()))
            .unwrap_or((-1, String::new()));
        Ok(dict! {
            "fpLedSupported" => fp.is_ok(),
            "fpLedPercent" => fp_percent,
            "fpLedLevel" => fp_level,
            "hapticIntensity" => state.haptic_intensity.map(|v| v as i32).unwrap_or(-1),
            "clickForce" => state.click_force.unwrap_or_default(),
            "kbdBacklightSupported" => backlight::supported(),
            "kbdBacklightTimeout" => state.kbd_backlight_timeout.unwrap_or(0) as i32,
        })
    }

    async fn get_ports(&self) -> Result<Vec<Dict>, Error> {
        self.with_ec(|ec| Ok(ec::ports(ec))).await
    }

    // ----- Battery ------------------------------------------------------

    async fn set_charge_limit(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        max: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_BATTERY).await?;
        let _guard = self.0.charge_limit_lock.lock().await;
        self.with_ec(move |ec| ec::set_charge_limit(ec, max))
            .await?;
        // An explicitly chosen limit replaces any pending override
        self.update_state(|s| {
            s.charge_limit = Some(max as u8);
            s.charge_limit_override = None;
        });
        Ok(())
    }

    /// Charge to 100% until the next boot, then go back to the current limit.
    async fn override_charge_limit(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_BATTERY).await?;
        let _guard = self.0.charge_limit_lock.lock().await;
        if lock(&self.0.state).charge_limit_override.is_some() {
            return Ok(());
        }
        let (_, max) = self.with_ec(ec::charge_limit).await?;
        if max >= 100 {
            return Err(Error::Failed("The charge limit is already 100%".into()));
        }
        self.with_ec(|ec| ec::set_charge_limit(ec, 100)).await?;
        self.update_state(|s| {
            s.charge_limit_override = Some(ChargeLimitOverride {
                restore_max: max,
                boot_id: state::boot_id(),
            })
        });
        Ok(())
    }

    /// End an override now instead of at the next boot.
    async fn cancel_charge_limit_override(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_BATTERY).await?;
        let _guard = self.0.charge_limit_lock.lock().await;
        let Some(o) = lock(&self.0.state).charge_limit_override.clone() else {
            return Ok(());
        };
        let max = o.restore_max as i32;
        self.with_ec(move |ec| ec::set_charge_limit(ec, max))
            .await?;
        self.update_state(|s| {
            s.charge_limit = Some(o.restore_max);
            s.charge_limit_override = None;
        });
        Ok(())
    }

    /// `rate` in C (1.0 removes the limit); `soc` < 0 applies it at any battery level.
    async fn set_charge_rate_limit(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        rate: f64,
        soc: f64,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_BATTERY).await?;
        let soc = (soc >= 0.0).then_some(soc);
        self.with_ec(move |ec| ec::set_charge_rate_limit(ec, rate, soc))
            .await?;
        self.update_state(|s| {
            s.charge_rate_limit = Some(rate);
            s.charge_rate_soc = soc;
        });
        Ok(())
    }

    /// Replace the charge schedule, then apply the change in effect now.
    /// Entries as `GetChargeSchedule` returns them.
    async fn set_charge_schedule(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        enabled: bool,
        entries: Vec<Dict>,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_BATTERY).await?;
        let entries = entries
            .iter()
            .map(schedule::parse_entry)
            .collect::<Result<Vec<_>, _>>()
            .map_err(Error::Failed)?;
        schedule::validate(enabled, &entries).map_err(Error::Failed)?;
        self.update_state(|s| {
            s.charge_schedule = Schedule {
                enabled,
                entries,
                applied_until: None,
            };
        });
        let due = self.take_scheduled_changes();
        self.apply_scheduled_changes(due).await;
        // The task may be waiting for a change that's no longer scheduled
        self.0.schedule_changed.notify_one();
        Ok(())
    }

    // ----- Fans ---------------------------------------------------------

    /// `fan` < 0 applies to all fans.
    async fn set_fan_duty(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        fan: i32,
        percent: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_FAN).await?;
        self.set_fan(FanControl::Duty { fan, percent }, move |ec| {
            ec::set_fan_duty(ec, fan, percent)
        })
        .await
    }

    async fn set_fan_rpm(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        fan: i32,
        rpm: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_FAN).await?;
        self.set_fan(FanControl::Rpm { fan, rpm }, move |ec| {
            ec::set_fan_rpm(ec, fan, rpm)
        })
        .await
    }

    async fn set_auto_fan(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        fan: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_FAN).await?;
        self.set_fan(FanControl::Auto, move |ec| ec::set_auto_fan(ec, fan))
            .await
    }

    // ----- Input & lighting ---------------------------------------------

    async fn set_fp_led_level(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        level: String,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_INPUT).await?;
        self.with_ec(move |ec| ec::set_fp_led_level(ec, &level))
            .await
    }

    async fn set_haptic_intensity(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        value: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_INPUT).await?;
        let _guard = self.0.touchpad_lock.lock().await;
        blocking(move || ec::set_haptic_intensity(value)).await?;
        self.update_state(|s| s.haptic_intensity = Some(value as u8));
        Ok(())
    }

    async fn set_click_force(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        force: String,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_INPUT).await?;
        let _guard = self.0.touchpad_lock.lock().await;
        let f = force.clone();
        blocking(move || ec::set_click_force(&f)).await?;
        self.update_state(|s| s.click_force = Some(force));
        Ok(())
    }

    /// Turn the keyboard backlight off after `seconds` without input; 0 never does.
    async fn set_keyboard_backlight_timeout(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &Connection,
        seconds: i32,
    ) -> Result<(), Error> {
        self.authorize(conn, &hdr, polkit::ACTION_INPUT).await?;
        let seconds = u32::try_from(seconds).unwrap_or(u32::MAX);
        if seconds != 0 {
            if !backlight::TIMEOUT_RANGE.contains(&seconds) {
                return Err(Error::Failed(format!(
                    "Timeout must be between {} and {} seconds",
                    backlight::TIMEOUT_RANGE.start(),
                    backlight::TIMEOUT_RANGE.end()
                )));
            }
            if !backlight::supported() {
                return Err(Error::Failed("No keyboard backlight found".into()));
            }
        }
        self.update_state(|s| s.kbd_backlight_timeout = Some(seconds));
        self.0.backlight_timeout.send_replace(seconds);
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let daemon = Daemon::new();

    // Claim the name first so D-Bus activated clients don't wait on re-applying;
    // EC access is serialized anyway
    let conn = zbus::connection::Builder::system()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, daemon.clone())?
        .build()
        .await?;
    log::info!("Serving {BUS_NAME} at {OBJECT_PATH}");

    // Re-applies at startup and after every resume
    let sleep = tokio::spawn(sleep::run(daemon.clone(), conn.clone()));
    let schedule = tokio::spawn(schedule::run(daemon.clone()));
    let backlight = tokio::spawn(backlight::run(daemon.clone()));

    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }

    // Stop any re-apply in progress, and don't start one while shutting down
    sleep.abort();
    let _ = sleep.await;
    schedule.abort();
    let _ = schedule.await;
    daemon.restore_auto_fan().await;
    // Stop a fade in progress before putting the brightness back
    backlight.abort();
    let _ = backlight.await;
    backlight::wake(&daemon).await;
    Ok(())
}
