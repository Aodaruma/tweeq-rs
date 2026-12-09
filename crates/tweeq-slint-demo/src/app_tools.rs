use slint::{ComponentHandle, Model, ModelRc, VecModel};
use tweeq_slint_editor::{command_indices, remember_command};

use super::{Gallery, GalleryAppTools, ShellCamera, TweeqBridge, shell_camera};

pub(super) fn connect(window: &Gallery) {
    window
        .global::<ShellCamera>()
        .on_motion(|base, motion| shell_camera::apply_camera_motion(&base, &motion));
    let tools = window.global::<GalleryAppTools>();
    tools.on_find(|commands, history, text| {
        let commands: Vec<_> = commands.iter().collect();
        let history: Vec<_> = history.iter().collect();
        ModelRc::new(VecModel::from(
            command_indices(
                &text,
                commands
                    .iter()
                    .map(|item| (item.id.as_str(), item.label.as_str())),
                history.iter().map(slint::SharedString::as_str),
            )
            .into_iter()
            .filter_map(|index| i32::try_from(index).ok())
            .collect::<Vec<_>>(),
        ))
    });
    tools.on_remember(|id, history| {
        let history: Vec<_> = history.iter().collect();
        ModelRc::new(VecModel::from(
            remember_command(&id, history.iter().map(slint::SharedString::as_str))
                .into_iter()
                .map(slint::SharedString::from)
                .collect::<Vec<_>>(),
        ))
    });
    window
        .global::<TweeqBridge>()
        .on_suppress_code_shortcut(|key| key.eq_ignore_ascii_case("p"));
}
