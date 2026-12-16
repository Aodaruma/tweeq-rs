# tweeq-egui

Tweeq-style parameter-tuning widgets for egui.

This release requires Rust 1.95 or later and uses egui 0.38.1. Use the
same egui 0.38 series in your app.

```sh
cargo add egui tweeq-egui
```

For a new app using eframe, also run `cargo add eframe` and use eframe 0.38.

```rust,no_run
use tweeq_egui::{Number, ParamId, TweeqContext};

fn ui(ui: &mut egui::Ui, context: &mut TweeqContext, opacity: &mut f64) {
    Number::new(ParamId::from_static("opacity"), opacity)
        .range(0.0..=1.0)
        .step(0.01)
        .snap(0.1)
        .precision(3)
        .show(ui, context);
}
```

Run `cargo run --locked -p tweeq-demo` from the repository root for the interactive
native gallery. Native and WASM use the same public widget API.

This is an alpha port. Platform pointer-grab behavior and some pixel-level
details differ from the browser reference. See the
[compatibility report](https://github.com/Aodaruma/tweeq-rs/blob/main/docs/rust-port/compatibility-report.md)
for the current contract and known substitutions.

Licensed under MIT. Tweeq was created by Baku Hashimoto; see `NOTICE.md` for
attribution and port status.
