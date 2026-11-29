//! Screen brightness: WMI for a built-in panel, DDC/CI for an external primary monitor.
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{HANDLE, POINT};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CoTaskMemFree, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VariantClear, VariantToStringAlloc, VariantToUInt32, VARENUM, VARIANT, VARIANT_0_0_0, VT_I4, VT_UI1};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
    WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_GENERIC_FLAG_TYPE,
};

#[derive(Clone, Copy, PartialEq)]
enum Route {
    Unknown,
    Wmi,
    Ddc,
    None,
}

pub struct Brightness {
    route: Route,
    wmi: Option<IWbemServices>,
}

impl Default for Brightness {
    fn default() -> Self {
        Self { route: Route::Unknown, wmi: None }
    }
}

impl Brightness {
    /// Current level 0..100, or `None` when no route works. The first call finds the route.
    pub fn get(&mut self) -> Option<f32> {
        if self.route == Route::Unknown {
            self.wmi = connect();
            self.route = if self.wmi.as_ref().and_then(wmi_get).is_some() {
                Route::Wmi
            } else if ddc_get().is_some() {
                Route::Ddc
            } else {
                Route::None
            };
        }
        match self.route {
            Route::Wmi => self.wmi.as_ref().and_then(wmi_get),
            Route::Ddc => ddc_get(),
            Route::Unknown | Route::None => None,
        }
    }

    pub fn set(&mut self, level: f32) {
        let level = level.clamp(0., 100.).round() as u8;
        match self.route {
            Route::Wmi => {
                if let Some(services) = &self.wmi {
                    let _ = wmi_set(services, level);
                }
            }
            Route::Ddc => ddc_set(level),
            Route::Unknown | Route::None => {}
        }
    }
}

fn connect() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let services = locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &empty, &empty, &empty, 0, &empty, None).ok()?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(services)
    }
}

fn first(services: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    unsafe {
        let rows = services
            .ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
            .ok()?;
        let mut row = [None];
        let mut count = 0;
        let _ = rows.Next(2000, &mut row, &mut count);
        row[0].take()
    }
}

fn wmi_get(services: &IWbemServices) -> Option<f32> {
    let row = first(services, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
    unsafe {
        let mut value = VARIANT::default();
        row.Get(w!("CurrentBrightness"), 0, &mut value, None, None).ok()?;
        let level = VariantToUInt32(&value).ok();
        let _ = VariantClear(&mut value);
        level.map(|level| level as f32)
    }
}

fn wmi_set(services: &IWbemServices, level: u8) -> Option<()> {
    let instance = first(services, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")?;
    unsafe {
        let mut path = VARIANT::default();
        instance.Get(w!("__PATH"), 0, &mut path, None, None).ok()?;
        let text = VariantToStringAlloc(&path);
        let _ = VariantClear(&mut path);
        let text = text.ok()?;
        let path = BSTR::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0 as _));

        let mut class = None;
        services
            .GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None)
            .ok()?;
        let mut signature = None;
        class?.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()).ok()?;
        let params = signature?.SpawnInstance(0).ok()?;
        params.Put(w!("Timeout"), 0, &variant(VT_I4, |value| value.lVal = 0), 0).ok()?;
        params.Put(w!("Brightness"), 0, &variant(VT_UI1, |value| value.bVal = level), 0).ok()?;
        services
            .ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &params, None, None)
            .ok()?;
    }
    Some(())
}

/// A plain-number VARIANT (nothing to free).
fn variant(kind: VARENUM, set: impl FnOnce(&mut VARIANT_0_0_0)) -> VARIANT {
    let mut value = VARIANT::default();
    unsafe {
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = kind;
        set(&mut inner.Anonymous);
    }
    value
}

/// Runs `action` on the primary monitor's first physical monitor (DDC/CI).
fn with_primary<T>(action: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).ok()?;
        if count == 0 {
            return None;
        }
        let mut list = vec![PHYSICAL_MONITOR::default(); count as usize];
        GetPhysicalMonitorsFromHMONITOR(monitor, &mut list).ok()?;
        let result = action(list[0].hPhysicalMonitor);
        let _ = DestroyPhysicalMonitors(&list);
        result
    }
}

/// Reads the DDC/CI range: (minimum, current, maximum).
fn ddc_range(handle: HANDLE) -> Option<(u32, u32, u32)> {
    let (mut low, mut now, mut high) = (0, 0, 0);
    let read = unsafe { GetMonitorBrightness(handle, &mut low, &mut now, &mut high) };
    (read != 0 && high > low).then_some((low, now, high))
}

fn ddc_get() -> Option<f32> {
    with_primary(|handle| {
        let (low, now, high) = ddc_range(handle)?;
        Some(now.saturating_sub(low) as f32 * 100. / (high - low) as f32)
    })
}

fn ddc_set(level: u8) {
    let _ = with_primary(|handle| {
        let (low, _, high) = ddc_range(handle)?;
        let value = low + (high - low) * u32::from(level) / 100;
        (unsafe { SetMonitorBrightness(handle, value) } != 0).then_some(())
    });
}
