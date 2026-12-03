// System readouts: memory usage and network connection type.
// Memory is a cheap call, polled every 2 seconds. The network type takes
// about 1 ms to read (GetAdaptersAddresses), so it's read again only when
// Windows reports a network change, and every 30 seconds as a fallback.

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{BOOLEAN, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, NotifyIpInterfaceChange, NotifyRouteChange2, GET_ADAPTERS_ADDRESSES_FLAGS,
    IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_ROW2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
};
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(Clone, Copy, Default)]
pub struct Memory {
    pub used_gb: f64,
    pub total_gb: f64,
}

pub fn memory() -> Memory {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return Memory::default();
    }
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let total = m.ullTotalPhys as f64;
    let used = (m.ullTotalPhys - m.ullAvailPhys) as f64;
    Memory {
        used_gb: used / GB,
        total_gb: total / GB,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Wifi,
    Ethernet,
    Other,
    Offline,
}

const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_OPER_STATUS_UP: i32 = 1;
const ERROR_BUFFER_OVERFLOW: u32 = 111;
// GAA_FLAG_SKIP_ANYCAST | SKIP_MULTICAST | SKIP_DNS_SERVER | INCLUDE_GATEWAYS
const GAA_FLAGS: u32 = 0x0002 | 0x0004 | 0x0008 | 0x0080;

/// Network changes Windows has reported (counted on Windows' own threads).
static CHANGES: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn on_interface_change(_: *const core::ffi::c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "system" fn on_route_change(_: *const core::ffi::c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// Ask Windows to report interface changes (an adapter going up or down)
/// and route changes (a default gateway arriving or leaving). Once per
/// process; the registrations last until betterUI exits. False if either
/// failed, and then the network is simply read every time.
fn watching() -> bool {
    static WATCHING: OnceLock<bool> = OnceLock::new();
    *WATCHING.get_or_init(|| unsafe {
        let (mut a, mut b) = (HANDLE::default(), HANDLE::default());
        let ok = NotifyIpInterfaceChange(AF_UNSPEC, Some(on_interface_change), None, BOOLEAN(0), &mut a).0 == 0
            && NotifyRouteChange2(AF_UNSPEC, Some(on_route_change), std::ptr::null(), BOOLEAN(0), &mut b).0 == 0;
        if !ok {
            crate::log::write("network change notifications unavailable; reading the network every 2 s");
        }
        ok
    })
}

/// How the PC is connected, re-read only when needed: after Windows
/// reported a change (and for 5 s after, while addresses and the gateway
/// settle), every 30 s as a fallback, or every time if changes can't be
/// watched. Called from the UI thread.
pub fn network() -> Network {
    struct Seen {
        value: Network,
        read_at: Instant,
        changes: u32,
        settle_until: Instant,
    }
    thread_local! {
        static SEEN: Cell<Option<Seen>> = const { Cell::new(None) };
    }
    let watching = watching();
    let now = Instant::now();
    let changes = CHANGES.load(Ordering::Relaxed);
    let mut seen = SEEN.take();
    if let Some(s) = seen.as_mut() {
        if s.changes != changes {
            s.changes = changes;
            s.settle_until = now + Duration::from_secs(5);
        }
    }
    let due = match &seen {
        None => true,
        Some(s) => !watching || now < s.settle_until || now.duration_since(s.read_at) >= Duration::from_secs(30),
    };
    if due {
        let value = read_network();
        let settle_until = seen.as_ref().map(|s| s.settle_until).unwrap_or(now);
        seen = Some(Seen { value, read_at: now, changes, settle_until });
    }
    let value = seen.as_ref().map(|s| s.value).unwrap_or(Network::Offline);
    SEEN.set(seen);
    value
}

/// How the PC is connected to the internet: an adapter that is up and has a
/// default gateway. Wi-Fi/Ethernet win over virtual adapters (VPNs, Hyper-V).
fn read_network() -> Network {
    let mut size: u32 = 16 * 1024;
    for _ in 0..3 {
        // u64 storage keeps the buffer 8-byte aligned for the struct.
        let mut buf: Vec<u64> = vec![0; (size as usize / 8) + 1];
        let ptr = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                GET_ADAPTERS_ADDRESSES_FLAGS(GAA_FLAGS),
                None,
                Some(ptr),
                &mut size,
            )
        };
        if rc == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if rc != 0 {
            return Network::Offline;
        }
        let mut best = Network::Offline;
        let mut cur = ptr as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = unsafe { &*cur };
            if a.OperStatus.0 == IF_OPER_STATUS_UP && !a.FirstGatewayAddress.is_null() {
                match a.IfType {
                    IF_TYPE_ETHERNET_CSMACD => return Network::Ethernet,
                    IF_TYPE_IEEE80211 => best = Network::Wifi,
                    _ => {
                        if best == Network::Offline {
                            best = Network::Other;
                        }
                    }
                }
            }
            cur = a.Next;
        }
        return best;
    }
    Network::Offline
}
