<div align="center">

<img src="./assets/logo.svg" width="200" alt="Tweeq logo" />
<h1>Tweeq for Rust</h1>

<a href="https://aodaruma.github.io/tweeq-rs/">eguiギャラリー</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/slint/">Slint旧Webデモ</a> ⌇ <a href="https://aodaruma.github.io/tweeq-rs/api/">APIドキュメント</a> ⌇ <a href="https://github.com/sponsors/baku89">Become a Sponsor</a>

</div>

[![crates.io](https://img.shields.io/crates/v/tweeq-egui.svg)](https://crates.io/crates/tweeq-egui)
[![docs.rs](https://docs.rs/tweeq-egui/badge.svg)](https://docs.rs/tweeq-egui)
[![CI](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Aodaruma/tweeq-rs/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> [!NOTE]
> For a live demo of [the UIST paper](https://dl.acm.org/doi/10.1145/3746059.3747723), see [the original Tweeq paper page](https://baku89.github.io/tweeq/uist2025.html).

Tweeqのパラメーター調整部品をRustアプリで利用できます。eguiとSlintのUIが
ジェスチャー計算と編集イベントを共有し、取消・Undo・複数選択の操作を提供します。

## Try Tweeq

- **egui**：[Webギャラリー](https://aodaruma.github.io/tweeq-rs/)をブラウザーで試せます。
- **Slint**：[Webの旧デモ](https://aodaruma.github.io/tweeq-rs/slint/)では Number・Angle・Color を試せます。拡張ギャラリーは Windows x64 用の `tweeq-slint-windows-x64.zip` をお使いください。
- **GPUI**：Windows x64 用の `tweeq-gpui-windows-x64.zip` で通常版ギャラリーを試せます。

Windows版は [GitHub Releases のデモ一覧](https://github.com/Aodaruma/tweeq-rs/releases?q=demo-&expanded=true)で
最新の `demo-*` プレリリースを開き、**Assets** から対象の ZIP をダウンロードしてください。
GitHubへのログインは不要です。ZIP を展開し、中の `.exe` を実行します。
Slint 版は OpenGL 2.0 対応のグラフィックスドライバー、GPUI 版は Direct3D 11 を使います。

## Slint のUI部品を使う

`.slint` から `@tweeq` を使うには、UI配布クレート `tweeq-slint` をビルド依存に
追加します。以下は `0.2.0-alpha.1` と Slint 1.18.1 の例です。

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

`ui/app.slint` では `import { TweeqNumber } from "@tweeq";` と書けます。
Rustの `Editor` などを使う場合は、`tweeq-slint-editor = "=0.2.0-alpha.1"` を通常依存に追加します。
[Slint の組み込み手順](crates/tweeq-slint/README.md)を参照してください。

> 既刊 `0.1.0-alpha.2` から移行する場合、旧名は
> UI配布が [`tweeq-slint-build`](https://crates.io/crates/tweeq-slint-build/0.1.0-alpha.2)、
> Rust編集が [`tweeq-slint`](https://crates.io/crates/tweeq-slint/0.1.0-alpha.2) です。

> `tweeq-egui 0.1.0-alpha.1` is an API preview. The public API and visual details may
> change before `0.1.0`.

## Install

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

## Demo and documentation

- Run the native component gallery: `cargo run -p tweeq-demo`
- Run the web gallery: `cd crates/tweeq-demo && trunk serve index.html --open`
- [SlintのWindowsデモと利用方法](crates/tweeq-slint-demo/README.md)
- [API documentation](https://docs.rs/tweeq-egui)
- [Architecture and port records](docs/rust-port/README.md)
- [Slint対応とtweeq-rsへの移行方針](docs/slint-support-plan.md)
- [Research and design background](docs/research.md)

The gallery contains every implemented control and keeps its configuration
inside the component canvas so native and WASM behavior can be compared with
the same public API.

## Workspace

| Crate | Purpose | Distribution |
|---|---|---|
| [`tweeq-core`](https://crates.io/crates/tweeq-core) | Renderer-independent IDs, edit sessions, selection, gestures, validation, and transforms | crates.io |
| [`tweeq-egui`](https://crates.io/crates/tweeq-egui) | egui widgets, theme, overlays, pointer policy, and adapters | crates.io |
| `tweeq-demo` | Native/WASM interactive component gallery | Repository only |
| [`tweeq-slint`](crates/tweeq-slint/README.md) | アプリが読み込む `@tweeq` のSlint部品 | [crates.io](https://crates.io/crates/tweeq-slint/0.2.0-alpha.1) |
| [`tweeq-slint-editor`](crates/tweeq-slint-editor/README.md) | Slintの編集処理とRust API | [crates.io](https://crates.io/crates/tweeq-slint-editor/0.2.0-alpha.1) |
| `tweeq-slint-demo` | Windows・WebのSlintギャラリー | デモ |

The library crate depends only on `egui` and `tweeq-core`; `eframe` is confined
to the demo. Native and WASM builds expose the same widget API.

## Slint α版

Rust 1.92／Slint 1.18.1 で組み込めます。
[組み込み手順](crates/tweeq-slint/README.md)を参照してください。
Windows版またはローカルでビルドしたWeb版では、Number・Angle・Colorなどの入力部品と、
ペイン・モーダル・Timeline・ZUIの作例を試せます。ギャラリーの
「Pointer lock」を有効にすると、相対操作でポインターをロックできます。

色見本をクリックするとピッカーが開きます。CtrlまたはShiftを押しながらクリックして
複数の色を選び、選択した色見本をドラッグすると、各色の開始値に同じ変化量を適用します。
ドラッグ中は次のキーで調整先を切り替えられます。

| キー | 調整先 |
|---|---|
| なし | 横で彩度、縦で明度 |
| H、F、Shift | 色相 |
| S、V | 彩度、明度 |
| R、G、B | 赤、緑、青 |
| A、Alt | 不透明度 |

Escで取り消せます。確定した複数色の変更はUndoでまとめて戻せます。
外部アプリへの組み込みは[パッケージからビルドする利用例](tests/slint-consumer)を参照してください。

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

MIT. See [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md).
