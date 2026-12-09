use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tweeq_slint_editor::{command_indices, remember_command};

include!(concat!(env!("OUT_DIR"), "/app-tools.rs"));

#[cfg(target_arch = "wasm32")]
fn install_capture_cancel(window: &AppToolsHost) -> Result<(), slint::PlatformError> {
    use wasm_bindgen::{JsCast, closure::Closure};

    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("canvas"))
        .ok_or("missing app tools canvas")?;
    let weak = window.as_weak();
    let cancel = Closure::<dyn FnMut()>::new(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_cancel_capture();
        }
    });
    for name in ["pointercancel", "lostpointercapture"] {
        canvas
            .add_event_listener_with_callback_and_bool(name, cancel.as_ref().unchecked_ref(), true)
            .map_err(|_| "cannot register the app tools pointer listener")?;
    }
    // The fixture has a single canvas for the lifetime of the page.
    cancel.forget();
    Ok(())
}

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(target_arch = "wasm32")]
    {
        let backend = i_slint_backend_winit::Backend::builder()
            .with_renderer_name("femtovg")
            .with_spawn_event_loop(true)
            .build()?;
        slint::platform::set_platform(Box::new(backend)).map_err(|error| error.to_string())?;
    }
    let window = AppToolsHost::new()?;
    window.on_find(|commands, history, query| {
        let commands: Vec<_> = commands.iter().collect();
        let history: Vec<_> = history.iter().collect();
        let positions = command_indices(
            &query,
            commands
                .iter()
                .map(|command| (command.id.as_str(), command.label.as_str())),
            history.iter().map(SharedString::as_str),
        );
        ModelRc::new(VecModel::from(
            positions
                .into_iter()
                .filter_map(|index| i32::try_from(index).ok())
                .collect::<Vec<_>>(),
        ))
    });
    window.on_remember(|id, history| {
        let history: Vec<_> = history.iter().collect();
        ModelRc::new(VecModel::from(
            remember_command(&id, history.iter().map(SharedString::as_str))
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        ))
    });
    #[cfg(target_arch = "wasm32")]
    {
        install_capture_cancel(&window)?;
        window.show()?;
        slint::run_event_loop()
    }
    #[cfg(not(target_arch = "wasm32"))]
    window.run()
}
