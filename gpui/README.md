# Tweeq — GPUI / GPUI Kit

Windows x64 の実証用デモです。Visual Studio Build Tools の C++ ワークロード
（MSVC、`fxc.exe` を含む Windows SDK）と CMake が必要です。公式の `gpui` と
`gpui_platform` 0.3.0 を使い、Kit 版のみ GPUI Kit 1.0.0 を追加します。
`gpui/` の Rust 1.100.1 と `Cargo.lock` を使います。ルートのワークスペースには参加しません。

```powershell
cd gpui
cargo run --locked -p tweeq-gpui-number-demo
cargo run --locked -p tweeq-gpui-number-demo --features kit
```

ウィンドウを開かず起動だけ確認するには、それぞれのコマンドの末尾に
`-- --headless` を追加します。ツールチェーンを作業ディレクトリ内に置く場合は
`$env:RUSTUP_HOME = Join-Path $PWD 'target\rustup'` を先に実行します。

起動時の **Examples** は[公開Vue版](https://baku89.github.io/tweeq/example.html)と同じ
5つの作例です。**Full Screen** は選んだ作例だけをクライアント領域内で表示します。
**Components** は[公開 Vue 版の部品カタログ](https://baku89.github.io/tweeq/components.html)に
合わせて節の間隔と実演の左端を揃え、先頭に **Input Drum** の操作例を置いています。
代表の操作例と別の設定例は、狭い窓では上下に並べます。**Workspace** は **Timeline & Ruler**、**Panes**、
**Dialogs** を切り替えて使います。

数値欄をクリックすると全選択され、有効な値や式は入力中にプレビューされます。
Enter／Tab や欄の外をクリックすると確定し、Esc では編集前の値に戻ります。
範囲付きの欄はバー上からのドラッグとハンドルからの相対ドラッグを使い分けます。
Angle は針側または A で絶対、反対側または R で相対回転し、周回数を保持します。
Q／Shift またはノブ中心から 96〜160px の距離帯で 45°スナップします。

色見本をクリックするとピッカー、ドラッグすると相対調整になります。
色見本のドラッグ中は H／F／Shift が色相、S／V が彩度／明度、A／Alt がアルファ、
R／G／B が RGB の各成分です。ピッカーのドラッグやプリセット選択は操作ごとに確定します。
HEX は入力中にプレビューされ、6桁はアルファを保ち、8桁はアルファも指定できます。
Esc は進行中の編集だけを取り消し、編集中でなければピッカーを閉じます。

Ctrl+Z は選択中（なければそのページで最後に編集した）の項目を Undo、
Ctrl+Y／Ctrl+Shift+Z は Redo、F6 は項目を外部値に置換します。
右上のボタンまたは F2 でライト／ダークを切り替えられます。

### 複数選択

上段の **Multiple selection** は通常版・Kit版で共通です。Ctrl／Command+クリックで
追加・解除、Shift+クリックで直前のアンカーから矩形選択します。太枠がアンカーで、
`Order` に選択順を表示します。選択済みの欄を通常クリックすると編集できます。

- **矩形・式**：A から C を Shift+クリックすると左右2列の上2行が選択されます。
  いったん Esc で選択を解除し、A → Enabled → C の順で Ctrl+クリックします。
  A を通常クリックし、`x*2+i` で A/C が `20`/`42`、続けて `x+1` で `11`/`21`。
  `x/0` は無効で、Esc は A/C を `10`/`20` に戻します。Enabled は変化しません。
- **数値・角度**：A/C を選択して A の左端をドラッグすると各開始値から相対調整できます。
  C のバーでハンドルを外してドラッグすると絶対値を指定できます。Angle A/B では
  ダイヤルを R で相対、A で絶対として操作できます。
- **色**：2つの色見本を選択し、S を押しながら色 A の見本をドラッグします。A の彩度を
  25% から 50% にすると B は 50% から約 67% になります。同じドラッグ中に V に
  切り替えて A の明度を 80% から 40% にすると、B は 60% から 30% になります。
  Esc は両色を開始値に戻します。ボタンを離して確定した場合は Ctrl+Z と
  Ctrl+Y／Ctrl+Shift+Z で両色を一括 Undo／Redo できます。
- **Boolean・String**：2つのチェック欄はそれぞれの値を反転します。Name A/B は同じ
  文字列をプレビューし、Esc ではそれぞれの開始値に戻ります。

### 座標・寸法

**Coordinates and dimensions** に Vec、Translate、Position、Size の例があります。
各操作は親ベクトルの Undo 1件です。入力・ドラッグ中の Esc で全成分が戻ります。

- **Vec**：`[1, 2, 3]` の中央欄に `2.5` を入力して Enter。`[1, 2.5, 3]` になります。
- **Translate**：`[10, 20]` から格子アイコンを右に10、下に6論理px動かすと
  `[20, 26]`。X を押しながらなら `[20, 20]`、X＋Shift は `[60, 20]`、
  X＋Alt は `[11, 20]` です。Y は縦方向に拘束します。キーを途中で変えても過去の
  移動量は変わりません。通常のドラッグと相対入力の違いは下の「相対ドラッグ」を参照してください。
- **Position**：`[24, -12]` から格子ハンドルを右へ10動かして離し、Y欄を `5` にして
  Enter。`[34, 5]` から Ctrl+Z で `[34, -12]`、もう一度で `[24, -12]` に戻ります。
- **Size**：中央のチェーンは初期状態で連結です。`[100, 250]` の幅を `200` にすると
  `[200, 500]` になります。Undo してチェーンを解除し、高さを `300` にすると
  `[100, 300]`。**Size (zero)** の幅を `50` にすると `[50, 250]` です。

### タイムコードとイージング

**Time and easing** に24fps／30fpsの Timecode と Cubic Bézier があります。

- **Timecode**：初期表示は `1476F`。右クリック（または Shift+F10）で **SMPTE Timecode**
  にすると `01:01:12` になります。表示の変更は値やUndo履歴を変えません。
  Enter で全体を選んで入力し、24fpsで `1.5s` は `36F`、30fpsで `1:00` は `30F` です。
  SMPTE表示では桁にカーソルを置くと `F`／`Secs`／`Mins`／`Hrs` が表示され、
  その桁の単位で横ドラッグできます。Shift／Alt は単位を上下し、T（Fでも可）／S／M／H
  は単位を直接指定します。Q はその単位の余りを保ちます。たとえば `29F` の24fps欄で
  S＋Qを押し、右へ10論理px動かすと `53F` です。キー変更・解放は次の移動から反映されます。
  ↑／↓は1秒、Alt付きは1フレーム、Shift付きは1分です。
- **Cubic Bézier**：サムネイルをクリックするか、フォーカスして Enter／Space を押すと
  240px四方の半透明パネルが開きます。四辺を10pxずつ内側に取った220px四方の作業面の
  左下が `[0, 0]` です。最初の点を中央の横位置・
  下から75%の高さへ動かすと `[0.50, 0.75, 0.25, 1.00]`、左上の外へ動かすと
  `[0.00, 1.00, 0.25, 1.00]` になります。タブで点を移動し、矢印でも調整できます。
  Esc は進行中のドラッグを取り消し、編集中でなければ閉じます。外側クリックでも閉じます。

Timecode の式は `+ - * / % **`、括弧、`x`（編集開始フレーム）、`fps`、`i`（単独入力なので0）
に対応します。時刻リテラルのほか、`x + 1.5s` や `x + fps * 2` と書けます。
式の計算は `f64` で行い、整数フレームに丸めます。単独のリテラルでは `i64` の整数値を保ちます。
ドロップフレーム、任意コードの評価、複数選択での Timecode の一括編集は対象外です。
表示形式はコントロールごとに保持し、再起動をまたぐ保存は行いません。

### 基本部品とポップアップ

下段の Button は一時アクションで、ButtonToggle は値の反転です。Checkbox／Switch は
クリック・Space で反転、T／Y／1／P でオン、F／N／0／M でオフ、長押しまたは
左右ドラッグでプレビューします。String は入力中に反映し、Enter／欄外で確定、
右クリックでデフォルト値に戻せます。Radio は押下・ドラッグや矢印で選択、
Drum は左右ドラッグ・ホイール・矢印・ラベル先頭の文字入力で切り替えます。

**Dropdown** グループでは、欄をクリック／Tab でフォーカスすると選択肢が開きます。
`banana` から別の項目にマウスを乗せるとプレビューし、Esc で `banana` に戻ります。
`bnn` は候補を絞り込み、↑／↓ は候補内を循環、Enter／項目クリック／欄外クリックで確定します。
`xyz` などで候補が空なら元の値を保ちます。Long list では `Take 48` の周囲をホイールで
スクロールできます。`Keys` の説明ポップオーバー、各欄のツールチップ、見出しでの
開閉も同じグループ内で確認できます。
Dropdownから Shift+Tab で `Keys` に戻り、マウスを動かさず約200ms待つと、
フォーカス中のボタンにツールチップが出ます。Tab でフォーカスを外すと閉じるか、
次のツールチップ付きの欄へ引き継がれます。

### Shuffle・Code・Complex

ギャラリー下部の **Shuffle** は24pxのダイスを約0.3秒で90°回転させます。
色名は `red → blue → red`、数値は7ずつ進みます。ダイス目は見た目だけです。
`ShuffleAction` を購読するホストが値と生成方法を持ち、Redo は確定値を再生します。
`Shuffle::with_icon` にはホストの GPUI SVG アセットを指定できます。

**Code** は高さ240px、内余白6pxの等幅・複数行エディターです。Enterは改行、
Ctrl+Enterまたは別欄へのフォーカス移動で確定、Escで未確定のドラフトを取り消します。
Ctrl+Z／Ctrl+Yは編集中のドラフト用で、確定済み編集は下の専用ボタンでUndo／Redoします。
**Replace text** はホストからの置換、Complex内の **Source** は読み取り専用の例です。
ホストは `Code::new` に確定値の読み取り関数を渡し、`EditEvent` を購読します。
`language()` は言語名を渡す境界です。これは GPUI のネイティブなテキスト入力面で、
Monaco／WebView、構文強調、補完、診断、snippet、コード実行は提供しません。
原版のラッパーでコメントアウトされているカーソル連携や診断も含みません。

**Complex** は登録順の `ComplexField`（永続的な `ParamId` とラベル）を既存の
パラメーター行に配置します。数値は Number／Angle／Timecode、文字列は
String／Code／Color（HEX）、真偽値は Switch／Checkbox、2成分の値は
Vec／Position を使用します。欠損・型不一致・未対応の行は理由を表示します。
Timecode は正確に表現できる整数フレーム数を使います。ギャラリーの
**Undo field**／**Redo field** はその欄の値だけを変更します。
組み込み側は `ComplexEditEvent` の `(field, session)` 単位でプレビュー、
確定、取消を扱います。オブジェクト全体のスナップショットと一括取消はホストの責務です。

### Ruler・Timeline

最下段の **Ruler** は幅200px、範囲 `[10, 30]`。中央は `20` です。目盛りには任意の
位置・ラベル・不透明度を指定でき、指定なしの場合だけ幅に応じて目盛りが間引かれます。
`Ruler::with_content` に渡す描画関数は実幅と座標変換を受け取るので、
ホスト側の子要素やマーカーを目盛りに合わせられます。逆・空・非有限範囲はエラー、
幅0では座標を返しません。`RulerDrag` は連続値と操作の終端を通知し、丸めと Undo は
ホストが管理します。

**Timeline** の初期値はコンテンツ `[0, 120)`、60px/フレームです。幅480pxなら
初期可視範囲は `[0, 8)`。**Pan +120** で左端は `2`、次に **Zoom 90 @180** を押すと
左端が `3` になり、フレーム `5` は `x=180px` に残ります。**Center 20** は現在の
倍率のまま中心を移動し、**Show [10, 24)** は必要に応じて倍率を下げます。
横ホイール／トラックパッドはパン、Alt＋縦ホイールはポインター位置を基準にズームします。
Altを押していない縦入力は親へ届きます。連続ズームの `ZoomFinished` は最後に倍率が
変わってから約300ms後に1回です。

`Timeline::with_content` の `TimelineLayout` は Core の `TimelineView` と
`place_at`／`place_interval` を提供します。区間は半開で、末尾に余分な1フレームを
加えません。子要素は実位置に配置され、領域外では描画もクリックもクリップされます。
作例の再生ヘッドとクリックできる `[4, 6)` の区間はいずれもホストの子です。
下端の丸い位置表示は高さ6px、下余白は2pxです。高さ96pxの例では内容が88px、
幅480pxの初期表示ではノブが32px幅で、120pxのパン後は右へ8px移ります。
この表示は読み取り専用です。再生・トラック編集とノブのドラッグは提供しません。
独立ホストの組み込み例は [`workspace_ui.rs`](number-demo/tests/workspace_ui.rs) を参照してください。

### PaneSplit・PaneExpandable・Tabs

- **PaneSplit**：左右または上下に任意の子を置き、各面の最小幅・クリップ・縦スクロールを
  個別に設定できます。境界は通常1px、ホバー・ドラッグ中は青5pxです。幅400px・50%で
  境界を右へ40px動かすと約60%になります。**Fixed right 220** では同じ方向へ動かすと
  右側が縮みます。**300px → 62px → 300px** と切り替えても保存値は220pxのままです。
  `SplitEvent` の `Begin`／`Preview`／`Commit`／`Cancel` をホストで扱います。
- **PaneExpandable**：半透明の丸いトリガーです。**Hover** はホバーで開き、子要素へ
  移っても開いたままです。外側、Esc、トリガーで閉じます。**Persistent** はトリガーで
  明示的に切り替え、背景の操作を遮りません。どちらの中身もホストから渡す子要素です。
  GPUI の Popover を使い、Vue の背景ぼかしは再現していません。
- **Tabs**：上下または左右の矢印はタブ列にフォーカスがあるときだけ選択を変更します。
  非表示・無効・削除されたタブが選択中なら、有効な既定タブ、次に先頭の有効タブへ
  移ります。本文は表示中の1件だけを描画し、タブ切替後も保持する状態はホストが所有します。
  **Edit Note** を編集して他のタブに移動し、戻ると確定済みの文字列が残ります。

外部ホストの試験は [`panes_ui.rs`](number-demo/tests/panes_ui.rs) にあります。
`--verify-a11y` は別枠の非表示ウィンドウで Windows のアクセシビリティアダプターを
起動し、ギャラリーの AccessKit ノードが重複せず、Shuffle の両行の操作と編集欄の
IDが再描画後も変わらないことを検査します。

### モーダル

**Workspace → Dialogs** の **Modal panes** に、通常版／Kit 版共通の3例があります。

- **Host dialog**：Dropdown・Code・ホストのボタンを含みます。背景をクリックすると枠が
  200ms強調されます。Dropdown や Code の未確定編集は先に Esc を扱います。
  Code の Enter は改行、Ctrl＋Enter は Code 内の確定です。**Open nested dialog** を
  開くと最上層だけが操作対象になります。
- **Schema form**：入力をプレビューし、Save はフォーム全体で履歴1件、Cancel は
  開いたときの値に戻ります。ギャラリーの **Undo form** で保存前に戻せます。
- **Tabbed dialog**：schema の Project と、ホストが状態を保持する Host タブを混在
  できます。Cancel が戻すのは schema の値です。ホスト側のクリック回数は残ります。

組み込みではウィンドウの操作領域を `ModalRoot::new(...).with_content(...)` で囲み、
`ModalRoot::open` に `Entity<PaneModal>` と任意の復帰先 `FocusHandle` を渡します。
`PaneModal::with_content` に任意の GPUI 子を置けます。子からは `request_close`、
ホスト側からは `ModalRoot::close` を使い、終端は `PaneModalClosed` で受け取ります。
外部から親を閉じると上の子も取り消します。Input 単独の組み込みには root は不要です。
モーダル内の Esc／Enter／Tab／Shift＋Tab はウィンドウ全体のショートカットから外し、
子要素が先に処理します。

`PaneModalComplex`／`PaneModalTabs` は開くたびにホストの現在値からセッションを作成します。
ホストはセッションを終端まで保持し、`ModalEdit::Preview` を表示へ反映し、`Saved` の
前後値を履歴1件として記録し、`Cancelled` では開始値を再適用します。`undo_field` は
フォーム履歴を作らず、指定フィールドにだけ作用します。独立ホストでの組み込みと操作試験は
[`modal_ui.rs`](number-demo/tests/modal_ui.rs) にあります。
外部データで置き換える場合は、フォームを閉じて取消通知を処理してから新しい値を反映します。

Vue の背景ぼかしの代わりに単色の背景を使います。背景と下層ダイアログの状態はホストに
保持し、最上層だけを GPUI の入力・アクセシビリティツリーに載せます。
`--verify-a11y` でダイアログの名前・ロール、ネスト中の下層非表示と ID の安定性も調べます。

### Tweeq／Kit の外観

Kit 版のヘッダーは **Tweeq** が初期値です。**Kit** は同じ入力・パネルをホストの
テーマで描画します。隣の Light／Dark（F2）とは独立しており、外観だけを切り替えても
Kit のテーマには書き込みません。Kit の既存テーマは同じ Light／Dark 内で色などを
更新した場合も読み直します。

外部ホストでは `StyleProfile::apply(window, cx, Some(profile))` を呼びます。
`None` でウィジェットごとの `NumberPalette` に戻ります。Kit を使うホストは
[`kit_profile`](number-demo/src/kit_style.rs) を参照してください。現在の `Theme` と
`window.rem_size()` から作る変換関数で、Kit 以外のホストは GPUI の型だけで
`StyleProfile` を指定できます。`Button::render_with_style` と
`parameter_row_with_style` はホストの独自コントロールにも使えます。

初期16px rem の Kit プロファイルでは、Input／Select／Button は高さ32px、チェック枠は
16px、スイッチは36×20px、横の下線タブは36pxです。テキスト・行高、配色・枠、
Popover／Dialog、Code の等幅フォントはホストの役割を参照します。Choice の段・セル、
Timecode の桁と形式メニュー、Vector／Position／Size の入力とハンドル、Shuffle の
ボタンは描画と当たり判定に同じ寸法を使います。Ruler／Timeline／Panes と Tooltip の
基本面もテーマを参照し、操作ガイドとデータ色は維持します。ポインターキャプチャ中の外観変更は、
キャプチャの終了まで保留されます。

Kit の Timecode は実フォントで fps 付きラベルの幅を取り、狭い場合はラベル側を省略します。
Color は数字と単位を描く幅に合わせ、狭いインライン欄では色見本だけに、ピッカー内では
折り返しに切り替えます。Shuffle の履歴ボタンも狭い行では折り返します。

Split のスクロールは左右独立です。面が移動できた入力はそこで消費し、末端への入力は
外側のスクロールへ渡します。Kit ギャラリーは `PaneSplit::with_scrollbar` に標準の
`Scrollbar::vertical` を渡し、ホストの `ScrollbarMode`、フェード、幅変化、つまみ操作を
そのまま使います。差し替えないホストでは読み取り専用の位置表示を使います。Tweeq では
端をフェードし、上下配置の Expandable に矢印を描きます。グラデーション面では、その塗りを
保つため Drum の端フェードと Tooltip の矢印を省きます。

### Floating と Command Palette

通常ギャラリー上端の **Floating** は Ruler と Canvas を含む右上400×400pxの例です。
端・角をドラッグし、90px以下に縮めると折りたたみ、矢印で寸法を復元できます。
利用可能な端から12px以内まで広げると、その軸をウィンドウ全体に広げます。
`PaneFloating::with_content` で実子、`set_titlebar_inset` で上端の予約領域、
`set_position` で保存値を渡せます。配置は `FloatingPosition`、寸法は
`FloatingDimension` で表し、確定時の `FloatingChanged` だけをホストで保存します。
小さいウィンドウでは表示だけを詰めます。

**Commands** またはギャラリーの Ctrl+P で、Open File／Save Project を検索できます。
上下キーは循環し、Enter またはクリックで選択を通知します。ファイル操作は実行せず、
例ではホストが回数と履歴を更新します。外部ホストは `CommandAction` を登録し、
`CommandPalette::open` に最近順のIDを渡し、閉じた後に届く `CommandInvoked` を処理します。
空欄では登録済みの最近の項目を重複なしで最大10件表示します。検索結果が空、
またはIME変換中の Enter は実行しません。Esc で閉じ、表示中の元の入力先へ戻ります。
両ウィジェットはスクロール面の外、`ModalRoot` を使う場合はその背景内に置きます。
起動ショートカットはホストが決め、ギャラリーでは Code にフォーカス中は開きません。

### ZUI とアプリの組み立て

ギャラリー左上の **◇** メニューの **Show ZUI** で作業面を出せます。中ボタンドラッグと
ホイールでパン、Alt+ホイールでポインター位置を基準にズームします。`PinchEvent` が届く
プラットフォームではピンチ中心を基準にズームします。目印は実際に押せるホストのボタンです。

`PaneZui::with_content` は毎フレームの `ZuiLayout` を渡します。`world_to_screen` と
`screen_to_world` はウィンドウ座標、`visible_rect` はワールド座標です。`place` で置く
子の描画と当たり判定を同じ領域で切り取ります。子の文字・寸法も拡縮する場合はホストが
`layout.transform.scale` を使います。CSS のように任意の子を一括でアフィン変換するAPIでは
ありません。`with_dots` でワールド原点を基準にしたドットを描けます。

`ZuiEvent` の `Begin`／`Preview`／`Commit`／`Cancel` でジェスチャーを追跡できます。
`Commit` の `after` を保存し、`set_transform` で復元します。Esc は ZUI にフォーカスが
あるときに取り消し、外部からの置換・中ボタンのキャプチャ喪失はプレビューを破棄します。
通常のホイールの確定は終了イベント、または200msの無入力で行います。

`Viewport` は現在のウィンドウの `StyleProfile` を読む面、`TitleBar` はアイコン・題名・
左右中央スロット、`TweeqApp` は題名・本文・オーバーレイを組む薄い部品です。外部ホストは
それぞれ単独で使うことも、既存の `ModalRoot` の背景に `TweeqApp` を置き、
`with_overlay` に既存の Palette などを渡すこともできます。OSのタイトルバーや
ウィンドウボタン、グローバルテーマ、永続化はホストの管理です。

### 相対ドラッグ（Windows、既定は無効）

デモの起動時に `--relative-motion` を渡すと、**Unranged Number、色見本、Drum、
Translate／Position の格子、Timecode** のドラッグに `WM_INPUT` の相対移動を使います。
ポインターが画面端で止まってからも同じ方向へマウスを動かし、値が変わり続けることを
確認できます。通常起動や利用できないデバイスでは従来どおり画面端までです。
Angle のダイヤル、範囲バー、色ピッカー内のパッド、Bézier の点は絶対座標を使います。

相対入力中もカーソルは表示されたままで、拘束や位置の移動は行いません。Raw Input の
カウントをドラッグ開始時のウィンドウ倍率で論理pxへ換算するため、感度は機器によって
通常ドラッグと異なります。マウスを離して確定後はUndoが1件、Esc・キャプチャ喪失・
Alt+Tabでは開始値に戻ることが追試の目安です。`--verify-capture-loss` も併用できます。

ホストは `RelativeMotionProvider` を GPUI のグローバルとして設定し、対象ウィンドウの
前景ドラッグにだけ `RelativeMotionSession` を返します。ウィジェットは Raw Input を
登録せず、提供なし・登録失敗・絶対入力のときは通常キャプチャに戻ります。
デモが相対入力を開始するのは、Windows がハードウェアのマウス押下と報告し、
ローカルセッションで Raw Input のマウスが1台だけ識別できる場合です。
ペン／タッチの互換入力や識別できない開始は通常キャプチャになります。
ドラッグ中の別デバイスのパケットは加算せず、入力の取り違えやキューの上限超過で
続行できない場合は、解放が続いても確定せずに開始値へ戻します。
相対移動を一度でも適用した後に入力元が途切れたときも、通常座標へ途中で乗り換えず
その操作を取り消します。相対移動をまだ適用していない開始時の失敗は通常入力へ戻ります。
デモは互換性のある既存登録を借り、競合する登録を変更しません。自分で追加した登録は
終了時も同じ登録であることを確認して解除します。Win32 に条件付き登録のAPIはないため、
同一プロセスで別の登録担当がいるホストでは登録処理を一元化してください。
ウィンドウを閉じた後も編集ビューとモデルを保持するホストは、最終 `Cancel` を
受け取れるようウィンドウを必要としない `Context::subscribe` を使用してください。

### Windowsでの追試

- **日本語IME**：数値欄を入力状態にして、タスクバーの既存IMEを「あ」に切り替えます。
  ローマ字キーで `nihonn` と打ち、Spaceから「日本」の候補を選んでEnterを押します。
  「日本」が数値欄に残り、確定まで元の数値が保たれることを確認します。
  もう一度Enterを押すと無効な数値として `Cancel` になり、元の値とUndo件数が戻ります。
  数字キーで `42` を入力する試験では、1回目のEnterでIMEだけが確定し、
  変換確定後に数値が `42` にプレビューされ、2回目のEnterでUndoが1件増えます。
  終了前にIMEを元の入力モードへ戻してください。
- **キャプチャ喪失**：上のどちらかの起動コマンドに `-- --verify-capture-loss` を追加します。
  各項目の最初のドラッグをウィンドウ内で行います。デモが左ボタン押下中のWin32
  キャプチャを解除し、直後に自身のウィンドウへ `WM_LBUTTONUP` を送ります。
  ターミナルに同じセッションの `Cancel` が1回、初期値と `undo=0` が出ることを確認します。
  2回目はウィンドウ外までドラッグしてボタンを離します。この回は通常のOS入力経路です。
  Number／Angle／Color ともに値が変わったときは `Commit` と Undo が1件ずつ増えます。
  Position の格子、または連結中の Size の幅をドラッグすると、喪失時の `Cancel` で
  両軸が初期値に戻り、余分な `Commit` が出ないことも確認できます。
  Timecode の横ドラッグと Bézier の点のドラッグでも同様に、開始フレームまたは全制御点が戻ります。

### 組み込み

組み込むアプリは `Number::new`／`Color::new` に値の読み取り関数を渡し、`EditEvent`
を購読します。Angle は `Number::with_angle_dial` でダイヤルを追加します。
`Boolean::new`、`InputString::new`、`Choice::radio`／`Choice::drum` も同じ方式で、
更新操作は `SetBoolean(bool)` または `SetString(String)` です。Choice のラベルと
値は `ChoiceOption` で分けられます。値を持たない `Button` はコールバックを呼び出します。
`Dropdown::new` は同じ `ChoiceOption` を使い、未確定のホバーは `SetString` でプレビュー
します。配置・dismiss は `Popover`、ウィンドウ内で共有する吹き出しは `TooltipLayer` と
`tooltip`、見出し・開閉グループは `parameter_heading`／`parameter_group` で組み込みます。
`Begin` の値を保存し、`Update` の `SetNumber(f64)`／`SetColor([f32; 4])` をプレビューとして適用します。
`Commit` で値が変わった場合だけ Undo を追加し、`Cancel` では開始値へ戻します。
アプリから値を置換する例とテーマの連携は [`windows.rs`](number-demo/src/windows.rs)
を参照してください。

複数編集を使う場合は、ウィンドウごとに `SelectionContext` のエンティティを作り、
対応する部品の `with_selection` で登録し、`selectable` で部品を囲みます。
複数対象のときだけ `SelectionEditEvent` が届くので、ホストで対象別に `Preview` を
適用し、`Commit` の前後を一件の Undo として記録します。`Cancel` は `before` 全件を
復元します。単一対象は既存の `EditEvent` を使います。ギャラリーの上段の履歴は
単一編集と複数編集を時系列に Undo／Redo し、下段は従来どおり項目別に Undo します。

座標・寸法は `VectorInput::new`／`translate`／`position`／`size` で作成します。
Vec の欄ごとの `VectorComponent` には数値制約と任意のアイコンを指定できます。
`VectorValue::try_from` と Vec のコンストラクターは2〜4次元以外を
`VectorDimensionsError` として返します。Vec の値読み取り関数は、構成と同じ次元を
返してください。親の `VectorEditEvent` の `Preview` にはベクトル全体が届きます。
キーボードでも表示するツールチップは `tooltip_with_focus` に既存のフォーカスハンドルを渡します。

`Timecode::new` は整数fpsと `i64` のフレーム読み取り関数を受け取ります。`CubicBezier::new` は
`[x1, y1, x2, y2]` の読み取り関数を受け取ります。`TimecodeEditEvent`／`CubicBezierEditEvent`
の `Preview` は値全体を渡すので、ホストで一件の Undo と開始値の復元を処理できます。
