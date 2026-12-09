# Tweeq Slint UIのソース配布

`tweeq-slint` を Slint 1.18.1 の `slint-build` と一緒にアプリの build-dependencies
に指定します。Rust 1.92 以降に対応します。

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

`ui/app.slint` では `import { TweeqNumber } from "@tweeq";` と指定できます。
Rustの編集処理が必要なら、[`tweeq-slint-editor`](https://crates.io/crates/tweeq-slint-editor/0.2.0-alpha.1)を
通常依存に追加します。
`export_ui`はMITのSlintファイルと、SIL OFL 1.1のGeist / Geist Mono、
そのフォントライセンスも書き出します。帰属は `NOTICE.md` を参照してください。

> 既刊 `0.1.0-alpha.2` の `tweeq-slint-build` に相当します。
> `.slint` の `@tweeq` インポートは変更不要です。

## ウィンドウ内のモーダル

- `TweeqPaneModal` は本文の `@children`、`TweeqPaneModalComplex` は `fields` と `extra-height` で確保した任意の子領域、`TweeqPaneModalTabs` は `items`・`active-id`・`show-form` によるスキーマ／任意本文の切替に対応します。タブIDおよび編集対象の `key` は各ホストで重複しない値を指定します。タブ本文は非表示中もインスタンスを保持します。ホスト独自のコントロールは表示状態に合わせて `enabled` を切り替え、ウィンドウ全体の入力処理も同じ状態で制御してください。
- ウィンドウ全体のサイズを `viewport-width` / `viewport-height` に渡し、起点にフォーカスを置いて `show()` を呼びます。モーダルは外側のクリックで閉じず、処理されなかった Esc で `cancelled` を呼びます。`dismiss()` はプログラムから閉じるためのAPIで、取消は行いません。`accepted` が `false` を返すと表示を保ちます。任意本文をスクロールさせる場合は、`body-width` / `body-height` に合わせた `ScrollView` を配置できます。
- `opening` で `tweeq_slint_editor::ModalFormEdit` に初期値を控え、`accepted` で一件の履歴にまとめ、`cancelled` で復元できます。編集中にデータを置換する場合は進行中の編集を止め、ホストの世代番号と `draft-revision` を更新します。保留中の Save は `invalidate-accept()` で無効化できます。
- `TweeqRoot` は任意です。モーダルの `is-open` を `modal-active` に束ね、ホストのショートカットや `MenuItem.enabled` と実行コールバックを `shortcuts-allowed` で制御できます。Slint 1.18.1 の公開ロールに `dialog` がないため、モーダルは `title` を名前に持つ `groupbox` を提供します。

接続例は [外部アプリの例][consumer]の `modal.slint` と `src/bin/modal.rs` を参照してください。

## フローティングペインとコマンドパレット

- `TweeqPaneFloating` はウィンドウ領域をホストから受け取り、`titlebar-inset` より下に `position` を表示します。本文は単一の `@children` です。子の寸法は `body-width`／`body-height` を基準にしてください。スロットに渡した要素の `parent.width` はホスト側の親を参照することがあります。`resize-changed` は表示中の候補で、保存する `position` は `resize-finished` で更新します。取消・外部置換時はドラッグ前の値を `resize-cancelled` で通知します。ドラッグ中に `position` を書き換えると外部置換として扱います。表示だけが窓に収まるように縮み、保存寸法は維持されます。最小化した辺はドラッグ、またはペインのダブルクリック／Enterで復元できます。
- `TweeqCommandPalette` には一意な `id`、`label`、任意の `icon`／`shortcut` を渡します。`find` と履歴はホストが持ち、Rustの `command_indices` と `remember_command` を再利用できます。呼び出しは閉鎖後の `invoked(id)` で通知されます。起動キーはホストで扱い、モーダル表示中と編集中のCodeを除外してください。フォーカスを直接参照できないホストは `TweeqBridge.suppress-code-shortcut` で、Codeに渡ったショートカットだけを抑止できます。

Slint 1.18は単一タッチの取消を通常の解放として扱います。タッチを扱うホストは、ブラウザーの `pointercancel`／`lostpointercapture` やネイティブのタッチ取消を先に受け取り、`cancel-resize()` に渡します。

独立した接続例: [外部アプリの例][consumer]の `app-tools.slint`。

## 作業面とアプリの枠

- `TweeqPaneZUI` の `transform` はホスト所有です。`x`／`y` は左上の世界座標、`scale` は世界1単位あたりの論理pxです。本文の `@children` は世界座標で配置し、`project`／`unproject` と `visible-world` から座標・表示範囲を取得できます。変形をサポートするレンダラーを使用してください。ギャラリーと配布例は FemtoVG で描画とヒットテストを行います。
- `transform-preview` は操作中の表示、`transform-committed` は保存候補、`transform-cancelled` は開始時の値を通知します。保存は確定時だけ行います。ドラッグ・ホイール中に外部から `transform` を差し替えると、現在の操作は取り消されます。変換計算は `apply-motion` に `tweeq_slint_editor::zui_motion` を接続できます。
- 通常ホイールと中ボタンでパン、Alt+ホイールでポインターを固定してズームします。すべてのボタンを捕捉する子の上から中ボタン操作を始める場合は、ホストが先に `begin-pan`／`pan-to`／`end-pan` に入力を渡します。ピンチは Slint の `ScaleRotateGestureHandler` が届けたジェスチャーのみを扱います。Windows／Webのトラックパッドピンチをホイールから推測する処理はありません。
- `TweeqApp` は任意の `TweeqRoot` ベースの枠です。`viewport` を `TweeqViewport.bounds` に渡し、オーバーレイは同じスロットの兄弟要素として配置できます。`draw-titlebar: false` は領域を予約したまま既定のバーを消し、`TweeqTitleBar` の単一スロットにホストの操作部品を配置できます。ネイティブのウィンドウ枠やショートカットはホストが管理します。

Slint 1.18.1 は二本目の接触で、ピンチ認識より前に一本目のポインター解放を合成します。タッチを扱うホストは、ウィンドウの生タッチを先に `tweeq_slint_editor::ZuiTouchGate` に渡してください。最初の接触の所属は論理ウィンドウ座標で `accepts-touch-at` に問い合わせます。`BlockChildren` で当該ペインの `touch-blocked` を有効にして `WindowEvent::PointerExited` を送り、`CancelPointer` では `PointerExited` だけを送ります。ピンチの認識・通知は既存のバックエンドに任せ、`ClearChildren` は最後の接触をバックエンドに渡した後で適用します。これにより任意の子を変更せず、単指タップとピンチを区別できます。Slint の宣言 API のみでは、この合成解放をピンチ開始前に識別できません。

Windows／WASM の接続例は [外部アプリの例][consumer]の `app-shell.slint` と
`src/bin/app_shell.rs`、ギャラリーの [`shell_camera.rs`][shell-camera] にあります。

[consumer]: https://github.com/Aodaruma/tweeq-rs/tree/feat/slint-release/tests/slint-consumer
[shell-camera]: https://github.com/Aodaruma/tweeq-rs/blob/feat/slint-release/crates/tweeq-slint-demo/src/shell_camera.rs
