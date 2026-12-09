//! Build-time distribution of the Tweeq Slint controls.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Writes the bundled controls and returns the `@tweeq` entry file.
///
/// Pass a directory inside Cargo's `OUT_DIR` from the consuming build script.
///
/// # Errors
///
/// Returns an I/O error if the directory or any bundled file cannot be written.
pub fn export_ui(destination: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(destination)?;
    let sources: &[(&str, &[u8])] = &[
        ("tweeq.slint", include_bytes!("../ui/tweeq.slint")),
        ("bridge.slint", include_bytes!("../ui/bridge.slint")),
        ("style.slint", include_bytes!("../ui/style.slint")),
        ("number.slint", include_bytes!("../ui/number.slint")),
        ("scrub.slint", include_bytes!("../ui/scrub.slint")),
        ("angle.slint", include_bytes!("../ui/angle.slint")),
        ("color.slint", include_bytes!("../ui/color.slint")),
        ("button.slint", include_bytes!("../ui/button.slint")),
        ("boolean.slint", include_bytes!("../ui/boolean.slint")),
        ("string.slint", include_bytes!("../ui/string.slint")),
        ("choice.slint", include_bytes!("../ui/choice.slint")),
        ("dropdown.slint", include_bytes!("../ui/dropdown.slint")),
        ("popover.slint", include_bytes!("../ui/popover.slint")),
        ("tooltip.slint", include_bytes!("../ui/tooltip.slint")),
        ("parameter.slint", include_bytes!("../ui/parameter.slint")),
        ("vector.slint", include_bytes!("../ui/vector.slint")),
        ("timecode.slint", include_bytes!("../ui/timecode.slint")),
        ("bezier.slint", include_bytes!("../ui/bezier.slint")),
        ("shuffle.slint", include_bytes!("../ui/shuffle.slint")),
        ("code.slint", include_bytes!("../ui/code.slint")),
        ("complex.slint", include_bytes!("../ui/complex.slint")),
        ("ruler.slint", include_bytes!("../ui/ruler.slint")),
        ("timeline.slint", include_bytes!("../ui/timeline.slint")),
        ("pane-split.slint", include_bytes!("../ui/pane-split.slint")),
        (
            "pane-expandable.slint",
            include_bytes!("../ui/pane-expandable.slint"),
        ),
        ("tabs.slint", include_bytes!("../ui/tabs.slint")),
        ("modal.slint", include_bytes!("../ui/modal.slint")),
        ("root.slint", include_bytes!("../ui/root.slint")),
        (
            "pane-floating.slint",
            include_bytes!("../ui/pane-floating.slint"),
        ),
        (
            "command-palette.slint",
            include_bytes!("../ui/command-palette.slint"),
        ),
        (
            "search-popup.slint",
            include_bytes!("../ui/search-popup.slint"),
        ),
        ("pane-zui.slint", include_bytes!("../ui/pane-zui.slint")),
        ("app.slint", include_bytes!("../ui/app.slint")),
        ("Geist.ttf", include_bytes!("../ui/Geist.ttf")),
        ("GeistMono.ttf", include_bytes!("../ui/GeistMono.ttf")),
        ("Geist-OFL.txt", include_bytes!("../ui/Geist-OFL.txt")),
    ];
    for &(name, source) in sources {
        let file = destination.join(name);
        if fs::read(&file).is_ok_and(|old| old == source) {
            continue;
        }
        fs::write(file, source)?;
    }
    Ok(destination.join("tweeq.slint"))
}
