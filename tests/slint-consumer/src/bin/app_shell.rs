use slint::ComponentHandle;

include!(concat!(env!("OUT_DIR"), "/app-shell.rs"));
#[path = "../../shell_camera.rs"]
mod shell_camera;

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(any(windows, target_arch = "wasm32"))]
    let touch = shell_camera::touch::ShellTouch::default();
    #[cfg(windows)]
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_custom_application_handler(touch.clone())
        .select()?;
    #[cfg(target_arch = "wasm32")]
    {
        let backend = i_slint_backend_winit::Backend::builder()
            .with_renderer_name("femtovg")
            .with_spawn_event_loop(true)
            .with_custom_application_handler(Box::new(touch.clone()))
            .build()?;
        slint::platform::set_platform(Box::new(backend)).map_err(|error| error.to_string())?;
    }
    let window = AppShellHost::new()?;
    #[cfg(any(windows, target_arch = "wasm32"))]
    touch.connect(
        &window,
        AppShellHost::invoke_shell_accepts_touch_at,
        AppShellHost::set_shell_touch_blocked,
    );
    window
        .global::<ShellCamera>()
        .on_motion(|base, motion| shell_camera::apply_camera_motion(&base, &motion));
    #[cfg(target_arch = "wasm32")]
    {
        window.show()?;
        slint::run_event_loop()
    }
    #[cfg(not(target_arch = "wasm32"))]
    window.run()
}
