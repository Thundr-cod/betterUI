// Paired Bluetooth devices and whether each is connected. Covers both
// classic devices (headphones, speakers) and Bluetooth LE (mice, keyboards,
// controllers). Blocking: only called from background threads.

use windows::core::Result;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;

#[derive(Clone, Debug)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
}

/// One device as Windows lists it, with the Bluetooth address at the end of
/// its id (`Bluetooth#Bluetooth<adapter>-<device>`).
#[derive(Clone, Debug)]
struct Found {
    name: String,
    address: String,
    connected: bool,
}

pub fn paired() -> Vec<BtDevice> {
    let list = |found: Result<Vec<Found>>| {
        found.unwrap_or_else(|e| {
            crate::log::write(&format!("bluetooth list failed: {e:?}"));
            Vec::new()
        })
    };
    let mut out = merge(list(classic()), list(low_energy()));
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// A device can show up both as classic and as LE: keep one, connected if
/// either says so. It's the same device if the address matches, or failing
/// that the name. Two devices of one kind are never merged, so two identical
/// controllers stay two rows.
fn merge(classic: Vec<Found>, low_energy: Vec<Found>) -> Vec<BtDevice> {
    let mut merged = vec![false; classic.len()];
    let mut out: Vec<BtDevice> = classic.iter().map(|d| BtDevice { name: d.name.clone(), connected: d.connected }).collect();
    for le in low_energy {
        let same = |by_address: bool| {
            (0..classic.len()).find(|&i| {
                !merged[i] && if by_address { classic[i].address == le.address } else { classic[i].name == le.name }
            })
        };
        match same(true).or_else(|| same(false)) {
            Some(i) => {
                merged[i] = true;
                out[i].connected |= le.connected;
            }
            None => out.push(BtDevice { name: le.name, connected: le.connected }),
        }
    }
    out
}

fn address(id: &str) -> String {
    id.rsplit('-').next().unwrap_or(id).to_lowercase()
}

fn classic() -> Result<Vec<Found>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.get()?;
    let mut out = Vec::new();
    for i in 0..infos.Size()? {
        let info = infos.GetAt(i)?;
        let name = info.Name()?.to_string();
        let id = info.Id()?;
        let connected = BluetoothDevice::FromIdAsync(&id)
            .and_then(|op| op.get())
            .and_then(|d| d.ConnectionStatus())
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        if !name.is_empty() {
            out.push(Found { name, address: address(&id.to_string()), connected });
        }
    }
    Ok(out)
}

fn low_energy() -> Result<Vec<Found>> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.get()?;
    let mut out = Vec::new();
    for i in 0..infos.Size()? {
        let info = infos.GetAt(i)?;
        let name = info.Name()?.to_string();
        let id = info.Id()?;
        let connected = BluetoothLEDevice::FromIdAsync(&id)
            .and_then(|op| op.get())
            .and_then(|d| d.ConnectionStatus())
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        if !name.is_empty() {
            out.push(Found { name, address: address(&id.to_string()), connected });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, address: &str, connected: bool) -> Found {
        Found { name: name.into(), address: address.into(), connected }
    }

    #[test]
    fn same_named_devices_stay_apart_but_classic_and_le_merge() {
        let pad = "Xbox Wireless Controller";
        let classic = vec![found("Headset", "aa:01", false)];
        let le = vec![found("Headset", "aa:01", true), found(pad, "bb:01", false), found(pad, "bb:02", true)];
        let out = merge(classic, le);
        let rows: Vec<(&str, bool)> = out.iter().map(|d| (d.name.as_str(), d.connected)).collect();
        assert_eq!(rows, vec![("Headset", true), (pad, false), (pad, true)]);
    }

    #[test]
    fn address_is_the_end_of_the_id() {
        assert_eq!(address("Bluetooth#Bluetooth00:1a:7d:da:71:13-A4:C1:38:00:11:22"), "a4:c1:38:00:11:22");
    }
}
