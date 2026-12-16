# tweeq-gpui

Tweeq parameter-tuning widgets for Windows GPUI applications. The library
provides numeric, color, choice, and vector controls, along with layout,
selection, and workspace components.

This alpha targets Windows x64 (MSVC). It was tested with Rust 1.100.1; the
minimum supported Rust version has not been established. Source builds need
Visual Studio C++ Build Tools with the Windows SDK and CMake.

This release uses the official `gpui` and `gpui_platform` 0.3.0 crates.
From a native host project, run:

```sh
cargo add gpui tweeq-gpui
cargo add gpui_platform
```

The Windows host also needs `fxc.exe` from the Windows SDK.

Widgets read application values and emit edit events. The host applies
previews and owns commit, cancellation, and undo. See `gpui/README.md` in the
[Tweeq repository](https://github.com/Aodaruma/tweeq-rs) for the gallery and
integration examples. GPUI Kit is an optional gallery integration.

The API may change during the alpha series. Tweeq was created by Baku
Hashimoto. See `LICENSE` and `NOTICE.md` for the MIT license and attribution.
