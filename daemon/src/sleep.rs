// SPDX-License-Identifier: GPL-3.0-or-later
//! Re-applies remembered settings at startup and after the system wakes up.
//! Resuming from hibernation goes through the BIOS, which resets the charge
//! limit just like a boot does, but the daemon keeps running and would never
//! notice.
//!
//! logind's `PrepareForSleep` doesn't say which kind of sleep it was, so we
//! re-apply after every resume. That's harmless after a plain suspend.

use futures_lite::StreamExt;
use zbus::Connection;

use crate::Daemon;

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1",
    gen_blocking = false
)]
trait Login1Manager {
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

pub async fn run(daemon: Daemon, conn: Connection) {
    // Subscribe before the startup re-apply so a resume in between isn't missed
    let signals = subscribe(&conn)
        .await
        .inspect_err(|e| log::warn!("Settings won't be re-applied after resume: {e}"))
        .ok();
    daemon.reapply().await;
    let Some(mut signals) = signals else { return };
    while let Some(signal) = signals.next().await {
        match signal.args() {
            Ok(args) if !args.start => {
                log::info!("Resumed from sleep, re-applying settings");
                daemon.reapply().await;
            }
            Ok(_) => {}
            Err(e) => log::warn!("Ignoring malformed PrepareForSleep signal: {e}"),
        }
    }
    log::warn!("Stopped receiving PrepareForSleep, settings won't be re-applied after resume");
}

async fn subscribe(conn: &Connection) -> zbus::Result<PrepareForSleepStream> {
    // Only the signal is needed, so skip fetching logind's properties
    Login1ManagerProxy::builder(conn)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?
        .receive_prepare_for_sleep()
        .await
}
