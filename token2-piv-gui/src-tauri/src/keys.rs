//! Multi-key support, P0: enumerate the physical keys currently present, one
//! entry per physical device — with a key's CCID reader and its FIDO-HID
//! interface collapsed into the same entry.
//!
//! The problem: one physical key can present several OS devices — a CCID
//! smart-card reader (Token2 keys carry all their applets here) AND, for
//! YubiKey-style keys, a separate FIDO-HID interface; some readers even expose a
//! contact and a contactless slot as two reader names for the same device.
//! Binding to `readers[0]` breaks as soon as there is more than one key.
//!
//! Grouping evidence: the "same physical USB device" key that both the CCID and
//! the HID side can produce (keyroost issue #51, reused here via the
//! `keyroost-hid` / `keyroost-windevtree` crates):
//!   * Linux — USB bus+address. CCID side: the reader's PC/SC `CHANNEL_ID`
//!     (`read_channel_id` below). HID side: sysfs `busnum`/`devnum`
//!     (`keyroost_hid::enumerate` fills it).
//!   * Windows — the USB device-instance-id devnode above the interface, via
//!     `cfgmgr32`/SetupAPI. CCID side: `keyroost_windevtree::reader_chains`.
//!     HID side: `keyroost_hid::enumerate` (which walks the tree internally).
//!   * macOS — no topology; HID and CCID cannot be paired (each stands alone).
//! Two interfaces merge only when both carry evidence and it is equal
//! (`same_usb_device`); missing evidence never merges (fail-closed).
//!
//! Intrusiveness: readers are listed by card state (`get_status_change`, no
//! connect), then connected SHARED only to read `CHANNEL_ID` and released with
//! `Disposition::LeaveCard` (NOT the `ResetCard` that `Card::drop` would do, so
//! the card is left untouched). Call on a device-list refresh / presence
//! transition, not on every tick of the 1 s poll.
//!
//! Not yet handled: a replug-proof id and user labels (bus/address changes on
//! every replug — persist by serial, read once, not by the group id); the
//! `serial` field is `None` in P0.

use keyroost_hid::{same_usb_device, UsbDeviceKey};
use pcsc::{Attribute, Context, Protocols, ReaderState, Scope, ShareMode, State as PcscState};
use serde::Serialize;
use std::ffi::CString;

/// One physical key currently present.
#[derive(Serialize, Clone, Debug)]
pub struct KeyEntry {
    /// Grouping id for this session: `usb:<bus>:<addr>` or `win:<node>` when the
    /// topology is known, else `reader:<name>` / `hid:<path>`. NOT stable across
    /// replugs on Linux (bus/addr changes) — see module docs.
    pub id: String,
    /// Display label (reader or HID product name; a user label can override).
    pub label: String,
    /// "usb" or "nfc".
    pub transport: String,
    /// The CCID reader a smart-card session binds to; `None` for a HID-only key.
    pub reader: Option<String>,
    /// Every CCID reader node of this physical key (contact + contactless).
    pub readers: Vec<String>,
    /// True when this key also exposes a FIDO-HID interface.
    pub has_hid: bool,
    /// The FIDO-HID device path, when present.
    pub hid_path: Option<String>,
    pub usb_bus: Option<u8>,
    pub usb_addr: Option<u8>,
    pub win_node: Option<String>,
    /// Device serial — filled lazily later; `None` in P0.
    pub serial: Option<String>,
    /// Internal grouping key (not serialized).
    #[serde(skip)]
    dev: Option<UsbDeviceKey>,
}

/// Reader PC/SC `CHANNEL_ID` -> (USB bus, address) when the reader is on USB.
/// Lifted from keyroost-transport: a little-endian dword whose high word
/// `0x0020` marks a USB channel, low word = (bus << 8) | address.
fn read_channel_id(card: &pcsc::Card) -> Option<(u8, u8)> {
    let mut buf = [0u8; 16];
    match card.get_attribute(Attribute::ChannelId, &mut buf) {
        Ok(b) if b.len() >= 4 => {
            let dw = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if (dw >> 16) == 0x0020 {
                Some((((dw >> 8) & 0xff) as u8, (dw & 0xff) as u8))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn is_contactless(name: &str) -> bool {
    let n = name.to_uppercase();
    n.contains("CONTACTLESS") || n.contains("NFC") || n.contains("PICC") || n.contains(" CL")
}

/// Reader names that currently hold a card (non-intrusive: get_status_change).
fn present_readers(ctx: &Context) -> Vec<String> {
    let mut buf = vec![0u8; 4096];
    let names: Vec<CString> = match ctx.list_readers(&mut buf) {
        Ok(rs) => rs.map(|c| c.to_owned()).collect(),
        Err(_) => return Vec::new(),
    };
    if names.is_empty() {
        return Vec::new();
    }
    let mut states: Vec<ReaderState> = names
        .iter()
        .map(|r| ReaderState::new(r.as_c_str(), PcscState::UNAWARE))
        .collect();
    if ctx
        .get_status_change(std::time::Duration::from_secs(0), &mut states)
        .is_err()
    {
        return Vec::new();
    }
    states
        .iter()
        .filter(|st| st.event_state().contains(PcscState::PRESENT))
        .map(|st| st.name().to_string_lossy().into_owned())
        .collect()
}

/// The `UsbDeviceKey` of each present reader, in the same order.
///
/// Non-intrusive: connect SHARED, read `CHANNEL_ID`, then disconnect with
/// `LeaveCard`. This matters — `pcsc::Card`'s `Drop` disconnects with
/// `ResetCard`, so simply dropping the probe handle would warm-reset the card
/// (and could disturb a session another handle holds). `LeaveCard` leaves the
/// card untouched.
#[cfg(not(windows))]
fn reader_dev_keys(ctx: &Context, names: &[String]) -> Vec<Option<UsbDeviceKey>> {
    names
        .iter()
        .map(|n| -> Option<UsbDeviceKey> {
            let cname = CString::new(n.as_str()).ok()?;
            let card = ctx
                .connect(cname.as_c_str(), ShareMode::Shared, Protocols::ANY)
                .ok()?;
            let key =
                read_channel_id(&card).and_then(|(b, a)| UsbDeviceKey::from_bus_addr(Some(b), Some(a)));
            // Release without the reset that Card::drop would do.
            let _ = card.disconnect(pcsc::Disposition::LeaveCard);
            key
        })
        .collect()
}

/// Windows: the reader's USB device node comes from the device tree, not from
/// CHANNEL_ID (winscard reports no bus/address). Via keyroost-windevtree.
#[cfg(windows)]
fn reader_dev_keys(_ctx: &Context, names: &[String]) -> Vec<Option<UsbDeviceKey>> {
    let cstrs: Vec<CString> = names.iter().filter_map(|n| CString::new(n.as_str()).ok()).collect();
    if cstrs.len() != names.len() {
        return vec![None; names.len()];
    }
    let refs: Vec<&std::ffi::CStr> = cstrs.iter().map(|c| c.as_c_str()).collect();
    let trace = keyroost_hid::devtree::devtree_trace_enabled();
    keyroost_windevtree::reader_chains(&refs)
        .into_iter()
        .map(|chain| keyroost_hid::devtree::win_node_from_chain("reader", chain.as_deref(), trace))
        .collect()
}

fn bus_addr(dev: &UsbDeviceKey) -> (Option<u8>, Option<u8>, Option<String>) {
    match dev {
        UsbDeviceKey::BusAddr(b, a) => (Some(*b), Some(*a), None),
        UsbDeviceKey::WinNode(s) => (None, None, Some(s.clone())),
        _ => (None, None, None),
    }
}

fn id_for(dev: Option<&UsbDeviceKey>, fallback: &str) -> String {
    match dev {
        Some(UsbDeviceKey::BusAddr(b, a)) => format!("usb:{b}:{a}"),
        Some(UsbDeviceKey::WinNode(s)) => format!("win:{s}"),
        _ => fallback.to_string(),
    }
}

/// Enumerate the physical keys currently present, collapsing each key's CCID
/// reader(s) and FIDO-HID interface into a single entry.
#[tauri::command]
pub fn enumerate_keys() -> Vec<KeyEntry> {
    let mut entries: Vec<KeyEntry> = Vec::new();

    // --- CCID side: readers with a card present ---
    // Only when PC/SC is available. On Linux pcscd may be stopped (no reader) or
    // absent; that must NOT suppress the HID side below, so a FIDO-HID key still
    // lists even with no smart-card service.
    if let Ok(ctx) = Context::establish(Scope::User) {
        let present = present_readers(&ctx);
        let rkeys = reader_dev_keys(&ctx, &present);
        for (name, dev) in present.into_iter().zip(rkeys) {
            let contactless = is_contactless(&name);
            // Merge contact + contactless slots of the same physical device.
            if dev.is_some() {
                if let Some(e) = entries
                    .iter_mut()
                    .find(|e| same_usb_device(e.dev.as_ref(), dev.as_ref()))
                {
                    e.readers.push(name.clone());
                    let primary_cl = e.reader.as_deref().map(is_contactless).unwrap_or(false);
                    if primary_cl && !contactless {
                        e.reader = Some(name.clone());
                        e.transport = "usb".to_string();
                    }
                    continue;
                }
            }
            let (bus, addr, node) = dev.as_ref().map(bus_addr).unwrap_or((None, None, None));
            entries.push(KeyEntry {
                id: id_for(dev.as_ref(), &format!("reader:{name}")),
                label: name.clone(),
                transport: if contactless { "nfc".into() } else { "usb".into() },
                reader: Some(name.clone()),
                readers: vec![name.clone()],
                has_hid: false,
                hid_path: None,
                usb_bus: bus,
                usb_addr: addr,
                win_node: node,
                serial: None,
                dev,
            });
        }
    }

    // --- HID side: attach each FIDO-HID device to its CCID entry, else add it ---
    if let Ok(hids) = keyroost_hid::enumerate() {
        for d in hids.into_iter().filter(keyroost_hid::HidDevice::is_fido) {
            let dev = d.usb_device.clone();
            let path = d.path.to_string_lossy().into_owned();
            let hid_serial = d.serial_number.clone();
            if dev.is_some() {
                if let Some(e) = entries
                    .iter_mut()
                    .find(|e| same_usb_device(e.dev.as_ref(), dev.as_ref()))
                {
                    e.has_hid = true;
                    if e.hid_path.is_none() {
                        e.hid_path = Some(path.clone());
                    }
                    if e.serial.is_none() {
                        e.serial = hid_serial.clone();
                    }
                    continue;
                }
            }
            let (bus, addr, node) = dev.as_ref().map(bus_addr).unwrap_or((None, None, None));
            entries.push(KeyEntry {
                id: id_for(dev.as_ref(), &format!("hid:{path}")),
                label: if d.product_name.is_empty() { "FIDO2 security key".into() } else { d.product_name.clone() },
                transport: "usb".into(),
                reader: None,
                readers: Vec::new(),
                has_hid: true,
                hid_path: Some(path),
                usb_bus: bus,
                usb_addr: addr,
                win_node: node,
                serial: hid_serial,
                dev,
            });
        }
    }

    // Fold stray FIDO-HID-only entries into CCID entries on platforms that give no
    // reliable USB topology to pair a key's two interfaces: macOS never exposes it,
    // and some Linux CCID drivers don't report CHANNEL_ID. There `same_usb_device`
    // can't merge a key's reader with its FIDO-HID above, so each key would appear
    // twice (e.g. "…CCID" AND "YubiKey OTP+FIDO+CCID"). The app selects and
    // operates a key by its CCID reader, so fold each HID-only entry into a CCID
    // entry (tagging it has_hid) and keep any surplus — a genuine pure-HID key with
    // no reader. Windows has a reliable device tree and already merges correctly,
    // so it is left untouched.
    #[cfg(not(target_os = "windows"))]
    {
        let mut free_ccid: Vec<usize> = (0..entries.len())
            .filter(|&i| entries[i].reader.is_some() && !entries[i].has_hid)
            .collect();
        let hid_only: Vec<usize> = (0..entries.len())
            .filter(|&i| entries[i].reader.is_none() && entries[i].has_hid)
            .collect();
        let mut remove: Vec<usize> = Vec::new();
        for hi in hid_only {
            if let Some(ci) = free_ccid.pop() {
                let hp = entries[hi].hid_path.clone();
                entries[ci].has_hid = true;
                if entries[ci].hid_path.is_none() {
                    entries[ci].hid_path = hp;
                }
                remove.push(hi);
            }
        }
        remove.sort_unstable();
        for &i in remove.iter().rev() {
            entries.remove(i);
        }
    }

    entries
}
