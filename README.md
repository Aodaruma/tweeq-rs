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

Tweeq brings parameter-tuning widgets to Rust applications. The egui and Slint
ports share gesture logic and edit events, with support for cancellation, undo,
and multi-selection.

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

- **egui:** Try the [web gallery](https://aodaruma.github.io/tweeq-rs/) in your browser.
- **Slint:** Try the [web gallery](https://aodaruma.github.io/tweeq-rs/slint/) in your browser, or download `tweeq-slint-windows-x64.zip` for Windows x64.
- **GPUI:** Download `tweeq-gpui-windows-x64.zip` to try the standard gallery on Windows x64.

Open the latest `demo-*` pre-release in the [GitHub Releases demo list](https://github.com/Aodaruma/tweeq-rs/releases?q=demo-&expanded=true).
Download the ZIP from **Assets**, extract it, and run the included `.exe`. No
GitHub account is needed. The Slint gallery requires a driver that supports
OpenGL 2.0; the GPUI gallery uses Direct3D 11.

<a name="install"></a>

## Installation

Choose the backend your application already uses and add its entries to
`Cargo.toml`.

### egui dependencies

The published `tweeq-egui 0.1.0-alpha.1` targets egui 0.35 and requires
Rust 1.92 or later. It is an API preview; the public API and visual details
may change before `0.1.0`.

```toml
[dependencies]
egui = "0.35"
tweeq-egui = "=0.1.0-alpha.1"
```

### Slint dependencies

With Rust 1.92 or later and Slint 1.18.1, add `tweeq-slint` as a build
dependency to compile the `@tweeq` UI. Add `tweeq-slint-editor` as a regular
dependency only if your Rust host uses its editing API.

```toml
[dependencies]
slint = { version = "=1.18.1", default-features = false, features = ["compat-1-18", "backend-winit", "renderer-femtovg"] }
# Optional: uncomment when using the Rust editing API.
# tweeq-slint-editor = "=0.2.0-alpha.1"

[build-dependencies]
tweeq-slint = "=0.2.0-alpha.1"
slint-build = "=1.18.1"
```

> If you are upgrading from `0.1.0-alpha.2`, the UI crate was named
> [`tweeq-slint-build`](https://crates.io/crates/tweeq-slint-build/0.1.0-alpha.2),
> and the Rust editing crate was named
> [`tweeq-slint`](https://crates.io/crates/tweeq-slint/0.1.0-alpha.2).

### GPUI dependencies

[`tweeq-gpui 0.1.0-alpha.2`](https://crates.io/crates/tweeq-gpui/0.1.0-alpha.2)
targets Windows x64 (MSVC). Source builds require the Visual Studio C++ Build
Tools, Windows SDK, and CMake. The crate was tested with Rust 1.100.1; its
minimum supported Rust version has not been established. If your host uses GPUI
types directly, use the same `gpui-pre` version as `tweeq-gpui`:

```toml
[dependencies]
gpui = { package = "gpui-pre", version = "=0.3.15" }
tweeq-gpui = "=0.1.0-alpha.2"
```

The Windows ZIP contains the standard GPUI gallery. GPUI Kit is an optional
integration of the repository gallery and is not required by `tweeq-gpui`.

## Project Setup

After adding the dependencies, connect the widgets to your existing
application. Use your application's usual run command (for a native Cargo
binary, `cargo run`).

### egui integration

Keep a `TweeqContext` in the app state and pass it to the widgets when
drawing your `egui::Ui`. Use a stable `ParamId` for each parameter:

```rust,no_run
use tweeq_egui::{Number, ParamId, TweeqContext};

fn parameter_ui(ui: &mut egui::Ui, tweeq: &mut TweeqContext, opacity: &mut f64) {
    Number::new(ParamId::from_static("opacity"), opacity)
        .range(0.0..=1.0)
        .step(0.01)
        .snap(0.1)
        .precision(3)
        .show(ui, tweeq);
}
```

The host application drains typed `Begin`, `Update`, `Commit`, and `Cancel`
events from `TweeqContext`. This keeps model mutation and undo ownership outside
the widgets.

<a name="slint-&#x306E;ui&#x90E8;&#x54C1;&#x3092;&#x4F7F;&#x3046;"></a>

### Slint integration

1. In `build.rs`, export the Tweeq UI and register it as the `@tweeq` library
   before compiling your root `.slint` file. Use your project's actual UI path.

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

2. In `ui/app.slint`, import the widgets you need, for example
   `import { TweeqNumber } from "@tweeq";`.
3. In Rust, use `slint::include_modules!()` and run the generated app component
   as usual. If using `tweeq_slint_editor::Editor`, re-export `TweeqBridge`
   from the root `.slint` file, connect its Rust input callbacks to your
   editor, and feed the resulting view data back into the widgets.

See the [Slint integration guide](crates/tweeq-slint/README.md) and the
[standalone app tested against packaged crates](tests/slint-consumer) for
the complete setup.

### GPUI integration

In your GPUI view, create a control such as `Number::new` with a stable
`ParamId` and a closure that reads the current model value. Keep the
`EditEvent` subscription in the host: apply previews, commit changes to
history, and restore the starting value on cancellation. The
[GPUI integration guide](gpui/README.md) and
[gallery host](gpui/number-demo/src/windows.rs) show that wiring.

<a name="demo-and-documentation"></a>

## Run demos from source

These commands are for a checkout of this repository. Run the native egui or
Slint gallery from the repository root:

```sh
cargo run --locked -p tweeq-demo
cargo run --locked -p tweeq-slint-demo
```

For a local web gallery, install [Trunk](https://github.com/trunk-rs/trunk) and the
`wasm32-unknown-unknown` Rust target. Choose either `crates/tweeq-demo` (egui)
or `crates/tweeq-slint-demo` (Slint), then run `trunk serve index.html --locked`
in that directory.

On Windows x64, the separate `gpui/` workspace pins Rust 1.100.1. Run the
standard gallery or opt into the Kit gallery:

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

The root workspace contains the shared editing model, the egui and Slint
ports, and their demos. Applications that need only the renderer-independent
model can depend on [`tweeq-core`](https://crates.io/crates/tweeq-core) directly.

| Crate | Purpose | Distribution |
|---|---|---|
| [`tweeq-core`](https://crates.io/crates/tweeq-core) | Renderer-independent IDs, edit sessions, selection, gestures, validation, and transforms | crates.io |
| [`tweeq-egui`](https://crates.io/crates/tweeq-egui) | egui widgets, theme, overlays, pointer policy, and adapters | crates.io |
| `tweeq-demo` | Native/WASM interactive component gallery | Repository only |
| [`tweeq-slint`](crates/tweeq-slint/README.md) | Slint widgets imported through `@tweeq` | [crates.io](https://crates.io/crates/tweeq-slint/0.2.0-alpha.1) |
| [`tweeq-slint-editor`](crates/tweeq-slint-editor/README.md) | Slint editing logic and Rust API | [crates.io](https://crates.io/crates/tweeq-slint-editor/0.2.0-alpha.1) |
| `tweeq-slint-demo` | Slint gallery for Windows and the web | Demo |

The separate `gpui/` workspace contains the published `tweeq-gpui` widget
library and the `tweeq-gpui-number-demo` gallery.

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
advanced input families are implemented. Platform pointer-grab behavior and a
small number of pixel-level details still differ from the browser reference.
In particular, the Size constraint icon remains a known visual follow-up.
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
