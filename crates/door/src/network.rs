//! What a job may reach on the network, what a run did there, and the box's certificate.

use serde::{Deserialize, Serialize};

use crate::Secret;

/// How much one run of a job may send and fetch together, in bytes, unless an
/// Owner set another limit (50 MB).
pub const DEFAULT_EGRESS_MAX_BYTES: u64 = 50 * 1024 * 1024;

/// The same for a job that is kept running, whose run lasts for up to
/// [`crate::KEPT_LIMIT`]. A box's assistant used up 50 MB by fetching a repository,
/// and could then reach nothing until its run ended (2026-12-24).
pub const KEPT_EGRESS_MAX_BYTES: u64 = 500 * 1024 * 1024;

/// What follows a site's name among a run's refusals when the site would
/// protect what is sent only in the older way (TLS 1.2), which the job is not
/// allowed.
pub const OLDER_REFUSED: &str = " (TLS 1.2 refused)";

/// Whether a site's name or address is one in the office, not on the
/// Internet: an address, a name ending in `.local`, or a name of one word.
#[must_use]
pub fn in_the_office(site: &str) -> bool {
    let site = site.trim().to_ascii_lowercase();
    if site.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let rest = site.strip_prefix("*.").unwrap_or(&site);
    rest == "local" || rest.ends_with(".local") || !rest.contains('.')
}

/// What a job may reach on the network.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgressPolicy {
    /// Allowed destination hostnames (or RFC1918 addresses when `allow_lan` is true).
    /// Empty means the job has no network access.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Maximum outbound and inbound bytes allowed per run, if set.
    #[serde(default)]
    pub max_bytes: Option<u64>,
    /// Whether an Owner approved reaching RFC1918 addresses on the local network.
    #[serde(default)]
    pub allow_lan: bool,
    /// Whether an Owner approved falling back to TLS 1.2 when a site lacks TLS 1.3.
    #[serde(default)]
    pub allow_tls12: bool,
}

/// Outbound traffic counted for one destination host during a job run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostTraffic {
    /// The destination hostname.
    pub host: String,
    /// Number of allowed requests or tunnels opened.
    pub requests: u32,
    /// Bytes sent to the upstream host.
    pub bytes_sent: u64,
    /// Bytes received from the upstream host.
    pub bytes_received: u64,
}

/// The name under which the sites of a run are counted together, when it
/// reached more than are kept each by name.
pub const OTHER_SITES: &str = "other sites";

/// What one run of a job did on the network, as the box counted it: the
/// job has no hand in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgressSummary {
    /// Per-host traffic counts for allowed requests.
    #[serde(default)]
    pub allowed: Vec<HostTraffic>,
    /// What it asked for and was refused, each with why.
    #[serde(default)]
    pub blocked: Vec<String>,
}

impl EgressSummary {
    /// Whether the run asked for nothing on the network.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.allowed.is_empty() && self.blocked.is_empty()
    }
}

/// A certificate for one name, and its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    /// The name a browser asks for, such as `pipeos.local`.
    pub name: String,
    /// The certificate and the authority that signed it, PEM text.
    pub certificate: String,
    /// The certificate's key, PEM text.
    pub key: Secret,
}
