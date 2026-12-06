use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem::size_of,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{App, Modifiers, Pixels, Point, Window, point, px};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tweeq_gpui::{
    RelativeKeys, RelativeMotion, RelativeMotionBatch, RelativeMotionProvider,
    RelativeMotionSession, RelativeMotionStatus,
};
use windows::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::{
            GetCurrentInputMessageSource, GetRawInputData, GetRawInputDeviceList,
            GetRegisteredRawInputDevices, HRAWINPUT, IMDT_MOUSE, IMO_HARDWARE,
            INPUT_MESSAGE_SOURCE,
            KeyboardAndMouse::{
                GetCapture, GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER,
            RID_HEADER, RID_INPUT, RIDEV_NOLEGACY, RIDEV_REMOVE, RIM_TYPEMOUSE,
            RegisterRawInputDevices,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetForegroundWindow, GetMessageExtraInfo, GetSystemMetrics, RIM_INPUT,
            SM_REMOTESESSION, WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_CANCELMODE,
            WM_CAPTURECHANGED, WM_INPUT, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
        },
    },
};

const USAGE_PAGE_DESKTOP: u16 = 1;
const USAGE_MOUSE: u16 = 2;
const DEVICE_SIZE: u32 = size_of::<RAWINPUTDEVICE>() as u32;
const HEADER_SIZE: u32 = size_of::<RAWINPUTHEADER>() as u32;
const MAX_PENDING: usize = 2048;

thread_local! {
    static STREAMS: RefCell<BTreeMap<usize, Rc<RefCell<StreamState>>>> = const { RefCell::new(BTreeMap::new()) };
}

pub(crate) fn enable(cx: &mut App) {
    cx.set_global(RelativeMotionProvider::new(open));
}

fn open(window: &Window) -> Option<Box<dyn RelativeMotionSession>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    let hwnd = HWND(handle.hwnd.get() as _);
    let scale = window.scale_factor();
    if !scale.is_finite()
        || scale <= 0.
        || !owns_foreground_capture(hwnd)
        || !hardware_mouse_message()
        || STREAMS.with(|streams| !streams.borrow().is_empty())
    {
        return None;
    }
    let device = single_mouse()?;
    let registration = Registration::open(hwnd)?;
    let state = Rc::new(RefCell::new(StreamState {
        hwnd,
        device,
        scale,
        registration: Some(registration),
        checked: Instant::now(),
        batch: RelativeMotionBatch::default(),
    }));
    let id = Rc::as_ptr(&state) as usize;
    STREAMS.with(|streams| streams.borrow_mut().insert(id, state.clone()));
    // SAFETY: This is GPUI's live HWND on the owning thread. Only an opaque ID crosses the ABI.
    if !unsafe { SetWindowSubclass(hwnd, Some(raw_proc), id, 0) }.as_bool() {
        STREAMS.with(|streams| streams.borrow_mut().remove(&id));
        return None;
    }
    Some(Box::new(Stream { hwnd, id, state }))
}

fn hardware_mouse(source: INPUT_MESSAGE_SOURCE, extra_info: usize) -> bool {
    // Win32's MI_WP_SIGNATURE covers legacy mouse messages promoted from pen or touch.
    source.deviceType == IMDT_MOUSE
        && source.originId == IMO_HARDWARE
        && extra_info & 0xffff_ff00 != 0xff51_5700
}

fn hardware_mouse_message() -> bool {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // SAFETY: The caller runs inside the native mouse message on the owning UI thread.
    unsafe {
        GetCurrentInputMessageSource(&mut source).is_ok()
            && hardware_mouse(source, GetMessageExtraInfo().0 as usize)
    }
}

fn unambiguous_mouse(devices: &[RAWINPUTDEVICELIST]) -> Option<HANDLE> {
    let mut mice = devices
        .iter()
        .filter(|device| device.dwType == RIM_TYPEMOUSE);
    let mouse = mice.next()?.hDevice;
    (!mouse.is_invalid() && mice.next().is_none()).then_some(mouse)
}

fn corresponds_to_mouse(header: RAWINPUTHEADER, device: HANDLE) -> bool {
    !device.is_invalid() && header.hDevice == device
}

fn single_mouse() -> Option<HANDLE> {
    // A legacy button message has no raw device handle. Only infer one for a
    // hardware mouse in a local session with exactly one enumerated raw mouse.
    // SAFETY: SM_REMOTESESSION is a read-only system metrics query.
    if unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0 {
        return None;
    }
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0;
    // SAFETY: Query capacity, then pass a buffer of that many aligned records.
    if unsafe { GetRawInputDeviceList(None, &mut count, size) } == u32::MAX || count == 0 {
        return None;
    }
    let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
    let read = unsafe { GetRawInputDeviceList(Some(devices.as_mut_ptr()), &mut count, size) };
    unambiguous_mouse(devices.get(..read as usize)?)
}

fn owns_foreground_capture(hwnd: HWND) -> bool {
    // SAFETY: Both queries only inspect current Win32 window state.
    unsafe { GetForegroundWindow() == hwnd && GetCapture() == hwnd }
}

fn registered() -> Option<Vec<RAWINPUTDEVICE>> {
    let mut count = 0;
    // SAFETY: A null array queries the required count. DEVICE_SIZE is the documented struct size.
    if unsafe { GetRegisteredRawInputDevices(None, &mut count, DEVICE_SIZE) } == u32::MAX {
        return None;
    }
    if count == 0 {
        return Some(Vec::new());
    }
    let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
    // SAFETY: The array has `count` initialized entries. A concurrent registration may make
    // the buffer too small; report failure rather than guessing who owns the device.
    let written = unsafe {
        GetRegisteredRawInputDevices(Some(devices.as_mut_ptr()), &mut count, DEVICE_SIZE)
    };
    if written as usize > devices.len() {
        return None;
    }
    devices.truncate(written as usize);
    Some(devices)
}

fn mouse_device(hwnd: HWND) -> RAWINPUTDEVICE {
    RAWINPUTDEVICE {
        usUsagePage: USAGE_PAGE_DESKTOP,
        usUsage: USAGE_MOUSE,
        hwndTarget: hwnd,
        ..Default::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Acquire,
    Borrow(RAWINPUTDEVICE),
    Decline,
}

fn registration_action(devices: &[RAWINPUTDEVICE], hwnd: HWND) -> Action {
    let mut mouse = None;
    for device in devices
        .iter()
        .filter(|device| device.usUsagePage == USAGE_PAGE_DESKTOP)
    {
        // A page-wide registration or exclusion is owned by another consumer.
        if device.usUsage == 0 {
            return Action::Decline;
        }
        if device.usUsage == USAGE_MOUSE {
            if mouse.is_some()
                || device.dwFlags.0 & RIDEV_NOLEGACY.0 != 0
                || !device.hwndTarget.is_invalid() && device.hwndTarget != hwnd
            {
                return Action::Decline;
            }
            mouse = Some(*device);
        }
    }
    mouse.map_or(Action::Acquire, Action::Borrow)
}

struct Registration {
    entry: RAWINPUTDEVICE,
    owned: bool,
}

impl Registration {
    fn open(hwnd: HWND) -> Option<Self> {
        match registration_action(&registered()?, hwnd) {
            Action::Decline => None,
            Action::Borrow(entry) => Some(Self {
                entry,
                owned: false,
            }),
            Action::Acquire => {
                let entry = mouse_device(hwnd);
                // SAFETY: Register only the mouse usage, foreground-only, with a live HWND.
                // The app explicitly opted in and found no existing registration for this usage.
                unsafe { RegisterRawInputDevices(&[entry], DEVICE_SIZE) }.ok()?;
                let lease = Self { entry, owned: true };
                lease.current().then_some(lease)
            }
        }
    }

    fn current(&self) -> bool {
        registered().is_some_and(|devices| devices.contains(&self.entry))
    }
}

fn removal(
    entry: RAWINPUTDEVICE,
    owned: bool,
    devices: &[RAWINPUTDEVICE],
) -> Option<RAWINPUTDEVICE> {
    (owned && devices.contains(&entry)).then(|| RAWINPUTDEVICE {
        dwFlags: RIDEV_REMOVE,
        ..mouse_device(HWND::default())
    })
}

impl Drop for Registration {
    fn drop(&mut self) {
        if !self.owned {
            return;
        }
        if let Some(remove) =
            registered().and_then(|devices| removal(self.entry, self.owned, &devices))
        {
            // SAFETY: Remove only our still-matching entry. RIDEV_REMOVE requires a null HWND.
            let _ = unsafe { RegisterRawInputDevices(&[remove], DEVICE_SIZE) };
        }
    }
}

struct StreamState {
    hwnd: HWND,
    device: HANDLE,
    scale: f32,
    registration: Option<Registration>,
    checked: Instant,
    batch: RelativeMotionBatch,
}

struct Stream {
    hwnd: HWND,
    id: usize,
    state: Rc<RefCell<StreamState>>,
}

impl RelativeMotionSession for Stream {
    fn drain(&mut self) -> RelativeMotionBatch {
        let interrupted = {
            let mut state = self.state.borrow_mut();
            if state.batch.status != RelativeMotionStatus::Active {
                None
            } else if !owns_foreground_capture(self.hwnd) {
                Some(RelativeMotionStatus::Cancelled)
            } else if state.checked.elapsed() >= Duration::from_millis(64) {
                state.checked = Instant::now();
                if single_mouse() != Some(state.device) {
                    Some(RelativeMotionStatus::Cancelled)
                } else if !state
                    .registration
                    .as_ref()
                    .is_some_and(Registration::current)
                {
                    Some(RelativeMotionStatus::Unavailable)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(status) = interrupted {
            stop(&self.state, status);
        }
        let mut state = self.state.borrow_mut();
        RelativeMotionBatch {
            status: state.batch.status,
            samples: std::mem::take(&mut state.batch.samples),
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        detach(self.hwnd, self.id);
        stop(&self.state, RelativeMotionStatus::Unavailable);
    }
}

fn stop(state: &RefCell<StreamState>, status: RelativeMotionStatus) {
    let registration = {
        let mut state = state.borrow_mut();
        if state.batch.status == RelativeMotionStatus::Active
            || status == RelativeMotionStatus::Cancelled
        {
            state.batch.status = status;
        }
        if state.batch.status == RelativeMotionStatus::Cancelled {
            state.batch.samples.clear();
        }
        state.registration.take()
    };
    drop(registration);
}

fn detach(hwnd: HWND, id: usize) {
    if STREAMS
        .try_with(|streams| streams.borrow_mut().remove(&id).is_some())
        .unwrap_or(false)
    {
        // SAFETY: The ID is removed once on the thread that installed it.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(raw_proc), id) };
    }
}

unsafe extern "system" fn raw_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    let state = STREAMS
        .try_with(|streams| streams.borrow().get(&id).cloned())
        .ok()
        .flatten();
    if let Some(state) = state {
        let active = state.borrow().batch.status == RelativeMotionStatus::Active;
        match message {
            WM_INPUT if active && wparam.0 & 0xff == RIM_INPUT as usize => {
                if let Err(status) = receive(&state, lparam) {
                    stop(&state, status);
                }
            }
            WM_MOUSEMOVE if active && !hardware_mouse_message() => {
                stop(&state, RelativeMotionStatus::Cancelled);
            }
            WM_LBUTTONUP if active => {
                let status = if hardware_mouse_message()
                    && single_mouse() == Some(state.borrow().device)
                    && owns_foreground_capture(hwnd)
                {
                    RelativeMotionStatus::Released
                } else {
                    RelativeMotionStatus::Cancelled
                };
                stop(&state, status);
            }
            WM_CAPTURECHANGED if active => stop(&state, RelativeMotionStatus::Cancelled),
            WM_CANCELMODE => stop(&state, RelativeMotionStatus::Cancelled),
            WM_ACTIVATE if wparam.0 & 0xffff == WA_INACTIVE as usize => {
                stop(&state, RelativeMotionStatus::Cancelled)
            }
            WM_ACTIVATEAPP if wparam.0 == 0 => stop(&state, RelativeMotionStatus::Cancelled),
            WM_NCDESTROY => {
                stop(&state, RelativeMotionStatus::Cancelled);
                detach(hwnd, id);
            }
            _ => {}
        }
    }
    // SAFETY: Forward exactly once, including WM_INPUT's required default processing.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn receive(state: &RefCell<StreamState>, lparam: LPARAM) -> Result<(), RelativeMotionStatus> {
    let mut state = state.borrow_mut();
    if !owns_foreground_capture(state.hwnd) {
        return Err(RelativeMotionStatus::Cancelled);
    }
    let handle = HRAWINPUT(lparam.0 as _);
    let mut header = RAWINPUTHEADER::default();
    let mut header_len = HEADER_SIZE;
    // SAFETY: lParam belongs to this WM_INPUT. The output buffer is aligned and sized for the header.
    let read = unsafe {
        GetRawInputData(
            handle,
            RID_HEADER,
            Some((&mut header as *mut RAWINPUTHEADER).cast()),
            &mut header_len,
            HEADER_SIZE,
        )
    };
    if read != HEADER_SIZE {
        return Err(RelativeMotionStatus::Cancelled);
    }
    if header.dwType != RIM_TYPEMOUSE.0 {
        return Ok(());
    }
    if !corresponds_to_mouse(header, state.device) {
        return Err(RelativeMotionStatus::Cancelled);
    }
    let mut input = RAWINPUT::default();
    let mut len = size_of::<RAWINPUT>() as u32;
    // SAFETY: The header identified a mouse record and RAWINPUT fits its fixed-size payload.
    let read = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            Some((&mut input as *mut RAWINPUT).cast()),
            &mut len,
            HEADER_SIZE,
        )
    };
    if read != size_of::<RAWINPUT>() as u32 || input.header != header {
        return Err(RelativeMotionStatus::Cancelled);
    }
    // SAFETY: The just-read record is a complete mouse record.
    let mouse = unsafe { input.data.mouse };
    if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 {
        return Err(RelativeMotionStatus::Unavailable);
    }
    if mouse.lLastX == 0 && mouse.lLastY == 0 {
        return Ok(());
    }
    let delta = logical_delta([mouse.lLastX, mouse.lLastY], state.scale);
    enqueue(
        &mut state.batch,
        RelativeMotion {
            delta,
            modifiers: Modifiers {
                shift: held(VK_SHIFT.0),
                alt: held(VK_MENU.0),
                control: held(VK_CONTROL.0),
                platform: held(VK_LWIN.0) || held(VK_RWIN.0),
                function: false,
            },
            keys: RelativeKeys::from_held((b'A'..=b'Z').filter(|letter| held(u16::from(*letter)))),
        },
    )
}

fn enqueue(
    batch: &mut RelativeMotionBatch,
    sample: RelativeMotion,
) -> Result<(), RelativeMotionStatus> {
    if batch.samples.len() >= MAX_PENDING {
        return Err(RelativeMotionStatus::Cancelled);
    }
    batch.samples.push(sample);
    Ok(())
}

fn held(key: u16) -> bool {
    // SAFETY: Read the key state of this message queue at delivery time.
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

fn logical_delta([x, y]: [i32; 2], window_scale: f32) -> Point<Pixels> {
    point(px(x as f32 / window_scale), px(y as f32 / window_scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hwnd(n: usize) -> HWND {
        HWND(n as _)
    }

    #[test]
    fn borrowed_or_replaced_registrations_are_never_removed() {
        let target = hwnd(1);
        let new = mouse_device(target);
        let foreign = mouse_device(hwnd(2));
        assert_eq!(registration_action(&[], target), Action::Acquire);
        assert_eq!(registration_action(&[new], target), Action::Borrow(new));
        let foreground = mouse_device(HWND::default());
        assert_eq!(
            registration_action(&[foreground], target),
            Action::Borrow(foreground)
        );
        assert_eq!(registration_action(&[foreign], target), Action::Decline);
        let page = RAWINPUTDEVICE {
            usUsage: 0,
            ..foreign
        };
        let exclusive = RAWINPUTDEVICE {
            dwFlags: RIDEV_NOLEGACY,
            ..new
        };
        assert_eq!(registration_action(&[page], target), Action::Decline);
        assert_eq!(registration_action(&[exclusive], target), Action::Decline);
        assert_eq!(removal(new, false, &[new]), None);
        assert_eq!(removal(new, true, &[foreign]), None);
        let remove = removal(new, true, &[new]).unwrap();
        assert!(remove.hwndTarget.is_invalid());
        assert_eq!(remove.dwFlags, RIDEV_REMOVE);
    }

    #[test]
    fn deltas_use_the_capture_window_scale_and_need_no_screen_coordinates() {
        assert_eq!(logical_delta([30, -12], 1.), point(px(30.), px(-12.)));
        assert_eq!(logical_delta([30, -12], 1.5), point(px(20.), px(-8.)));
        assert_eq!(logical_delta([30, -12], 2.), point(px(15.), px(-6.)));
    }

    #[test]
    fn normal_release_keeps_the_tail_but_loss_discards_it() {
        let state = RefCell::new(StreamState {
            hwnd: HWND::default(),
            device: HANDLE::default(),
            scale: 1.,
            registration: None,
            checked: Instant::now(),
            batch: RelativeMotionBatch {
                status: RelativeMotionStatus::Active,
                samples: vec![RelativeMotion {
                    delta: logical_delta([1, 0], 1.),
                    modifiers: Modifiers::default(),
                    keys: RelativeKeys::default(),
                }],
            },
        });
        stop(&state, RelativeMotionStatus::Released);
        assert_eq!(state.borrow().batch.samples.len(), 1);
        stop(&state, RelativeMotionStatus::Cancelled);
        assert!(state.borrow().batch.samples.is_empty());
        assert!(state.borrow().registration.is_none());
    }

    #[test]
    fn overflow_cannot_become_a_successful_release() {
        let state = RefCell::new(StreamState {
            hwnd: HWND::default(),
            device: HANDLE::default(),
            scale: 1.,
            registration: None,
            checked: Instant::now(),
            batch: RelativeMotionBatch::default(),
        });
        let sample = RelativeMotion {
            delta: logical_delta([10, 0], 1.),
            modifiers: Modifiers::default(),
            keys: RelativeKeys::default(),
        };
        for _ in 0..MAX_PENDING {
            assert!(enqueue(&mut state.borrow_mut().batch, sample).is_ok());
        }
        let overflow = enqueue(&mut state.borrow_mut().batch, sample)
            .err()
            .unwrap();
        stop(&state, overflow);
        stop(&state, RelativeMotionStatus::Released);
        assert!(state.borrow().batch.status == RelativeMotionStatus::Cancelled);
        assert!(state.borrow().batch.samples.is_empty());
    }

    #[test]
    fn only_an_unambiguous_hardware_mouse_matches_the_stream() {
        use windows::Win32::UI::Input::{IMDT_PEN, IMDT_TOUCH, IMO_INJECTED, RIM_TYPEKEYBOARD};

        let mut source = INPUT_MESSAGE_SOURCE {
            deviceType: IMDT_MOUSE,
            originId: IMO_HARDWARE,
        };
        assert!(hardware_mouse(source, 0));
        assert!(!hardware_mouse(source, 0xff51_5780));
        for source_type in [IMDT_PEN, IMDT_TOUCH] {
            source.deviceType = source_type;
            assert!(!hardware_mouse(source, 0));
        }
        source.deviceType = IMDT_MOUSE;
        source.originId = IMO_INJECTED;
        assert!(!hardware_mouse(source, 0));
        assert!(!hardware_mouse(INPUT_MESSAGE_SOURCE::default(), 0));

        let first = RAWINPUTDEVICELIST {
            hDevice: HANDLE(1 as _),
            dwType: RIM_TYPEMOUSE,
        };
        let second = RAWINPUTDEVICELIST {
            hDevice: HANDLE(2 as _),
            ..first
        };
        let keyboard = RAWINPUTDEVICELIST {
            dwType: RIM_TYPEKEYBOARD,
            ..second
        };
        assert_eq!(unambiguous_mouse(&[]), None);
        assert_eq!(unambiguous_mouse(&[first, second]), None);
        assert_eq!(unambiguous_mouse(&[first, keyboard]), Some(first.hDevice));
        for device in [first.hDevice, second.hDevice, HANDLE::default()] {
            let header = RAWINPUTHEADER {
                hDevice: device,
                ..Default::default()
            };
            assert_eq!(
                corresponds_to_mouse(header, first.hDevice),
                device == first.hDevice
            );
        }
    }
}
