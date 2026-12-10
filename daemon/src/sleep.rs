// SPDX-License-Identifier: GPL-3.0-or-later
//! Re-applies remembered settings after the system wakes up. Resuming from
//! hibernation goes through the BIOS, which resets the charge limit just like
//! a boot does, but the daemon keeps running and would never notice.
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
    if let Err(e) = watch(&daemon, &conn).await {
        log::warn!("Settings won't be re-applied after resume: {e}");
    }
}

async fn watch(daemon: &Daemon, conn: &Connection) -> zbus::Result<()> {
    let mut signals = Login1ManagerProxy::new(conn)
        .await?
        .receive_prepare_for_sleep()
        .await?;
    while let Some(signal) = signals.next().await {
        if !signal.args()?.start {
            log::info!("Resumed from sleep, re-applying settings");
            daemon.reapply().await;
        }
    }
    Ok(())
}
