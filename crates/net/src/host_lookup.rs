//! `engine/shared/host_lookup.{h,cpp}`: `CHostLookup`, a job resolving one
//! hostname with [`net_host_lookup`].

use renet_shared::str::copy_trunc_str as str_copy_string;

use crate::addr::{HostLookupError, NETADDR_ZEROED, NetAddr, net_host_lookup};

/// `CHostLookup`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostLookup {
    hostname: String,
    nettype: u32,
    result: Option<Result<NetAddr, HostLookupError>>,
}

impl HostLookup {
    /// The hostname is truncated to 127 bytes like `m_aHostname[128]`.
    pub fn new(hostname: &str, nettype: u32) -> Self {
        HostLookup {
            hostname: str_copy_string(hostname, 128),
            nettype,
            result: None,
        }
    }

    /// `Run` (blocking).
    pub fn run(&mut self) {
        self.result = Some(net_host_lookup(&self.hostname, self.nettype));
    }

    /// Runs the lookup on its own thread (what the job pool does upstream).
    pub fn spawn(mut self) -> std::thread::JoinHandle<HostLookup> {
        std::thread::spawn(move || {
            self.run();
            self
        })
    }

    /// `Result`: `0` on success, `-1` on failure or before `run`.
    pub fn result(&self) -> i32 {
        match self.result {
            Some(Ok(_)) => 0,
            _ => -1,
        }
    }

    /// `Hostname`.
    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    /// `Nettype`.
    pub fn nettype(&self) -> u32 {
        self.nettype
    }

    /// `Addr`: the resolved address (zeroed when the lookup failed).
    pub fn addr(&self) -> NetAddr {
        match self.result {
            Some(Ok(a)) => a,
            _ => NETADDR_ZEROED,
        }
    }
}
