//! Finds the AirPods audio endpoints, connects or releases them over Bluetooth,
//! and moves the Windows default device.

use std::ffi::c_void;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::core::{Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0};
use windows::Win32::System::Com::*;
use windows_core::{interface, IUnknown, IUnknown_Vtbl};

const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const RECONNECT: u32 = 0;
const DISCONNECT: u32 = 1;
const PROPERTY_GET: u32 = 1;
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Undocumented but long-stable interface behind the Sound control panel.
/// Only `set_default_endpoint` is called; the rest keep the vtable order.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

#[derive(Clone)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub capture: bool,
    pub active: bool,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum State {
    NotPaired,
    Away,
    Connected,
}

pub fn is_match(name: &str, needle: &str) -> bool {
    name.to_lowercase().contains(&needle.to_lowercase())
}

fn is_call_endpoint(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("hands-free") || n.starts_with("headset")
}

/// The stereo output to play through, preferred over the call-quality one.
pub fn pick_output<'a>(all: &'a [Endpoint], needle: &str) -> Option<&'a Endpoint> {
    all.iter()
        .filter(|e| !e.capture && e.active && is_match(&e.name, needle))
        .min_by_key(|e| is_call_endpoint(&e.name))
}

pub fn state(all: &[Endpoint], needle: &str) -> State {
    if !all.iter().any(|e| is_match(&e.name, needle)) {
        State::NotPaired
    } else if pick_output(all, needle).is_some() {
        State::Connected
    } else {
        State::Away
    }
}

pub fn init_com() {
    // Already-initialised is fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

unsafe fn take_string(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn endpoints() -> Result<Vec<Endpoint>> {
    let en = enumerator()?;
    let mut out = Vec::new();
    for (flow, capture) in [(eRender, false), (eCapture, true)] {
        unsafe {
            let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0);
            let list = en.EnumAudioEndpoints(flow, mask)?;
            for i in 0..list.GetCount()? {
                let dev = list.Item(i)?;
                let name = dev
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|s| s.GetValue(&PKEY_Device_FriendlyName))
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                out.push(Endpoint {
                    id: take_string(dev.GetId()?),
                    name,
                    capture,
                    active: dev.GetState()? == DEVICE_STATE_ACTIVE,
                });
            }
        }
    }
    Ok(out)
}

/// Sends the one-shot Bluetooth request to the driver filter behind an endpoint.
fn bluetooth_request(endpoint_id: &str, property: u32) -> Result<()> {
    let en = enumerator()?;
    unsafe {
        let dev = en.GetDevice(PCWSTR(wide(endpoint_id).as_ptr()))?;
        let topology: IDeviceTopology = dev.Activate(CLSCTX_ALL, None)?;
        let filter_id = take_string(topology.GetConnector(0)?.GetDeviceIdConnectedTo()?);
        let filter = en.GetDevice(PCWSTR(wide(&filter_id).as_ptr()))?;
        let control: IKsControl = filter.Activate(CLSCTX_ALL, None)?;
        let request = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: property, Flags: PROPERTY_GET },
            },
        };
        let mut returned = 0u32;
        control.KsProperty(
            &request,
            std::mem::size_of::<KSIDENTIFIER>() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
        )
    }
}

/// Asks every matching endpoint; succeeds if at least one driver accepted.
fn request_all(all: &[Endpoint], needle: &str, property: u32) -> Result<()> {
    let mut accepted = false;
    let mut last = Ok(());
    for e in all.iter().filter(|e| is_match(&e.name, needle)) {
        match bluetooth_request(&e.id, property) {
            Ok(()) => accepted = true,
            Err(err) => last = Err(err),
        }
    }
    if accepted {
        Ok(())
    } else {
        last
    }
}

fn set_default(id: &str, roles: &[ERole]) -> Result<()> {
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let id = wide(id);
        for role in roles {
            policy.set_default_endpoint(PCWSTR(id.as_ptr()), *role).ok()?;
        }
    }
    Ok(())
}

fn default_id(flow: EDataFlow) -> Option<String> {
    let en = enumerator().ok()?;
    unsafe {
        let dev = en.GetDefaultAudioEndpoint(flow, eConsole).ok()?;
        Some(take_string(dev.GetId().ok()?))
    }
}

/// True when the AirPods are connected and are where sound is going.
pub fn playing_here(all: &[Endpoint], needle: &str) -> bool {
    let current = default_id(eRender);
    all.iter()
        .any(|e| !e.capture && e.active && is_match(&e.name, needle) && Some(&e.id) == current.as_ref())
}

pub fn connect(needle: &str) -> std::result::Result<(), String> {
    let all = endpoints().map_err(|e| e.message())?;
    if state(&all, needle) == State::NotPaired {
        return Err("AirPods are not paired with this PC yet.".into());
    }
    if state(&all, needle) == State::Away {
        request_all(&all, needle, RECONNECT).map_err(|e| e.message())?;
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let now = endpoints().map_err(|e| e.message())?;
        if let Some(out) = pick_output(&now, needle) {
            set_default(&out.id, &[eConsole, eMultimedia, eCommunications]).map_err(|e| e.message())?;
            // Recording from the AirPods mic drops playback to call quality,
            // so give Windows another microphone if there is one.
            sleep(Duration::from_millis(1500));
            keep_other_mic(needle);
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err("No answer. Take them out of the case and try again.".into());
        }
        sleep(Duration::from_millis(400));
    }
}

fn keep_other_mic(needle: &str) {
    let Ok(all) = endpoints() else { return };
    let current = default_id(eCapture);
    let on_airpods = all
        .iter()
        .any(|e| e.capture && Some(&e.id) == current.as_ref() && is_match(&e.name, needle));
    if !on_airpods {
        return;
    }
    if let Some(mic) = all.iter().find(|e| e.capture && e.active && !is_match(&e.name, needle)) {
        let _ = set_default(&mic.id, &[eConsole, eMultimedia, eCommunications]);
    }
}

pub fn release(needle: &str) -> std::result::Result<(), String> {
    let all = endpoints().map_err(|e| e.message())?;
    match state(&all, needle) {
        State::NotPaired => Err("AirPods are not paired with this PC yet.".into()),
        State::Away => Ok(()),
        State::Connected => {
            request_all(&all, needle, DISCONNECT).map_err(|e| e.message())?;
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                if state(&endpoints().map_err(|e| e.message())?, needle) != State::Connected {
                    return Ok(());
                }
                sleep(Duration::from_millis(300));
            }
            Err("Windows did not let go of the AirPods.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(name: &str, capture: bool, active: bool) -> Endpoint {
        Endpoint { id: name.into(), name: name.into(), capture, active }
    }

    #[test]
    fn state_follows_endpoints() {
        let speaker = ep("Speakers (Realtek)", false, true);
        assert_eq!(state(&[speaker.clone()], "airpods"), State::NotPaired);
        let away = [speaker.clone(), ep("Headphones (My AirPods Pro)", false, false)];
        assert_eq!(state(&away, "airpods"), State::Away);
        let here = [speaker, ep("Headphones (My AirPods Pro)", false, true)];
        assert_eq!(state(&here, "airpods"), State::Connected);
    }

    #[test]
    fn stereo_output_beats_call_output_and_mic() {
        let all = [
            ep("Headset (AirPods Pro Hands-Free AG Audio)", false, true),
            ep("Headset (AirPods Pro Hands-Free AG Audio)", true, true),
            ep("Headphones (AirPods Pro Stereo)", false, true),
        ];
        assert_eq!(pick_output(&all, "AirPods").unwrap().name, "Headphones (AirPods Pro Stereo)");
    }
}
