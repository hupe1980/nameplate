//! Whether a daemon is alive, and whether it is ready: not the same question.
//!
//! Readiness is a set of named dependencies, each reporting for itself, and a daemon is
//! ready when all of them are up. Beside them, named facts for the operator
//! ([`Readiness::inform`]: a backlog, a lag) show on `/readyz` without deciding it. A daemon that declared none is not ready: an empty
//! set is a daemon that has not said what it needs, the state to fail in. Liveness
//! answers only whether the runtime still schedules, because anything more makes a
//! restart the cure for a database being down.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

/// What one dependency says about itself.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Probe {
    /// It is there.
    Up,
    /// It is not, and this is why.
    Down {
        /// What an operator needs to read.
        reason: String,
    },
}

impl Probe {
    /// A dependency that is down, with a reason.
    #[must_use]
    pub fn down(reason: impl Into<String>) -> Self {
        Self::Down { reason: reason.into() }
    }

    /// Whether it is up.
    #[must_use]
    pub const fn is_up(&self) -> bool {
        matches!(self, Self::Up)
    }
}

/// The dependencies a daemon needs before it may take traffic.
///
/// Cheap to clone and safe to share: a handler reads it, a background task that
/// reconnects something writes it.
#[derive(Debug, Clone, Default)]
pub struct Readiness {
    probes: Arc<RwLock<BTreeMap<String, Probe>>>,
    info: Arc<RwLock<BTreeMap<String, serde_json::Value>>>,
}

impl Readiness {
    /// A daemon that has not said what it needs.
    ///
    /// Not ready. See the module documentation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare a dependency, initially down.
    ///
    /// Declared rather than discovered, so `/readyz` lists what a daemon waits for
    /// while it waits.
    #[must_use]
    pub fn expecting(self, name: impl Into<String>) -> Self {
        self.set(name, Probe::down("not started"));
        self
    }

    /// Report on a dependency.
    pub fn set(&self, name: impl Into<String>, probe: Probe) {
        // A poisoned lock guards a map of statuses; a daemon that answered a panic
        // elsewhere by staying unready for good would turn one fault into an outage.
        let mut probes = self.probes.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        probes.insert(name.into(), probe);
    }

    /// Mark a dependency up.
    pub fn up(&self, name: impl Into<String>) {
        self.set(name, Probe::Up);
    }

    /// Whether every declared dependency is up, and at least one was declared.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        let probes = self.probes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        !probes.is_empty() && probes.values().all(Probe::is_up)
    }

    /// Every dependency and what it says, in name order.
    #[must_use]
    pub fn report(&self) -> Vec<(String, Probe)> {
        let probes = self.probes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        probes.iter().map(|(name, probe)| (name.clone(), probe.clone())).collect()
    }

    /// Report something an operator should see on `/readyz` that does not decide
    /// readiness: a subsystem whose slowness must not take the daemon out of rotation.
    pub fn inform(&self, name: impl Into<String>, value: serde_json::Value) {
        let mut info = self.info.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        info.insert(name.into(), value);
    }

    /// Everything [`Readiness::inform`] was told, in name order.
    #[must_use]
    pub fn info(&self) -> Vec<(String, serde_json::Value)> {
        let info = self.info.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        info.iter().map(|(name, value)| (name.clone(), value.clone())).collect()
    }

    /// The reasons a daemon is not ready, for a log line and for the endpoint's
    /// body.
    #[must_use]
    pub fn blockers(&self) -> Vec<String> {
        self.report()
            .into_iter()
            .filter_map(|(name, probe)| match probe {
                Probe::Up => None,
                Probe::Down { reason } => Some(format!("{name}: {reason}")),
            })
            .collect()
    }
}

/// A daemon's own name and version, as they appear in its logs and on its
/// health endpoint.
///
/// Taken from the calling crate rather than typed out, because a version string
/// that has to be remembered is one that is wrong after the first release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// The daemon's name.
    pub name: &'static str,
    /// Its version.
    pub version: &'static str,
}

impl Identity {
    /// A name and a version.
    #[must_use]
    pub const fn new(name: &'static str, version: &'static str) -> Self {
        Self { name, version }
    }
}

/// The [`Identity`] of the crate this macro is expanded in.
///
/// ```
/// let me = nameplate_service::identity!();
/// assert_eq!(me.name, "nameplate-service");
/// ```
#[macro_export]
macro_rules! identity {
    () => {
        $crate::health::Identity::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
    };
}

/// How long [`probe`] waits for the answer.
pub const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Ask the operations listener at `addr` whether the daemon is ready: `GET /readyz` over a
/// plain connection, `Ok` on `200`. An unspecified address (`0.0.0.0`, `::`) is asked on
/// loopback. A distroless image has no HTTP client, so the daemon probes itself with this.
///
/// # Errors
///
/// No connection, no answer within [`PROBE_TIMEOUT`], or another status; in German.
pub async fn probe(addr: std::net::SocketAddr) -> Result<(), String> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut addr = addr;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    let ask = async {
        let mut c = tokio::net::TcpStream::connect(addr).await.map_err(|e| format!("{addr}: {e}"))?;
        c.write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .map_err(|e| format!("{addr}: {e}"))?;
        let mut head = [0u8; 64];
        let n = c.read(&mut head).await.map_err(|e| format!("{addr}: {e}"))?;
        let line = String::from_utf8_lossy(&head[..n]);
        match line.split_whitespace().nth(1) {
            Some("200") => Ok(()),
            Some(code) => Err(format!("{addr}/readyz antwortet {code}: nicht bereit.")),
            None => Err(format!("{addr}/readyz antwortet nicht mit HTTP.")),
        }
    };
    tokio::time::timeout(PROBE_TIMEOUT, ask)
        .await
        .map_err(|_| format!("{addr}/readyz antwortet nicht binnen {} s.", PROBE_TIMEOUT.as_secs()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_has_declared_nothing_is_not_ready() {
        assert!(!Readiness::new().is_ready());
    }

    #[test]
    fn readiness_waits_for_every_dependency_and_says_which() {
        let readiness = Readiness::new().expecting("postgres").expecting("schema");

        assert!(!readiness.is_ready());
        assert_eq!(
            readiness.blockers(),
            vec!["postgres: not started".to_owned(), "schema: not started".to_owned()],
            "the surface lists what it is waiting for while it waits"
        );

        readiness.up("postgres");
        assert!(!readiness.is_ready(), "one is not all");
        assert_eq!(readiness.blockers(), vec!["schema: not started".to_owned()]);

        readiness.up("schema");
        assert!(readiness.is_ready());
        assert_eq!(readiness.blockers(), Vec::<String>::new());
    }

    #[test]
    fn a_dependency_that_goes_down_takes_readiness_with_it() {
        // A probe, not a flag: a daemon whose database went away stops taking
        // traffic instead of keeping the answer it had at boot.
        let readiness = Readiness::new().expecting("postgres");
        readiness.up("postgres");
        assert!(readiness.is_ready());

        readiness.set("postgres", Probe::down("connection refused"));
        assert!(!readiness.is_ready());
        assert_eq!(readiness.blockers(), vec!["postgres: connection refused".to_owned()]);
    }

    #[test]
    fn information_is_reported_and_never_decides_readiness() {
        let readiness = Readiness::new().expecting("postgres");
        readiness.up("postgres");
        readiness.inform("webhook", serde_json::json!({"pending": 12}));
        assert!(readiness.is_ready());
        assert_eq!(readiness.info(), vec![("webhook".to_owned(), serde_json::json!({"pending": 12}))]);
        assert!(!Readiness::new().is_ready(), "information is not a dependency");
    }

    #[test]
    fn a_report_is_in_name_order_so_two_readings_can_be_diffed() {
        let readiness = Readiness::new().expecting("zeta").expecting("alpha");
        let names: Vec<String> = readiness.report().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, vec!["alpha".to_owned(), "zeta".to_owned()]);
    }

    #[tokio::test]
    async fn the_probe_reads_readyz() {
        use crate::serve::Server;
        use crate::shutdown::Shutdown;
        for (ready, ok) in [(true, true), (false, false)] {
            let readiness = Readiness::new().expecting("db");
            if ready {
                readiness.up("db");
            }
            let ops = Server::new(crate::identity!(), readiness, Shutdown::new()).ops_router();
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let mut at = l.local_addr().expect("addr");
            tokio::spawn(async move { axum::serve(l, ops).await });
            at.set_ip(std::net::Ipv4Addr::UNSPECIFIED.into());
            assert_eq!(probe(at).await.is_ok(), ok, "ready {ready}");
        }
        let free =
            tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind").local_addr().expect("addr");
        assert!(probe(free).await.is_err(), "nothing listens");
    }
}
