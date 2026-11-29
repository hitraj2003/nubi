//! Names shown on the Wi-Fi and Bluetooth tiles: the connected network and the first connected
//! Bluetooth device.
use windows::Win32::Devices::Bluetooth::{BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS};
use windows::Win32::Foundation::{HANDLE, TRUE};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle,
    WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};

/// SSID of the first connected Wi-Fi interface.
pub fn wifi() -> Option<String> {
    let mut version = 0;
    let mut client = HANDLE::default();
    if unsafe { WlanOpenHandle(2, None, &mut version, &mut client) } != 0 {
        return None;
    }
    let mut name = None;
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(client, None, &mut list) } == 0 && !list.is_null() {
        let count = unsafe { (*list).dwNumberOfItems } as usize;
        let first = unsafe { std::ptr::addr_of!((*list).InterfaceInfo).cast::<windows::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO>() };
        for index in 0..count {
            let info = unsafe { &*first.add(index) };
            if info.isState != wlan_interface_state_connected {
                continue;
            }
            let mut size = 0;
            let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
            if unsafe { WlanQueryInterface(client, &info.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) } == 0 && !data.is_null() {
                let attributes = unsafe { &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
                let ssid = attributes.wlanAssociationAttributes.dot11Ssid;
                let length = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                let text = String::from_utf8_lossy(&ssid.ucSSID[..length]).into_owned();
                unsafe { WlanFreeMemory(data) };
                if !text.is_empty() {
                    name = Some(text);
                    break;
                }
            }
        }
        unsafe { WlanFreeMemory(list.cast()) };
    }
    unsafe { WlanCloseHandle(client, None) };
    name
}

/// Name of the first connected Bluetooth device. Uses only the cached device list; no inquiry.
pub fn bluetooth() -> Option<String> {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: TRUE,
        fReturnRemembered: TRUE,
        fReturnConnected: TRUE,
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    let find = unsafe { BluetoothFindFirstDevice(&params, &mut info) }.ok()?;
    let mut name = None;
    loop {
        if info.fConnected.as_bool() {
            let length = info.szName.iter().position(|&c| c == 0).unwrap_or(info.szName.len());
            let text = String::from_utf16_lossy(&info.szName[..length]);
            if !text.is_empty() {
                name = Some(text);
                break;
            }
        }
        if unsafe { BluetoothFindNextDevice(find, &mut info) }.is_err() {
            break;
        }
    }
    let _ = unsafe { BluetoothFindDeviceClose(find) };
    name
}
