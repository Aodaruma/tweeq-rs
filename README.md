<div align="center">

<img src="./assets/logo.svg" width="200" alt="Tweeq logo" />
<h1>Tweeq for Rust</h1>

<a href="https://aodaruma.github.io/tweeq-rs/">egui Web Gallery</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/slint/">Legacy Slint Web Demo</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/api/">API Documentation</a> ⌇ <a href="https://github.com/sponsors/baku89">Become a Sponsor</a>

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

## Try Tweeq

- **egui:** Try the [web gallery](https://aodaruma.github.io/tweeq-rs/) in your browser.
- **Slint:** Try Number, Angle, and Color in the [legacy web demo](https://aodaruma.github.io/tweeq-rs/slint/). For the expanded gallery on Windows x64, download `tweeq-slint-windows-x64.zip`.
- **GPUI:** Download `tweeq-gpui-windows-x64.zip` to try the standard gallery on Windows x64.

Open the latest `demo-*` pre-release in the [GitHub Releases demo list](https://github.com/Aodaruma/tweeq-rs/releases?q=demo-&expanded=true).
Download the ZIP from **Assets**, extract it, and run the included `.exe`. No
GitHub account is needed. The Slint gallery requires a driver that supports
OpenGL 2.0; the GPUI gallery uses Direct3D 11.

<a name="slint-&#x306E;ui&#x90E8;&#x54C1;&#x3092;&#x4F7F;&#x3046;"></a>

## Slint integration

To use `@tweeq` in `.slint` files, add the `tweeq-slint` UI crate as a build
dependency. This example uses `0.2.0-alpha.1` with Slint 1.18.1 and requires
Rust 1.92 or later.

```toml
[build-dependencies]
tweeq-slint = "=0.2.0-alpha.1"
slint-build = "=1.18.1"
```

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

In `ui/app.slint`, write `import { TweeqNumber } from "@tweeq";`. To use the
Rust `Editor` and related APIs, add `tweeq-slint-editor = "=0.2.0-alpha.1"` as
a regular dependency. See the [Slint integration guide](crates/tweeq-slint/README.md)
and the [example app that builds against the published crates](tests/slint-consumer).

> If you are upgrading from `0.1.0-alpha.2`, the UI crate was named
> [`tweeq-slint-build`](https://crates.io/crates/tweeq-slint-build/0.1.0-alpha.2),
> and the Rust editing crate was named
> [`tweeq-slint`](https://crates.io/crates/tweeq-slint/0.1.0-alpha.2).

## Install

> `tweeq-egui 0.1.0-alpha.1` is an API preview. The public API and visual details may
> change before `0.1.0`.

```sh
cargo add tweeq-egui@0.1.0-alpha.1
```

The crate requires Rust 1.92 or newer. Applications that only need the
renderer-independent edit and gesture model can depend on
[`tweeq-core`](https://crates.io/crates/tweeq-core) directly.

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

## GPUI integration

[`tweeq-gpui 0.1.0-alpha.2`](https://crates.io/crates/tweeq-gpui/0.1.0-alpha.2)
provides Tweeq widgets and workspace components for Windows x64 (MSVC).

```sh
cargo add tweeq-gpui@0.1.0-alpha.2
```

If your app uses GPUI types directly, use the matching `gpui-pre` 0.3.15
dependency. The separate `gpui/` workspace pins Rust 1.100.1; a minimum
supported Rust version for the crate has not been established. Source builds
require the Visual Studio C++ Build Tools, Windows SDK, and CMake.

GPUI Kit is an optional integration for the gallery. To run the standard or
Kit gallery from source:

```powershell
cd gpui
cargo run --locked -p tweeq-gpui-number-demo
cargo run --locked -p tweeq-gpui-number-demo --features kit
```

See the [GPUI gallery and integration guide](gpui/README.md) for examples.

## Demo and documentation

- Run the native egui gallery: `cargo run -p tweeq-demo`
- Run the egui web gallery: `cd crates/tweeq-demo && trunk serve index.html --open`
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

| Crate | Purpose | Distribution |
|---|---|---|
| [`tweeq-core`](https://crates.io/crates/tweeq-core) | Renderer-independent IDs, edit sessions, selection, gestures, validation, and transforms | crates.io |
| [`tweeq-egui`](https://crates.io/crates/tweeq-egui) | egui widgets, theme, overlays, pointer policy, and adapters | crates.io |
| `tweeq-demo` | Native/WASM interactive component gallery | Repository only |
| [`tweeq-slint`](crates/tweeq-slint/README.md) | Slint widgets imported through `@tweeq` | [crates.io](https://crates.io/crates/tweeq-slint/0.2.0-alpha.1) |
| [`tweeq-slint-editor`](crates/tweeq-slint-editor/README.md) | Slint editing logic and Rust API | [crates.io](https://crates.io/crates/tweeq-slint-editor/0.2.0-alpha.1) |
| `tweeq-slint-demo` | Slint gallery for Windows and the web | Demo |

The `tweeq-egui` library depends only on `egui` and `tweeq-core`; `eframe` is confined
to the demo. Native and WASM builds expose the same widget API.

<a name="slint-&#x03B1;&#x7248;"></a>

## Slint gallery

The Windows release and a locally built web gallery both include inputs such
as Number, Angle, and Color, plus examples of panes, modal dialogs, Timeline,
and a zoomable user interface (ZUI). Enable **Pointer lock** to lock the
pointer during relative drags.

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
