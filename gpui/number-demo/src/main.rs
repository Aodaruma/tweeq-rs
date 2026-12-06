#![deny(unsafe_code)]

#[cfg(not(windows))]
fn main() {
    eprintln!("The Tweeq GPUI Number demo currently targets Windows.");
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod a11y_check;
#[cfg(windows)]
#[allow(unsafe_code)]
mod capture_check;
#[cfg(windows)]
mod model;
#[cfg(windows)]
#[allow(unsafe_code)]
mod raw_motion;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() {
    let enable_relative_motion = std::env::args()
        .any(|arg| arg == "--relative-motion")
        .then_some(raw_motion::enable as fn(&mut gpui::App));
    let verify_a11y = std::env::args()
        .any(|arg| arg == "--verify-a11y")
        .then_some(a11y_check::verify as windows::VerifyA11y);
    windows::run(enable_relative_motion, verify_a11y);
}
