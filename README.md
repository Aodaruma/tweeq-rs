<div align="center">

<img src="./assets/logo.svg" width="200" alt="Tweeq logo" />
<h1>Tweeq for Rust</h1>

<a href="https://aodaruma.github.io/tweeq-rs/">egui Web Gallery</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/slint/">Slint Web Gallery</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/api/">API Documentation</a> ⌇ <a href="https://github.com/sponsors/baku89">Become a Sponsor (@baku89)</a>

</div>

[![crates.io](https://img.shields.io/crates/v/tweeq-egui.svg)](https://crates.io/crates/tweeq-egui)
[![docs.rs](https://docs.rs/tweeq-egui/badge.svg)](https://docs.rs/tweeq-egui)
[![CI](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> [!NOTE]
> For a live demo of [the UIST paper](https://dl.acm.org/doi/10.1145/3746059.3747723), see [the original Tweeq paper page](https://baku89.github.io/tweeq/uist2025.html).

Tweeq brings parameter-tuning widgets to Rust applications using egui, Slint,
or GPUI (Windows). Choose the backend your app already uses. Add its dependencies,
then run a standalone example or use it as a starting point in your existing app.

The ports share an editing model. Cancellation, undo, and multi-selection vary by
widget and host. For egui-specific differences, see
[7. egui alpha compatibility](#7-egui-alpha-compatibility).

**[1. Try Tweeq](#1-try-tweeq) · [2. Installation](#2-installation) · [3. Build an example](#3-build-an-example)**

## Table of contents

- [1. Try Tweeq](#1-try-tweeq)
- [2. Installation](#2-installation)
  - [2.1 egui dependencies](#21-egui-dependencies)
  - [2.2 Slint dependencies](#22-slint-dependencies)
  - [2.3 GPUI dependencies](#23-gpui-dependencies)
- [3. Build an example](#3-build-an-example)
  - [3.1 egui integration](#31-egui-integration)
  - [3.2 Slint integration](#32-slint-integration)
  - [3.3 GPUI integration](#33-gpui-integration)
- [4. Run demos from source](#4-run-demos-from-source)
- [5. Cargo workspaces](#5-cargo-workspaces)
- [6. Slint gallery controls](#6-slint-gallery-controls)
- [7. egui alpha compatibility](#7-egui-alpha-compatibility)
- [8. Original Tweeq and attribution](#8-original-tweeq-and-attribution)
- [9. License](#9-license)

<a name="try-tweeq"></a>

## 1. Try Tweeq

**Web**

- [egui gallery](https://aodaruma.github.io/tweeq-rs/)
- [Slint gallery](https://aodaruma.github.io/tweeq-rs/slint/) ·
  [Open App workspace](https://aodaruma.github.io/tweeq-rs/slint/#workspace) or
  press **F6** with the gallery focused. For a web preview, append `#workspace`
  to its gallery URL.

**Desktop**

Open [GitHub Releases](https://github.com/Aodaruma/tweeq-rs/releases), pick the
newest `demo-*` pre-release, and check **Assets** for your OS. Prebuilt demos
are Windows x64 only:

- `tweeq-slint-windows-x64.zip` (OpenGL 2.0 or newer)
- `tweeq-gpui-windows-x64.zip` (Direct3D 11)

Extract the ZIP and run the `.exe`. On Linux, you can build the egui gallery
from source (see [4. Run demos from source](#4-run-demos-from-source)). On
macOS, use the web galleries above.

<a name="install"></a>
<a name="installation"></a>

## 2. Installation

From the root of your Cargo project, run the commands for one UI framework.
If you need a new project, start with [3. Build an example](#3-build-an-example).
Cargo prefers compatible stable releases when available.

<a name="egui-dependencies"></a>

### 2.1 egui dependencies

Requires Rust 1.95 or later.

```sh
cargo add egui tweeq-egui
```

<a name="slint-dependencies"></a>

### 2.2 Slint dependencies

Keep `slint` and `slint-build` on the same version. Cargo can select Slint 1.18
on Rust 1.92; Slint 1.19 requires Rust 1.95 or later.

```sh
cargo add slint --no-default-features --features compat-1-18,backend-winit,renderer-femtovg
cargo add --build slint-build tweeq-slint
```

For Rust-backed inputs, also run `cargo add tweeq-slint-editor`.

<a name="gpui-dependencies"></a>

### 2.3 GPUI dependencies

Requires Windows x64 (MSVC), Visual Studio C++ Build Tools, the Windows SDK
(including `fxc.exe`), and CMake. Tested on Rust 1.100.1; the minimum is unknown.

```sh
cargo add gpui tweeq-gpui
```

<a name="project-setup"></a>

## 3. Build an example

For a new project, run `cargo new <name>`, then change into the new directory
with `cd <name>`. Run the matching `cargo add` commands in
[2. Installation](#2-installation) to update the project's `Cargo.toml`. After
saving the example files, run `cargo run` from the same directory.

<a name="egui-integration"></a>

### 3.1 egui integration

This native example shows an opacity field and prints its edit events.

1. For a new native app, run `cargo add eframe`.
2. Save the example below as `src/main.rs`, then run `cargo run`.

<details>
<summary>egui opacity field — src/main.rs</summary>

```rust
use tweeq_egui::{Number, ParamId, TweeqContext};

fn parameter_ui(ui: &mut egui::Ui, tweeq: &mut TweeqContext, opacity: &mut f64) {
    Number::new(ParamId::from_static("opacity"), opacity)
        .range(0.0..=1.0)
        .step(0.01)
        .snap(0.1)
        .precision(3)
        .show(ui, tweeq);
}

#[derive(Default)]
struct Demo {
    tweeq: TweeqContext,
    opacity: f64,
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.tweeq.begin_frame();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("Opacity");
            parameter_ui(ui, &mut self.tweeq, &mut self.opacity);
        });
        for edit in self.tweeq.drain_events() {
            eprintln!("{edit:?}");
        }
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Tweeq opacity",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::<Demo>::default())),
    )
}
```

</details>

In an existing app, keep `TweeqContext` in app state and use a stable `ParamId`
for each parameter. The host owns undo history. See the
[egui gallery host](crates/tweeq-demo/src/lib.rs) for an app that handles the
`Begin`, `Update`, `Commit`, and `Cancel` events.

<a name="slint-&#x306E;ui&#x90E8;&#x54C1;&#x3092;&#x4F7F;&#x3046;"></a>
<a name="slint-integration"></a>

### 3.2 Slint integration

This click counter uses the Slint UI crate without the optional Rust editor.

1. Add `build.rs` to register `@tweeq` and compile the UI.
2. Create a `ui` directory in the new project's root, then save the button as
   `ui/app.slint`.
3. Save the launcher as `src/main.rs`, then run `cargo run`.

<details>
<summary>Slint click counter — all three files</summary>

**`build.rs`**

```rust
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let entry = tweeq_slint::export_ui(&out.join("tweeq-ui"))?;
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(std::collections::HashMap::from([("tweeq".into(), entry)]));
    slint_build::compile_with_config("ui/app.slint", config)?;
    Ok(())
}
```

**`ui/app.slint`**

```slint
import { TweeqButton } from "@tweeq";

export component App inherits Window {
    width: 240px;
    height: 100px;
    property <int> count: 0;

    TweeqButton {
        width: 100%;
        height: 100%;
        label: "Clicks: " + root.count;
        activated => { root.count += 1; }
    }
}
```

**`src/main.rs`**

```rust
use slint::ComponentHandle;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    App::new()?.run()
}
```

</details>

For a Rust-backed input such as `TweeqNumber`, re-export `TweeqBridge` from
the root `.slint` file, connect its input callbacks to
`tweeq_slint_editor::Editor`, and pass the view data back to the widget.
See the standalone consumer's [Slint UI](tests/slint-consumer/app.slint) and
[Rust host](tests/slint-consumer/src/main.rs). From a checkout, run
[`./scripts/check-slint-consumer.ps1`](scripts/check-slint-consumer.ps1)
to compile the [consumer project](tests/slint-consumer) against packaged crates.
See also the [Slint integration guide](crates/tweeq-slint/README.md).

<a name="gpui-integration"></a>

### 3.3 GPUI integration

This example uses the official GPUI crates.

1. For a new app, run `cargo add gpui_platform`.
2. Save the example below as `src/main.rs`, then run `cargo run` on Windows.

Press Esc while editing to restore the number's starting value.

<details>
<summary>GPUI number field — src/main.rs</summary>

```rust
use std::{cell::Cell, rc::Rc};

use gpui::{AppContext as _, QuitMode, TaskExt as _, WindowOptions};
use tweeq_gpui::{EditEvent, EditOperation, Number, NumberConstraints, ParamId};

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                let value = Rc::new(Cell::new(0.5));
                let read_value = value.clone();
                let mut before = value.get();
                let input = cx.new(|cx| {
                    Number::new(
                        ParamId::from_static("opacity"),
                        "Opacity",
                        NumberConstraints::default(),
                        move |_| read_value.get(),
                        window,
                        cx,
                    )
                });
                cx.subscribe(&input, move |input, edit: &EditEvent, cx| {
                    match edit {
                        EditEvent::Begin { .. } => before = value.get(),
                        EditEvent::Update {
                            operation: EditOperation::SetNumber(next),
                            ..
                        } => value.set(*next),
                        EditEvent::Cancel { .. } => value.set(before),
                        _ => {}
                    }
                    input.update(cx, |_, cx| cx.notify());
                })
                .detach();
                input
            })
            .detach_and_log_err(cx);
        });
}
```

</details>

The host stores the model value, applies previews on `Update`, and keeps the
final value on `Commit`. The [GPUI gallery host](gpui/number-demo/src/windows.rs)
shows subscriptions tied to a view and undo history. See the
[GPUI integration guide](gpui/README.md) for more controls.

<a name="demo-and-documentation"></a>
<a name="run-demos-from-source"></a>

## 4. Run demos from source

- **Native egui:** On Linux or Windows, run `cargo run --locked -p tweeq-demo` from the repository root.
- **Native Slint (Windows, Rust 1.92 or later):** From the repository root, run `cargo run --locked -p tweeq-slint-demo`.
- **Web egui or Slint:** Install [Trunk](https://github.com/trunk-rs/trunk) and the `wasm32-unknown-unknown` Rust target. From `crates/tweeq-demo` or `crates/tweeq-slint-demo`, run `trunk serve index.html --locked`.
- **Windows GPUI:** The `gpui/` workspace pins Rust 1.100.1. The optional `kit` feature uses GPUI Kit 1.0.

```powershell
cd gpui
cargo run --locked -p tweeq-gpui-number-demo
cargo run --locked -p tweeq-gpui-number-demo --features kit
```

- [Run the Slint gallery on Windows or in a local browser](crates/tweeq-slint-demo/README.md)
- [egui API documentation on docs.rs](https://docs.rs/tweeq-egui)

<a name="workspace"></a>

## 5. Cargo workspaces

The [root Cargo workspace](Cargo.toml) contains the shared editing model,
the egui and Slint ports, and their demos. Use `tweeq-core` on its own for
renderer-independent editing and gestures.

| Crate | Purpose | Distribution |
|---|---|---|
| [`tweeq-core`](https://crates.io/crates/tweeq-core) | Renderer-independent IDs, edit sessions, selection, gestures, validation, and transforms | crates.io |
| [`tweeq-egui`](https://crates.io/crates/tweeq-egui) | egui widgets, theme, overlays, pointer policy, and adapters | crates.io |
| [`tweeq-demo`](crates/tweeq-demo) | Native/WASM interactive component gallery | [1. Try Tweeq](#1-try-tweeq) |
| [`tweeq-slint`](crates/tweeq-slint/README.md) | Slint widgets imported through `@tweeq` | [crates.io](https://crates.io/crates/tweeq-slint) |
| [`tweeq-slint-editor`](crates/tweeq-slint-editor/README.md) | Slint editing logic and Rust API | [crates.io](https://crates.io/crates/tweeq-slint-editor) |
| [`tweeq-slint-demo`](crates/tweeq-slint-demo) | Slint gallery for Windows and the web | [1. Try Tweeq](#1-try-tweeq) |

The [separate GPUI workspace](gpui/Cargo.toml) contains the
[`tweeq-gpui` library](gpui/tweeq-gpui) and the
[`tweeq-gpui-number-demo` gallery](gpui/number-demo). See [1. Try Tweeq](#1-try-tweeq)
for the Windows download.

- [Architecture and port records](docs/rust-port/README.md)
- [Slint support and the transition to tweeq-rs](docs/slint-support-plan.md)
- [Research and design background](docs/research.md)

<a name="slint-&#x03B1;&#x7248;"></a>
<a name="slint-gallery"></a>

## 6. Slint gallery controls

The Windows and web galleries both include inputs such as Number, Angle, and
Color, plus examples of panes, modal dialogs, Timeline, and a zoomable user
interface (ZUI). Enable **Pointer lock** to lock the pointer during relative drags.

Click a color swatch to open its picker. Ctrl-click or Shift-click to select
multiple colors, then drag a selected swatch to apply the same adjustment
relative to each color's starting value. Use these keys during the drag to
switch channels:

| Keys | Channels |
|---|---|
| None | Horizontal: saturation; vertical: value |
| H, F, or Shift | Hue |
| S or V | Saturation or value, respectively |
| R, G, or B | Red, green, or blue, respectively |
| A or Alt | Opacity |

Press Esc to cancel. Once committed, an edit to multiple colors can be undone
in one step.

<a name="egui-alpha-compatibility"></a>

## 7. egui alpha compatibility

Number, Angle/Rotary, Boolean, text, choice, vector/geometry, time, color, and
advanced input families are implemented. The egui gallery logs edit events;
it does not provide gallery-wide undo. Esc handling varies by widget, and the
egui gallery supports numeric multi-selection but not the grouped color edits
described in [6. Slint gallery controls](#6-slint-gallery-controls). Platform
pointer-grab behavior and some visual details, such as the Size constraint icon,
also differ from the browser reference.

See the [historical compatibility report](docs/rust-port/compatibility-report.md)
for the Phase 5 assessment and the
[Rust-only switch record](docs/rust-port/phase-6-rust-switch.md) for the accepted
alpha limitations.

<a name="original-tweeq-and-attribution"></a>

## 8. Original Tweeq and attribution

[Tweeq](https://baku89.github.io/tweeq/) was created by Baku Hashimoto and
developed with Jun Kato as parameter-tuning GUI research for creative
professionals. This Rust port is distributed under the same MIT license and
retains the original copyright notice.

The final Vue/TypeScript tree before the Rust-only switch is preserved by the
annotated Git tag [`vue-final-reference`](https://github.com/Aodaruma/tweeq-rs/tree/vue-final-reference).
The upstream browser implementation remains available at
[baku89/tweeq](https://github.com/baku89/tweeq).

If this work supports academic research, see [`CITATION.cff`](CITATION.cff) and
the [UIST 2025 paper](https://doi.org/10.1145/3746059.3747723).

<a name="license"></a>

## 9. License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md). The Geist and Geist
Mono fonts bundled with the Slint widgets are distributed under the
[SIL Open Font License 1.1](crates/tweeq-slint/ui/Geist-OFL.txt).
