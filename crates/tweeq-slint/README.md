# TweeqのSlint入力部品

```toml
[dependencies]
tweeq-slint = "=0.1.0-alpha.2"
slint = { version = "=1.18.1", default-features = false, features = ["compat-1-18", "backend-winit", "renderer-femtovg"] }

[build-dependencies]
tweeq-slint-build = "=0.1.0-alpha.2"
slint-build = "=1.18.1"
```

Rust 1.92 以降に対応します。Rust側の編集処理は `tweeq-slint`、`@tweeq` の
Slint部品は `tweeq-slint-build` が提供します。

`tweeq-slint`は、Slintの入力通知をRustの編集処理へつなぎます。
`Editor`にモデル値と制約を登録し、`number_view`から表示用データを取得します。
Undoや保存には、`drain_slint_events`の編集イベントを使います。`Begin`の
スナップショットを保持し、`SetTargets`はIDごとの検証済みプレビューとして適用します。
`Cancel`で開始値を復元し、`Commit`で編集全体を1件のUndoにまとめます。

ウィンドウ内の各入力の実寸を渡せる場合は、選択イベントを`select_with_bounds`に
接続します。`SelectionRect`には同じ座標系の現在の論理ピクセル矩形を渡します。
Ctrl/Commandは対象を選択順の末尾へ移し、Shiftは直前の対象と新しい対象を囲む矩形に
交差する入力を、中心の射影順に加えます。矩形を渡さない`select`（または空スライス）は、
従来どおりCtrlで選択をトグルし、Shiftで登録順の区間を追加します。
一部の矩形だけを渡し、Shiftの端点が不足する場合は、新しい対象だけが追加されます。

色見本から相対編集する場合は、`begin_relative_color`で選択色の開始値を記録し、
`scrub_color`へポインターの差分と`ColorMode`を渡します。確定は`commit_color`、
取消は`cancel_from`で行います。`drain_slint_events`では共有の開始・確定・取消と、
単一色の`RelativeColor`または複数色の`SetTargets`を発生順に取得できます。
Hueは一周で折り返し、S/Vは開始値から端点までの距離の比で他の色へ反映します。
上下限では余分な移動量を捨てるため、逆方向へ動かすとすぐ戻ります。
チャンネル切替時の`RelativeColorRebase`以降では、切替直前のプレビュー値が
後続の`ColorAdjustment`の基準になります。RGBAだけでは無彩色の編集状態を再生できない
場合は、単一色の拡張ストリームにも共有の`SetColor`を返します。確定・取消は
ジェスチャー全体で一回です。ピッカーの直接入力は開いた色だけを編集します。
単一対象なら従来の`drain_events`でも`SetColor`でプレビューを再生できます。
対象別の式・色の更新を再生できない編集は、旧APIでは`Begin`から`Cancel`で終了します。
通常の単一編集や共有演算は従来の`EditEvent`で取得できます。両方のdrainは
同じキューを消費するため、ホストは片方を選びます。

組み込み時は、同じ版の`tweeq-slint-build`をbuild-dependencyに追加します。
`build.rs`で`export_ui`を呼び、返されたファイルをSlintのlibrary pathsで`tweeq`に割り当てます。
アプリのルート`.slint`で`TweeqBridge`を再exportし、Rustで入力callbackを接続します。
`TweeqPaneZUI` でタッチを扱う場合は、ホストがバックエンドより先に生タッチを
`ZuiTouchGate` へ渡します。[ソース配布クレートの組み込み手順][build-crate]を参照してください。

[build-crate]: https://crates.io/crates/tweeq-slint-build/0.1.0-alpha.2

既存の`TweeqInput`の形を変えず、`BeginNumber.control`に相対ドラッグ、
`BeginNumber.text`の`"no-bar"`にバー非表示、`BeginRotary.control`に絶対モード、
`BeginRotary.dx`に表示と同じ角度オフセットを渡します。新しい部品は
対応する`begin_number_drag`、`begin_rotary_drag`を使用してください。
`SetChannel.text`は表示の単位にかかわらず従来どおり0〜1です。
`SetHex.control`を`set_color_hex_with_alpha`に渡すと、RGBのみの入力は
別欄の透明度を保持します。
矢印と入力中のプレビューは、`step-number`、`preview-number`、`preview-hex`を
それぞれ`increment_number`、`preview_text`、`preview_color_hex`へ接続します。
Numberの数式では`x`がその入力の開始値、`i`が混在選択全体での0始まりの順番です。
式がどれか一つの対象で無効なら、その入力サンプルは全対象のプレビューを維持します。
有効なテキストはEnterまたはフォーカス移動で確定し、不正テキストのblurとEscapeは取消です。
アプリ全体が非アクティブになった際にも同じ処理を使う場合は`blur_text`を呼び出せます。

入力を`TweeqKeyScope`で囲むと、ドラッグ前にアプリ内で押したAngleのQ/A/Rや、
ColorのH/F/S/V/R/G/B/Aを観測できます。テキスト・IMEにはキーを渡したままです。
独自ウィンドウ実装では、ウィンドウ外へフォーカスが移った際に`reset-held-keys()`を呼びます。

`TweeqButton`は`activated`だけを通知します。`TweeqButtonToggle`、`TweeqCheckbox`、
`TweeqSwitch`、`TweeqString`、`TweeqRadio`、`TweeqDrum`の表示値はアプリが保持します。
`insert_boolean`、`insert_string`、`insert_choice`で登録し、`param-key`と
`value-input`を接続します。基本の編集は`begin_value` → `preview_value` →
`commit_value`で扱います。RadioとDrumは番号で選択し、専用のモデルIDに対して
`SetNumber`で選択インデックスを通知します。`-1`は未選択です。
Checkbox/Switchの複数選択クリックは各初期値を反転します。異なる初期値を含むときの
反転は`drain_slint_events`の`InvertBooleans`で通知されます。ドラッグは単一の
ON/OFF値を同型の選択対象に配り、取消は全対象を元に戻します。
Drumのドラッグは`begin_drum`と`scrub_drum`、表示位置は`drum_position`、
先頭一致検索は`choose_prefix`へ接続します。

`TweeqDropdown`も`insert_choice`と`value-input`を使います。`options`は
`TweeqChoiceOption`のモデル、`value`は元のモデルでのインデックスです。
`filter-options`には`fuzzy_option_indices`を接続し、候補の元インデックスを返します。
候補のプレビューは開いている間の1トランザクションです。Enterや候補クリックで確定し、
Escapeで開始値に戻ります。検索結果が空の場合は候補を選びません。

`TweeqDropdown`と`TweeqPopover`には、ウィンドウの`viewport-width`と
`viewport-height`を渡します。`TweeqPopover`は自身の矩形をアンカーとし、
`show()`・`close()`で開閉します。`closed`から外側クリック、Escape、手動の
区別を取得でき、`light-dismiss: false`では手動で閉じます。
背景のスクロールを許す領域では`scroll-parent`を親へ渡します。

`TweeqTooltipLayer`をスクロール領域の外、同じウィンドウに1つ置き、
アンカーと同じ矩形の`TweeqTooltip`にトリガーの`hovered`・`focused`を渡します。
200ms後にアンカーの上に表示します。別アンカーへのホバーが優先され、離れると
フォーカス中のアンカーへ即座に戻ります。どちらの状態もなくなれば閉じます。
通常のTooltipとドラッグ中の値表示は独立しています。

`TweeqParameterGrid`の`label-width`をグループと行ラベルへ渡すと、左右の列が揃います。
`TweeqParameterHeading`の子は右側に、`TweeqParameterGroup`の子は開閉する本文に置きます。
グループの`expanded`はアプリにもバインドでき、閉じたときも子は維持します。
プログラムから閉じる組み込みでは、子のDropdownの`enabled`も`expanded`に
連動させると、開いていた候補リストを取り消して閉じられます。

`TweeqVec`は原版Vueの任意長と異なり、共有`ParamValue::Vector`に合わせて2〜4成分です。
`insert_vector`に親IDと各成分のID・値・`NumberOptions`を渡し、表示には
`TweeqVecAxis`を成分順に渡します。範囲外の成分数は登録エラーになり、切り詰めません。
子は通常のNumberと同じ通知・選択を使い、履歴イベントには親ベクトルのスナップショットが
一度だけ入ります。Undo/Redo・外部更新は`set_snapshot`か`set_vector`で親へ適用します。

`TweeqTranslate`と`TweeqPosition`のハンドルは`translate-input`を使います。
`BeginNumber`を`begin_translate`、`Move`を`scrub_translate`（今回の差分・修飾キー・
X/Yの押下状態）、`Finish`を`commit_scrub`、`Cancel`を`cancel_from`へ接続します。
ホストがポインターロックを使う場合は、各サンプルで最新の修飾キーと軸状態を渡します。
Positionはハンドルと子Numberを同じ親へ接続します。`TweeqSize`の`linked`は既定でオンです。
登録後と切替時に`set_size_linked`を呼ぶと、編集開始時の比率で相手軸が追従します。

`TweeqTimecode`の値は`insert_timecode`・`frames`・`set_frames`で扱います。
フレーム数はRustの`i64`で保持し、既存の編集イベントでは正確な10進文字列
（`ParamValue::String`／単一同値の`SetString`）として受け渡します。
受け取る側はIDでTimecodeを区別してください。`set_snapshot`には同じ文字列を適用でき、
フレームレートや表示形式は変更しません。`smpte`は表示専用で、アプリ内の複数欄に
共通のプロパティをバインドできます。再起動をまたぐ設定の保存はホスト側で行います。

`timecode-input`、`preview-timecode`、`step-timecode`を対応するEditorメソッドへ
接続します。`timecode-input`の単位番号は小さい順にフレーム・秒・分・時です。
整数リテラルは`i64`全域で正確です。複数選択ではTimecode同士に、開始値`x`、
選択順`i`、各欄の`fps`を使った四則演算と剰余を適用します。数式の計算結果は
`f64`で整数を正確に表現できる範囲（±2⁵³）に限り、任意のJavaScript式は対象外です。

`TweeqCubicBezier`は`bezier-input`で2点のうち操作する点と正規化座標を渡します。
`insert_bezier`で登録し、`begin_bezier` → `preview_bezier` → `commit_scrub`
（取消は`cancel_from`）へ接続します。履歴は4成分一括の`ParamValue::Vector`です。

`TweeqShuffle`の`generate`は押下を通知します。値と`gen(prev)`はホストで所有します。
既存の`Editor`を使う場合は、生成結果を`replace_value`に一度渡せます。値が変わった
場合だけ履歴に入り、Undo／Redoでは保存した値を適用します。ダイス面は表示専用です。

`TweeqCode`は240px・等幅の複数行エディタです。Enterは改行、Ctrl／Command+Enter
またはフォーカス移動で`commit-edit(language, text)`を呼びます。Escapeは未確定の
下書きだけを戻し、ホストが`value`を更新した場合はその値に差し替えます。
`read-only`では選択とコピーが可能です。言語はホストに渡すメタデータです。
Monacoの構文強調・補完・診断やコード実行は含みません。

`TweeqComplex`にはスキーマ順に`TweeqComplexField`を渡します。`ComplexField`
で安定IDと`ComplexInput`を指定して登録すると、Number／Angle／Timecode、
String／Code／Color、Switch／Checkbox、Vec2／Positionに既存のEditorが使えます。
型違い・未対応の行には登録エラーを表示できます。親オブジェクトへの反映は
`object_value`で編集されたIDの値だけを変換して行います。ColorはHEX文字列、
Timecodeは正確に表せる整数の数値、Vec2は2成分のベクトルです。
Vec2／Positionには親とは別に、2成分の重複しないIDと制約を渡します。
フィールド編集は通常のUndo単位です。`cancel()`はCodeの下書きを破棄し、
`cancel-object`で親の復元をホストに委ねます。編集中の行の順序とIDは固定し、
スキーマ自体を差し替える際は編集を取り消してから再構築します。

`TweeqNumber`の感度補助目盛には`number_drag_scale`の戻り値を
`drag-sensitivity`と`drag-horizontal`へ渡します。両端をクランプした段階値の場合は
`fully-clamped`を指定すると補助目盛が消え、通常のstep目盛が残ります。
`TweeqColor`にウィンドウの`viewport-width`と`viewport-height`を渡すと、
ピッカーは表示中のリサイズとアンカー移動に追従します。スクロール領域に置く場合は
`scroll-parent`を親領域へ渡し、ドラッグ中は必要に応じて親行を`dragging`で前面にします。
Web埋め込みでCSS寸法とcanvasの描画寸法の更新がずれる場合は、`picker-viewport-ready`
で同期状態を返せます。同期前の座標を使わず、離した時点での最後の有効値を確定します。

動く例はリポジトリの[ギャラリー][gallery]と[外部アプリの例][consumer]にあります。
Slintを含むアプリの配布には、利用する[Slintのライセンス](https://github.com/slint-ui/slint/blob/master/LICENSE.md)の条件が適用されます。

[gallery]: https://github.com/Aodaruma/tweeq-rs/tree/feat/slint-release/crates/tweeq-slint-demo
[consumer]: https://github.com/Aodaruma/tweeq-rs/tree/feat/slint-release/tests/slint-consumer

## Ruler／Timelineを組み込む

`@tweeq` の `TweeqRuler` と `TweeqTimeline` は、単一の `@children` にホストの
ラベルやボタンを配置できます。座標は各部品の左上からの論理pxです。Timelineでは
下端の表示用スクロールバー（6pxと余白2px）を除く領域で、描画とクリックの両方を
クリップします。子側で座標や幅をバインドするため、部品のモデルに子を登録する必要はありません。

- Ruler: `resized(width)` で `RulerLayout` を構築し、`marks(None)` の整数目盛、
  または `marks(Some(&ticks))` の任意ラベル・不透明度を渡します。空・逆順・非有限の
  範囲や幅0は `RulerError` になり、`valid: false` なら目盛とドラッグを無効にできます。
  `value-at-x` で `RulerLayout::value_at(x)` の値を文字列で返し、`drag(value)` を
  ホストで `f64` に戻します。`drag-started`／`drag-ended(cancelled)` の間の
  丸めとUndoはホストが担当します。
  既定ラベルは詰まるところだけ省略し、目盛線を残します。任意目盛の背面に補助線を出すには、
  既定の目盛位置を `grid-x` に渡せます。
- Timeline: `TimelineViewport` の `view()` から `view_range()`、
  `visible_frame_range()`（半開）、`frame_to_x`、`x_to_frame`、`interval_width` を
  使用できます。ホストは `resized`、`pan`、`zoom(x, dy)` を、それぞれ `resize`、
  `pan`、`zoom_wheel` に接続し、ズームの戻り値をそのまま返します。
  `center_frame`／`show_range` もホストで実行し、変更後に子の座標を更新します。
  `zoom-finished` は最後に倍率が変わったAlt+ホイールから300msで一度呼ばれます。
  別のビューへの置換前や、保持したままウィンドウを閉じる際は `cancel-pending-zoom()`
  を呼びます。絶対値／フレームをSlintの `float` にせず、必要な座標だけ変換します。

配布クレートだけを使う例は `tests/slint-consumer/viewport.slint` と
`tests/slint-consumer/src/bin/viewport.rs` です。Slint生成型はホスト自身のUIの型で、
RustアダプターにはSlintの型・依存がありません。

`TweeqPopover` 内の子をカードいっぱいに広げるときは、実際に表示される
`card-width`／`card-height` から内側余白を引いてください。カードはビューポートに合わせて縮みます。

## Split／Expandable／Tabsを組み込む

- `TweeqPaneSplit` は `size: { mode: ..., value: ... }` をホストから受け取ります。
  `percent` は先頭面の割合（0～100）、`fixed-first`／`fixed-second` は指定面の論理pxです。
  `vertical` で上下分割にします。`resize-changed` の値を反映し、`resize-finished` で保存、
  `resize-cancelled` で開始値に戻せます。幅不足で表示を縮めても保存値は変わりません。
  `first`／`second` を `TweeqPaneViewport.bounds` にバインドすると、それぞれの子を
  クリップし、`content-height` に応じて独立にスクロールします。
- `TweeqPaneExpandable` は32pxのトリガーと一つのパネルを持ちます。
  `open` はホストと双方向にバインドできます。背面の入力を捕捉しないため、
  ホストのポインター押下を通す際に `outside-press(x, y)` にウィンドウ座標（論理px）を
  通知します。パネル外にフォーカスがあるときは、ホストの未処理Escapeから
  `dismiss-transient()` を呼べます。`persistent` の場合はこの二つの通知では閉じません。
  `panel-x`／`panel-y` でパネルの位置を指定できます。祖先のクリップを越えて表示する場合は、
  ホストのクリップ外のレイヤーに配置してください。
- `TweeqTabs` は `items` のID・ラベル・アイコン・`disabled`／`hidden` を使い、
  `selection-changed` をホストの `active-id` に反映します。矢印の `adjacent-tab` は
  有効かつ表示中のIDを渡した `tweeq_slint::tab_neighbor` に接続できます。
  本文は一つの `@children` に置き、`selected-id` に応じて非選択本文を `visible: false`
  にするか、ホスト側で表示する本文を切り替えます。

単一の `@children` でホストのボタンやラベルを配置する例は
`tests/slint-consumer/viewport.slint` にあります。
