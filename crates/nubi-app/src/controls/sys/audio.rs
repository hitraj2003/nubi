//! Default output device: volume, mute and name, through Core Audio.
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

/// COM for the worker thread; released when the thread ends.
pub struct Com(bool);

impl Com {
    pub fn init() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub struct Reading {
    pub volume: f32,
    pub muted: bool,
    pub name: String,
}

#[derive(Default)]
pub struct Audio {
    enumerator: Option<IMMDeviceEnumerator>,
}

impl Audio {
    /// The current default output device. Looked up on every call, so a device switch is followed.
    fn device(&mut self) -> Option<IMMDevice> {
        if self.enumerator.is_none() {
            self.enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        }
        unsafe { self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()
    }

    fn control(&mut self) -> Option<IAudioEndpointVolume> {
        unsafe { self.device()?.Activate(CLSCTX_ALL, None) }.ok()
    }

    pub fn read(&mut self) -> Option<Reading> {
        let device = self.device()?;
        let control: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
        let volume = unsafe { control.GetMasterVolumeLevelScalar() }.ok()? * 100.;
        let muted = unsafe { control.GetMute() }.is_ok_and(|muted| muted.as_bool());
        Some(Reading { volume, muted, name: friendly_name(&device).unwrap_or_default() })
    }

    pub fn set_volume(&mut self, value: f32) {
        if let Some(control) = self.control() {
            let _ = unsafe { control.SetMasterVolumeLevelScalar((value / 100.).clamp(0., 1.), std::ptr::null()) };
        }
    }

    pub fn set_mute(&mut self, muted: bool) {
        if let Some(control) = self.control() {
            let _ = unsafe { control.SetMute(muted, std::ptr::null()) };
        }
    }
}

fn friendly_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value);
        let _ = PropVariantClear(&mut value);
        let text = text.ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as _));
        name
    }
}
