//! A stand-in for the systemd user manager's D-Bus interface, for
//! `tools/verify-login-wait.sh` (a real user manager cannot run in a test
//! container). It serves the part `sonolux daemon --wait-for-display` uses,
//! behaving as systemd does (src/core/dbus-manager.c):
//!
//! * `Environment` (as): the manager's environment, `KEY=value` entries;
//! * `SetEnvironment(as)`: what a desktop calls to publish its display. Like
//!   systemd, it sends no signal;
//! * `Subscribe()` / `Unsubscribe()`;
//! * `StartUnit(s name, s mode) -> o`: finishes a job at once and emits
//!   `JobRemoved(u id, o job, s unit, s result)`, as a desktop starting its
//!   units makes systemd do.
//!
//! ```sh
//! cargo run -p sonolux --example fake_systemd -- PATH=/usr/bin HOME=/tmp
//! ```
//!
//! The initial environment comes from the arguments. It prints `READY` once
//! the name `org.freedesktop.systemd1` is owned on the session bus.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};

struct Manager {
    environment: Mutex<Vec<String>>,
    next_job: AtomicU32,
}

#[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
impl Manager {
    #[zbus(property)]
    fn environment(&self) -> Vec<String> {
        self.environment.lock().map(|e| e.clone()).unwrap_or_default()
    }

    fn set_environment(&self, assignments: Vec<String>) {
        if let Ok(mut env) = self.environment.lock() {
            for a in assignments {
                let key = a.split('=').next().unwrap_or_default().to_owned();
                env.retain(|e| e.split('=').next() != Some(key.as_str()));
                env.push(a);
            }
        }
    }

    fn subscribe(&self) {}

    fn unsubscribe(&self) {}

    async fn start_unit(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        name: String,
        _mode: String,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let id = self.next_job.fetch_add(1, Ordering::Relaxed);
        let path = format!("/org/freedesktop/systemd1/job/{id}");
        let job = ObjectPath::try_from(path.as_str()).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Self::job_removed(&emitter, id, job.clone(), &name, "done")
            .await
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(job.into())
    }

    #[zbus(signal)]
    async fn job_removed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        job: ObjectPath<'_>,
        unit: &str,
        result: &str,
    ) -> zbus::Result<()>;
}

fn main() -> zbus::Result<()> {
    let manager =
        Manager { environment: Mutex::new(std::env::args().skip(1).collect()), next_job: AtomicU32::new(1) };
    let _conn = zbus::blocking::connection::Builder::session()?
        .name("org.freedesktop.systemd1")?
        .serve_at("/org/freedesktop/systemd1", manager)?
        .build()?;
    println!("READY");
    loop {
        std::thread::park();
    }
}
