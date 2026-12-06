use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, ReleaseCapture, VK_LBUTTON},
        WindowsAndMessaging::{SendMessageW, WM_LBUTTONUP},
    },
};

pub(crate) fn release_then_mouse_up(window: &Window, cx: &App) {
    let handle = HasWindowHandle::window_handle(window).expect("Win32 window handle");
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        unreachable!("Windows capture check requires an HWND");
    };
    let hwnd = handle.hwnd.get();
    let point = window.mouse_position();
    let scale = window.scale_factor();
    let x = (f32::from(point.x) * scale).round() as i16;
    let y = (f32::from(point.y) * scale).round() as i16;
    let point = LPARAM((u32::from(x as u16) | (u32::from(y as u16) << 16)) as isize);

    // Run after GPUI returns from the native mouse-move callback so its input
    // handler is available for the nested native mouse-up message.
    cx.foreground_executor()
        .spawn(async move {
            // SAFETY: Runs on the UI thread. Check the live capture owner
            // before sending a pointer-free message only to our own window.
            unsafe {
                let hwnd = HWND(hwnd as _);
                if GetCapture() != hwnd || GetAsyncKeyState(i32::from(VK_LBUTTON.0)) >= 0 {
                    eprintln!(
                        "Capture check skipped: drag no longer owns capture with LButton down"
                    );
                    return;
                }
                ReleaseCapture().expect("release the demo's native capture");
                assert!(GetCapture().is_invalid(), "native capture was not released");
                println!("Win32 capture released while LButton down; sending WM_LBUTTONUP now");
                SendMessageW(hwnd, WM_LBUTTONUP, None, Some(point));
            }
        })
        .detach();
}
