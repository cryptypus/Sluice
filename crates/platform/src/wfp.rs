//! The Windows Filtering Platform, user-mode API.
//!
//! Every session that adds filters is dynamic: Windows deletes the filters
//! when the session ends, also when the process is killed. Nothing here can
//! create a persistent or boot-time filter.

use crate::error::{Error, Result, check};
use crate::handle::wide;
use crate::paths::blob_text;
use sluice_core::plan::FilterSpec;
use sluice_core::{Direction, PortRange};
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows::Win32::System::Rpc::RPC_C_AUTHN_WINNT;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::core::{GUID, PWSTR};

/// Everything we add to WFP carries this provider, so it can be found again.
pub const PROVIDER: GUID = GUID::from_u128(0x5c1f3a52_8d0e_4b6b_9a37_2f64c1d7e0a1);
pub const SUBLAYER: GUID = GUID::from_u128(0x5c1f3a52_8d0e_4b6b_9a37_2f64c1d7e0a2);

const FWP_E_FILTER_NOT_FOUND: u32 = 0x8032_0003;
const FWP_E_PROVIDER_NOT_FOUND: u32 = 0x8032_0005;
const FWP_E_SUBLAYER_NOT_FOUND: u32 = 0x8032_0007;

/// A filter in Windows that belongs to our provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedFilter {
    pub id: u64,
    pub name: String,
}

/// An attempt that one of the filters in the system blocked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub filter: u64,
    pub app: String,
    pub remote: IpAddr,
    pub remote_port: u16,
    pub local_port: u16,
    pub protocol: u8,
}

struct Listener {
    /// Windows replays older events to a new subscriber. We do not want them.
    since: u64,
    callback: Box<dyn Fn(Blocked) + Send + Sync>,
}

pub struct Session {
    engine: HANDLE,
    subscription: HANDLE,
    // Owned by us, borrowed by WFP while the subscription is open.
    callback: *mut Listener,
}

// SAFETY: the engine handle is an RPC context handle usable from any thread,
// and the callback is Send + Sync.
unsafe impl Send for Session {}

impl Session {
    /// Opens a session whose filters vanish with it.
    pub fn dynamic() -> Result<Self> {
        Self::open(FWPM_SESSION_FLAG_DYNAMIC)
    }

    /// Opens a session that can delete the filters of other sessions. It is
    /// used by the rescue path only and offers no way to add filters.
    fn cleanup() -> Result<Self> {
        Self::open(0)
    }

    fn open(flags: u32) -> Result<Self> {
        let mut name = wide("Sluice");
        let session = FWPM_SESSION0 {
            displayData: FWPM_DISPLAY_DATA0 { name: PWSTR(name.as_mut_ptr()), description: PWSTR::null() },
            flags,
            txnWaitTimeoutInMSec: 10_000,
            ..Default::default()
        };
        let mut engine = HANDLE::default();
        // SAFETY: `session` and the name it points to outlive the call.
        let code = unsafe { FwpmEngineOpen0(None, RPC_C_AUTHN_WINNT, None, Some(&session), &mut engine) };
        check("Could not open the Windows Filtering Platform", code)?;
        Ok(Session { engine, subscription: HANDLE::default(), callback: std::ptr::null_mut() })
    }

    /// Runs `work` in one transaction: all of it takes effect, or none.
    fn transaction<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        // SAFETY: the engine handle is open.
        check("Could not start a filter change", unsafe { FwpmTransactionBegin0(self.engine, 0) })?;
        let done = work().and_then(|value| {
            // SAFETY: as above, with a transaction in progress.
            check("Could not finish the filter change", unsafe { FwpmTransactionCommit0(self.engine) })?;
            Ok(value)
        });
        if done.is_err() {
            // SAFETY: as above. If the commit failed there may be nothing left
            // to abort, which is harmless.
            unsafe { FwpmTransactionAbort0(self.engine) };
        }
        done
    }

    /// Registers our provider and sublayer in this session.
    pub fn register(&self) -> Result<()> {
        let mut name = wide("Sluice");
        let mut text = wide("Sluice firewall. Filters disappear when its service stops.");
        let display = FWPM_DISPLAY_DATA0 { name: PWSTR(name.as_mut_ptr()), description: PWSTR(text.as_mut_ptr()) };
        let mut key = PROVIDER;
        self.transaction(|| {
            let provider = FWPM_PROVIDER0 { providerKey: PROVIDER, displayData: display, ..Default::default() };
            // SAFETY: the structure and its texts outlive the call.
            check("Could not register with the filtering platform", unsafe { FwpmProviderAdd0(self.engine, &provider, None) })?;
            let sublayer = FWPM_SUBLAYER0 {
                subLayerKey: SUBLAYER,
                displayData: display,
                providerKey: &mut key,
                weight: 0x8000,
                ..Default::default()
            };
            // SAFETY: as above; `key` outlives the call.
            check("Could not add the filter group", unsafe { FwpmSubLayerAdd0(self.engine, &sublayer, None) })
        })
    }

    /// Removes and adds filters in one transaction. Returns the new ids in the
    /// order of `add`.
    pub fn change(&self, remove: &[u64], add: &[&FilterSpec]) -> Result<Vec<u64>> {
        self.transaction(|| {
            for id in remove {
                // SAFETY: the engine handle is open.
                let code = unsafe { FwpmFilterDeleteById0(self.engine, *id) };
                // Somebody ran the rescue tool: already gone is fine.
                if code != FWP_E_FILTER_NOT_FOUND {
                    check("Could not remove a filter", code)?;
                }
            }
            add.iter().map(|spec| self.add(spec)).collect()
        })
    }

    fn add(&self, spec: &FilterSpec) -> Result<u64> {
        // Windows reads every pointer below during the call only, so all of the
        // memory they point to lives in `parts` until then.
        let mut parts = Parts::default();
        let mut conditions = conditions(spec, &mut parts);
        let mut name = wide(if spec.permit { "Sluice allow" } else { "Sluice block" });
        let mut key = PROVIDER;
        let mut weight = spec.weight;
        let mut filter = FWPM_FILTER0 {
            displayData: FWPM_DISPLAY_DATA0 { name: PWSTR(name.as_mut_ptr()), description: PWSTR::null() },
            providerKey: &mut key,
            layerKey: layer(spec.direction, spec.v6),
            subLayerKey: SUBLAYER,
            numFilterConditions: conditions.len() as u32,
            filterCondition: conditions.as_mut_ptr(),
            ..Default::default()
        };
        filter.weight.r#type = FWP_UINT64;
        filter.weight.Anonymous.uint64 = &mut weight;
        // A filter's block is final by default. A permit only says that we have
        // no objection: Windows Firewall can still block.
        filter.action.r#type = if spec.permit { FWP_ACTION_PERMIT } else { FWP_ACTION_BLOCK };
        let mut id = 0;
        // SAFETY: the filter and everything it points to are alive (see above).
        check("Could not add a filter", unsafe { FwpmFilterAdd0(self.engine, &filter, None, Some(&mut id)) })?;
        Ok(id)
    }

    /// Calls `callback` on a WFP thread for every blocked connection attempt
    /// in the system, whoever blocked it. Can be called once per session.
    pub fn on_blocked(&mut self, callback: impl Fn(Blocked) + Send + Sync + 'static) -> Result<()> {
        assert!(self.callback.is_null(), "already subscribed");
        // SAFETY: no preconditions.
        let since = filetime(unsafe { GetSystemTimePreciseAsFileTime() });
        let boxed = Box::into_raw(Box::new(Listener { since, callback: Box::new(callback) }));
        let subscription = FWPM_NET_EVENT_SUBSCRIPTION0::default();
        // SAFETY: `boxed` stays alive until the subscription is closed in Drop.
        // A null template means all events.
        let code = unsafe {
            FwpmNetEventSubscribe4(self.engine, &subscription, Some(on_event), Some(boxed as *const c_void), &mut self.subscription)
        };
        if let Err(e) = check("Could not listen for blocked connections", code) {
            // SAFETY: WFP refused the subscription, so nobody else has it.
            drop(unsafe { Box::from_raw(boxed) });
            return Err(e);
        }
        self.callback = boxed;
        Ok(())
    }

    /// Every filter in the system that belongs to our provider.
    pub fn ours(&self) -> Result<Vec<OwnedFilter>> {
        let mut found = Vec::new();
        for layer in LAYERS {
            let mut provider = PROVIDER;
            let template = FWPM_FILTER_ENUM_TEMPLATE0 {
                providerKey: &mut provider,
                layerKey: layer,
                enumType: FWP_FILTER_ENUM_OVERLAPPING,
                flags: FWP_FILTER_ENUM_FLAG_INCLUDE_BOOTTIME | FWP_FILTER_ENUM_FLAG_INCLUDE_DISABLED,
                actionMask: 0xFFFF_FFFF,
                ..Default::default()
            };
            let mut cursor = HANDLE::default();
            // SAFETY: the template outlives the call.
            let code = unsafe { FwpmFilterCreateEnumHandle0(self.engine, Some(&template), &mut cursor) };
            check("Could not list the filters", code)?;
            let result = self.read_filters(cursor, &mut found);
            // SAFETY: the cursor came from the call above.
            unsafe { FwpmFilterDestroyEnumHandle0(self.engine, cursor) };
            result?;
        }
        Ok(found)
    }

    fn read_filters(&self, cursor: HANDLE, found: &mut Vec<OwnedFilter>) -> Result<()> {
        const PAGE: u32 = 256;
        loop {
            let mut entries: *mut *mut FWPM_FILTER0 = std::ptr::null_mut();
            let mut count = 0;
            // SAFETY: valid out pointers and an open cursor.
            let code = unsafe { FwpmFilterEnum0(self.engine, cursor, PAGE, &mut entries, &mut count) };
            check("Could not list the filters", code)?;
            if !entries.is_null() {
                // SAFETY: WFP returned `count` valid pointers.
                for entry in unsafe { std::slice::from_raw_parts(entries, count as usize) } {
                    // SAFETY: each entry is valid until freed below.
                    let filter = unsafe { &**entry };
                    // SAFETY: null or a zero-terminated text owned by the entry.
                    let name = unsafe { filter.displayData.name.to_string() }.unwrap_or_default();
                    // SAFETY: null or a pointer into the entry.
                    if unsafe { filter.providerKey.as_ref() } == Some(&PROVIDER) {
                        found.push(OwnedFilter { id: filter.filterId, name });
                    }
                }
                // SAFETY: allocated by WFP, not used afterwards.
                unsafe { FwpmFreeMemory0(&mut entries as *mut _ as *mut *mut c_void) };
            }
            if count < PAGE {
                return Ok(());
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: closing waits for a running callback, after which WFP no
        // longer uses the box.
        unsafe {
            if !self.callback.is_null() {
                FwpmNetEventUnsubscribe0(self.engine, self.subscription);
            }
            FwpmEngineClose0(self.engine);
            if !self.callback.is_null() {
                drop(Box::from_raw(self.callback));
            }
        }
    }
}

/// Deletes every filter, the sublayer and the provider that belong to us, no
/// matter which process added them. Returns the number of filters removed.
pub fn remove_everything() -> Result<usize> {
    let session = Session::cleanup()?;
    let filters = session.ours()?;
    session.transaction(|| {
        for f in &filters {
            // SAFETY: the engine handle is open.
            let code = unsafe { FwpmFilterDeleteById0(session.engine, f.id) };
            if code != FWP_E_FILTER_NOT_FOUND {
                check("Could not remove a filter", code)?;
            }
        }
        // SAFETY: as above; the keys are constants.
        let code = unsafe { FwpmSubLayerDeleteByKey0(session.engine, &SUBLAYER) };
        if code != FWP_E_SUBLAYER_NOT_FOUND {
            check("Could not remove the filter group", code)?;
        }
        // SAFETY: as above.
        let code = unsafe { FwpmProviderDeleteByKey0(session.engine, &PROVIDER) };
        if code != FWP_E_PROVIDER_NOT_FOUND {
            check("Could not remove the provider", code)?;
        }
        Ok(())
    })?;
    Ok(filters.len())
}

/// Our filters that are in Windows right now, from any process.
pub fn installed_filters() -> Result<Vec<OwnedFilter>> {
    Session::cleanup()?.ours()
}

const LAYERS: [GUID; 4] = [
    FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
];

fn layer(direction: Direction, v6: bool) -> GUID {
    match (direction, v6) {
        (Direction::Out, false) => FWPM_LAYER_ALE_AUTH_CONNECT_V4,
        (Direction::Out, true) => FWPM_LAYER_ALE_AUTH_CONNECT_V6,
        (Direction::In, false) => FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
        (Direction::In, true) => FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
    }
}

/// Memory that filter conditions point to. Boxes keep their address when the
/// vectors grow.
#[derive(Default)]
#[expect(clippy::vec_box, reason = "the addresses must not move when a vector grows")]
struct Parts {
    app: Vec<u16>,
    blob: Option<Box<FWP_BYTE_BLOB>>,
    ranges: Vec<Box<FWP_RANGE0>>,
    addresses: Vec<Box<FWP_BYTE_ARRAY16>>,
}

fn conditions(spec: &FilterSpec, parts: &mut Parts) -> Vec<FWPM_FILTER_CONDITION0> {
    let mut out = Vec::new();
    let mut push = |field: GUID, kind: FWP_MATCH_TYPE, value: FWP_CONDITION_VALUE0| {
        out.push(FWPM_FILTER_CONDITION0 { fieldKey: field, matchType: kind, conditionValue: value });
    };

    if let Some(app) = &spec.app {
        parts.app = wide(app);
        let blob = parts.blob.insert(Box::new(FWP_BYTE_BLOB {
            size: (parts.app.len() * 2) as u32,
            data: parts.app.as_mut_ptr() as *mut u8,
        }));
        let value = FWP_CONDITION_VALUE0 { r#type: FWP_BYTE_BLOB_TYPE, Anonymous: FWP_CONDITION_VALUE0_0 { byteBlob: &mut **blob } };
        push(FWPM_CONDITION_ALE_APP_ID, FWP_MATCH_EQUAL, value);
    }
    if spec.loopback {
        let value = FWP_CONDITION_VALUE0 { r#type: FWP_UINT32, Anonymous: FWP_CONDITION_VALUE0_0 { uint32: FWP_CONDITION_FLAG_IS_LOOPBACK } };
        push(FWPM_CONDITION_FLAGS, FWP_MATCH_FLAGS_ANY_SET, value);
    }
    // Neighbouring conditions on one field are alternatives.
    for protocol in &spec.protocols {
        let value = FWP_CONDITION_VALUE0 { r#type: FWP_UINT8, Anonymous: FWP_CONDITION_VALUE0_0 { uint8: *protocol } };
        push(FWPM_CONDITION_IP_PROTOCOL, FWP_MATCH_EQUAL, value);
    }
    for (field, port) in [(FWPM_CONDITION_IP_REMOTE_PORT, spec.remote_port), (FWPM_CONDITION_IP_LOCAL_PORT, spec.local_port)] {
        if let Some(PortRange { from, to }) = port {
            let bound = |n| FWP_VALUE0 { r#type: FWP_UINT16, Anonymous: FWP_VALUE0_0 { uint16: n } };
            push(field, FWP_MATCH_RANGE, range(parts, bound(from), bound(to)));
        }
    }
    for r in &spec.remotes {
        let (low, high) = (address(parts, r.start()), address(parts, r.end()));
        push(FWPM_CONDITION_IP_REMOTE_ADDRESS, FWP_MATCH_RANGE, range(parts, low, high));
    }
    out
}

fn range(parts: &mut Parts, low: FWP_VALUE0, high: FWP_VALUE0) -> FWP_CONDITION_VALUE0 {
    parts.ranges.push(Box::new(FWP_RANGE0 { valueLow: low, valueHigh: high }));
    let last: *mut FWP_RANGE0 = &mut **parts.ranges.last_mut().expect("just pushed");
    FWP_CONDITION_VALUE0 { r#type: FWP_RANGE_TYPE, Anonymous: FWP_CONDITION_VALUE0_0 { rangeValue: last } }
}

fn address(parts: &mut Parts, ip: IpAddr) -> FWP_VALUE0 {
    match ip {
        // IPv4 addresses are numbers in host byte order.
        IpAddr::V4(v4) => FWP_VALUE0 { r#type: FWP_UINT32, Anonymous: FWP_VALUE0_0 { uint32: v4.into() } },
        IpAddr::V6(v6) => {
            parts.addresses.push(Box::new(FWP_BYTE_ARRAY16 { byteArray16: v6.octets() }));
            let last: *mut FWP_BYTE_ARRAY16 = &mut **parts.addresses.last_mut().expect("just pushed");
            FWP_VALUE0 { r#type: FWP_BYTE_ARRAY16_TYPE, Anonymous: FWP_VALUE0_0 { byteArray16: last } }
        }
    }
}

fn filetime(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// Runs on a WFP thread.
///
/// # Safety
/// Called by WFP with the context given to `FwpmNetEventSubscribe4`.
unsafe extern "system" fn on_event(context: *mut c_void, event: *const FWPM_NET_EVENT5) {
    // A panic must not cross into Windows code.
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: WFP passes a valid event for the duration of the call.
        let Some(event) = (unsafe { event.as_ref() }) else { return };
        if event.r#type != FWPM_NET_EVENT_TYPE_CLASSIFY_DROP {
            return;
        }
        // SAFETY: the type says that this member of the union is in use.
        let Some(drop) = (unsafe { event.Anonymous.classifyDrop.as_ref() }) else { return };
        let h = &event.header;
        let has = |flag: u32| h.flags & flag != 0;
        if !has(FWPM_NET_EVENT_FLAG_APP_ID_SET) || !has(FWPM_NET_EVENT_FLAG_REMOTE_ADDR_SET) {
            return;
        }
        // SAFETY: `ipVersion` says which member of the union is in use.
        let remote = unsafe {
            match h.ipVersion {
                FWP_IP_VERSION_V4 => IpAddr::from(Ipv4Addr::from(h.Anonymous2.remoteAddrV4)),
                FWP_IP_VERSION_V6 => IpAddr::from(Ipv6Addr::from(h.Anonymous2.remoteAddrV6.byteArray16)),
                _ => return,
            }
        };
        let blocked = Blocked {
            filter: drop.filterId,
            // SAFETY: the flag says that the app id is set.
            app: unsafe { blob_text(&h.appId) }.to_lowercase(),
            remote,
            remote_port: h.remotePort,
            local_port: h.localPort,
            protocol: h.ipProtocol,
        };
        // SAFETY: the context is our boxed listener, alive until unsubscribed.
        let listener = unsafe { &*(context as *const Listener) };
        if filetime(h.timeStamp) >= listener.since {
            (listener.callback)(blocked);
        }
    });
}

/// True if this process may change filters.
pub fn may_change_filters() -> Result<bool> {
    let session = Session::dynamic()?;
    match session.register() {
        Ok(()) => Ok(true),
        Err(Error { code: 5, .. }) => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::plan::Why;

    #[test]
    fn conditions_cover_every_field() {
        let spec = FilterSpec {
            direction: Direction::Out,
            v6: true,
            app: Some("a".into()),
            protocols: vec![6, 17],
            remotes: vec!["::1".parse().unwrap(), "2001:db8::/32".parse().unwrap()],
            remote_port: "443".parse().ok(),
            local_port: "1-9".parse().ok(),
            loopback: true,
            permit: false,
            ask: false,
            weight: 1,
            why: Why::Mode,
        };
        let mut parts = Parts::default();
        let list = conditions(&spec, &mut parts);
        assert_eq!(list.len(), 8);
        // SAFETY: the type says which member is in use; `parts` is alive.
        let high = unsafe { &*(*list[7].conditionValue.Anonymous.rangeValue).valueHigh.Anonymous.byteArray16 };
        assert_eq!(high.byteArray16[..5], [0x20, 1, 0xd, 0xb8, 0xff]);
    }

    /// An ordinary user must get a clean refusal, not a crash.
    #[test]
    fn opening_works_without_admin_rights() {
        Session::dynamic().unwrap();
        may_change_filters().unwrap();
    }
}
