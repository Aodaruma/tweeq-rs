<div align="center">

<img src="./assets/logo.svg" width="200" alt="Tweeq logo" />
<h1>Tweeq for Rust</h1>

<a href="https://aodaruma.github.io/tweeq-rs/">egui Web Gallery</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/slint/">Slint Web Gallery</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/api/">API Documentation</a> ⌇ <a href="https://github.com/sponsors/baku89">Become a Sponsor</a>

</div>

[![crates.io](https://img.shields.io/crates/v/tweeq-egui.svg)](https://crates.io/crates/tweeq-egui)
[![docs.rs](https://docs.rs/tweeq-egui/badge.svg)](https://docs.rs/tweeq-egui)
[![CI](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> [!NOTE]
> For a live demo of [the UIST paper](https://dl.acm.org/doi/10.1145/3746059.3747723), see [the original Tweeq paper page](https://baku89.github.io/tweeq/uist2025.html).

Tweeq brings parameter-tuning widgets to Rust applications using egui, Slint,
or GPUI (Windows). The ports share an editing model. Cancellation, undo, and
multi-selection vary by widget and host; see [egui alpha compatibility](#egui-alpha-compatibility).

**[Try a gallery](#try-tweeq) · [Install a crate](#installation) · [Build an example](#project-setup)**

## Table of contents

- [Try Tweeq](#try-tweeq)
- [Installation](#installation)
- [Project Setup](#project-setup)
- [Run demos from source](#run-demos-from-source)
- [Workspace](#workspace)
- [Slint gallery](#slint-gallery)
- [egui alpha compatibility](#egui-alpha-compatibility)
- [Original Tweeq and attribution](#original-tweeq-and-attribution)
- [License](#license)

## Try Tweeq

- **egui:** Open the [web gallery](https://aodaruma.github.io/tweeq-rs/).
  Scroll to **Workspace primitives** for **Timeline**, **Viewport**, and **Code**.
- **Slint:** Open the [web gallery](https://aodaruma.github.io/tweeq-rs/slint/) or download [`tweeq-slint-windows-x64.zip`](https://github.com/Aodaruma/tweeq-rs/releases/download/demo-2026-12-12/tweeq-slint-windows-x64.zip).
  - **Open Workspace:** [Open it directly in the published web gallery](https://aodaruma.github.io/tweeq-rs/slint/#workspace), click **App workspace**, or press **F6** with the gallery focused.
  - **Workspace components:** Scroll to **Workspace** for Ruler, Timeline, and Panels.
- **GPUI:** Download `tweeq-gpui-windows-x64.zip` or [run the gallery from source](#run-demos-from-source).
  Select **Workspace**, then **Timeline & Ruler**, **Panes**, or **Dialogs**.

For Windows x64, open the newest `demo-*` pre-release in
[GitHub Releases](https://github.com/Aodaruma/tweeq-rs/releases?q=demo-&expanded=true).
Download the ZIP from **Assets**, extract it, and run the `.exe`. No GitHub
account is needed. Slint uses OpenGL 2.0 or newer; GPUI uses Direct3D 11.

The direct Workspace link uses the latest Pages deployment. In a Slint preview
build, append `#workspace` to the preview gallery URL instead.

<a name="install"></a>

## Installation

Add the entries for your backend to the corresponding sections of `Cargo.toml`.

### egui dependencies

- **Published crate:** [`tweeq-egui 0.1.0-alpha.1`](https://crates.io/crates/tweeq-egui/0.1.0-alpha.1) targets egui 0.35. The API and visuals may change before `0.1.0`.
- **Toolchain:** Rust 1.92 or later.

```toml
[dependencies]
egui = "0.35"
tweeq-egui = "=0.1.0-alpha.1"
```

### Slint dependencies

- **Build dependency:** `tweeq-slint 0.2.0-alpha.2` provides the `@tweeq` UI.
- **Optional runtime dependency:** `tweeq-slint-editor 0.2.0-alpha.2` connects widgets to a Rust editing model.
- **Toolchain:** Rust 1.92 or later and Slint 1.18.1. The example uses Winit with FemtoVG.

```toml
[dependencies]
slint = { version = "=1.18.1", default-features = false, features = ["compat-1-18", "backend-winit", "renderer-femtovg"] }
# Optional: uncomment when using the Rust editing API.
# tweeq-slint-editor = "=0.2.0-alpha.2"

[build-dependencies]
tweeq-slint = "=0.2.0-alpha.2"
slint-build = "=1.18.1"
```

> If you are upgrading from `0.1.0-alpha.2`, the UI crate was named
> [`tweeq-slint-build`](https://crates.io/crates/tweeq-slint-build/0.1.0-alpha.2),
> and the Rust editing crate was named
> [`tweeq-slint`](https://crates.io/crates/tweeq-slint/0.1.0-alpha.2).

### GPUI dependencies

- **Published crate:** [`tweeq-gpui 0.1.0-alpha.2`](https://crates.io/crates/tweeq-gpui/0.1.0-alpha.2) uses `gpui-pre 0.3.15`. Use the same GPUI version in your app.
- **Toolchain:** Windows x64 (MSVC), Visual Studio C++ Build Tools, the Windows SDK, and CMake. Tested with Rust 1.100.1; the minimum version has not been established.
- **Kit:** The example below and the Windows ZIP use standard GPUI. For the optional Kit integration, see the [gallery's Kit adapter](gpui/number-demo/src/kit_style.rs).

```toml
[dependencies]
gpui = { package = "gpui-pre", version = "=0.3.15" }
gpui_platform = { package = "gpui-pre-platform", version = "=0.3.15", default-features = false, features = ["runtime_shaders"] }
tweeq-gpui = "=0.1.0-alpha.2"
```

## Project Setup

**Examples:** [egui](#egui-integration) · [Slint](#slint-integration) · [GPUI](#gpui-integration)

To try an example with the published crates, run `cargo new <name>` and add
the matching dependencies from [Installation](#installation).

### egui integration

This native example shows an opacity field and prints its edit events.

1. Add `eframe = "0.35"` under `[dependencies]`.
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

### Slint integration

This click counter uses the Slint UI crate without the optional Rust editor.

1. Add `build.rs` to register `@tweeq` and compile the UI.
2. Save the button as `ui/app.slint`.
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

### GPUI integration

This example opens a GPUI window with a host-owned number. Press Esc while
editing to restore its starting value.

1. Add the [GPUI dependencies](#gpui-dependencies).
2. Save the example below as `src/main.rs`, then run `cargo run` on Windows.

<details>
<summary>GPUI number field — src/main.rs</summary>

```rust
use std::{cell::Cell, rc::Rc};

use gpui::{AppContext as _, QuitMode, WindowOptions};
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
            .expect("open number window");
            cx.activate(true);
        });
}
```

</details>

The host stores the model value, applies previews on `Update`, and keeps the
final value on `Commit`. The [GPUI gallery host](gpui/number-demo/src/windows.rs)
shows subscriptions tied to a view and undo history. See the
[GPUI integration guide](gpui/README.md) for more controls.

<a name="demo-and-documentation"></a>

## Run demos from source

These commands run the galleries from a clone of this repository:

- **Native egui or Slint:** From the repository root, run `cargo run --locked -p tweeq-demo` or `cargo run --locked -p tweeq-slint-demo`.
- **Web egui or Slint:** Install [Trunk](https://github.com/trunk-rs/trunk) and the `wasm32-unknown-unknown` Rust target. From `crates/tweeq-demo` or `crates/tweeq-slint-demo`, run `trunk serve index.html --locked`.
- **Windows GPUI:** Run one of the commands below. The `gpui/` workspace pins Rust 1.100.1.

```powershell
cd gpui
cargo run --locked -p tweeq-gpui-number-demo
cargo run --locked -p tweeq-gpui-number-demo --features kit
```

- [Run the Slint gallery on Windows or in a local browser](crates/tweeq-slint-demo/README.md)
- [Windows demo build workflow](https://github.com/Aodaruma/tweeq-rs/actions/workflows/demo.yml)
- [API documentation](https://docs.rs/tweeq-egui)
- [Architecture and port records](docs/rust-port/README.md)
- [Slint support and the transition to tweeq-rs](docs/slint-support-plan.md)
- [Research and design background](docs/research.md)

The egui gallery contains every implemented control and keeps its configuration
inside the component canvas so native and WASM behavior can be compared with
the same public API.

## Workspace

The [root Cargo workspace](Cargo.toml) contains the shared editing model,
the egui and Slint ports, and their demos. Use `tweeq-core` on its own for
renderer-independent editing and gestures.

| Crate | Purpose | Distribution |
|---|---|---|
| [`tweeq-core`](https://crates.io/crates/tweeq-core) | Renderer-independent IDs, edit sessions, selection, gestures, validation, and transforms | crates.io |
| [`tweeq-egui`](https://crates.io/crates/tweeq-egui) | egui widgets, theme, overlays, pointer policy, and adapters | crates.io |
| [`tweeq-demo`](crates/tweeq-demo) | Native/WASM interactive component gallery | [Try egui](#try-tweeq) |
| [`tweeq-slint`](crates/tweeq-slint/README.md) | Slint widgets imported through `@tweeq` | [crates.io](https://crates.io/crates/tweeq-slint/0.2.0-alpha.2) |
| [`tweeq-slint-editor`](crates/tweeq-slint-editor/README.md) | Slint editing logic and Rust API | [crates.io](https://crates.io/crates/tweeq-slint-editor/0.2.0-alpha.2) |
| [`tweeq-slint-demo`](crates/tweeq-slint-demo) | Slint gallery for Windows and the web | [Try Slint](#try-tweeq) |

The [separate GPUI workspace](gpui/Cargo.toml) contains the
[`tweeq-gpui` library](gpui/tweeq-gpui) and the
[`tweeq-gpui-number-demo` gallery](gpui/number-demo). See [Try Tweeq](#try-tweeq)
for the Windows download.

The `tweeq-egui` library depends only on `egui` and `tweeq-core`; `eframe` is confined
to the demo. Native and WASM builds expose the same widget API.

<a name="slint-&#x03B1;&#x7248;"></a>

## Slint gallery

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

## egui alpha compatibility

Number, Angle/Rotary, Boolean, text, choice, vector/geometry, time, color, and
advanced input families are implemented. The egui gallery logs edit events;
it does not provide gallery-wide undo. Esc handling varies by widget, and
numeric multi-selection does not extend to grouped color edits as in the
[Slint gallery](#slint-gallery). Platform pointer-grab behavior and some
visual details, such as the Size constraint icon, also differ from the
browser reference.
See the [compatibility report](docs/rust-port/compatibility-report.md) for the
current contract and documented substitutions.

## Original Tweeq and attribution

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

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md). The Geist and Geist
Mono fonts bundled with the Slint widgets are distributed under the
[SIL Open Font License 1.1](crates/tweeq-slint/ui/Geist-OFL.txt).
