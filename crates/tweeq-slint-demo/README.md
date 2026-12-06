# Slintギャラリー

Windowsではリポジトリのルートで`cargo run -p tweeq-slint-demo`を実行します。
Webではこのディレクトリで`trunk serve index.html --locked`を実行し、表示されたURLを開きます。
Slint 1.18.1、Rust 1.92以降、Webビルドには`wasm32-unknown-unknown`が必要です。

Numberはクリックで文字編集、矢印で増減、右クリックのResetで初期値へ戻せます。
バーの空いた部分からは押下位置を起点に、ハンドルからは現在値を起点にドラッグします。
Altで微調整、Shiftで加速、Qでスナップ。文字編集中もハンドルからドラッグできます。
文字入力は数値と`2+3*4`のような算術式をプレビューし、Enterまたは別の欄への移動で
確定します。不正な式を入力してから移動すると開始値に戻ります。
連続値のドラッグ中は感度の補助目盛も変化します。

Angleはダイヤルの針側から絶対回転、反対側から相対回転します。A/Rを押したまま
ドラッグすると開始モードを選べます。Q/Shiftまたはダイヤル中心から96〜160pxで
45°にスナップします。
ColorはスウォッチをクリックするとSV・Hue・AlphaとHSV/RGB/HEX表示のピッカーが開きます。
スウォッチをドラッグすると彩度と明度を調整し、H/F/Shift、S/V、A/Alt、R/G/Bで
対象チャンネルを切り替えます。ピッカーを開いたままウィンドウをリサイズできます。

Ctrl/Commandクリックで選択に追加し、Shiftクリックで間の入力も選べます。
「Unbounded」をCtrlクリックして「Color」を追加し、さらに「Number」を追加すると、
`x+i`は元の値にそれぞれ`0`と`2`を加えます。色は数式の対象外ですが選択順には含まれます。
「Color」と「Color + alpha」を選んでスウォッチをドラッグすると、異なる初期色に
彩度・明度の比率が反映されます。Escapeで編集全体を取消、離した後はUndoで一括復元できます。

Buttonは一度だけ通知し、Button Toggleは値を反転します。CheckboxとSwitchは
クリックまたはSpaceで反転し、右ドラッグでON、左ドラッグでOFFになります。
Stringは入力中に値が変わり、Enterやフォーカス移動で確定します。右クリックの
Resetで初期値に戻せます。Radioはセグメントを押して選択し、そのままドラッグで移動できます。
Drumはドラッグ・ホイール・矢印で増減し、文字入力で候補を検索できます。

ギャラリー下部の「Overlays」では、Dropdownの曖昧検索と長いリスト、Popoverの
内部操作・外側クリック・手動閉鎖、TooltipのホバーとTabフォーカスを試せます。
「Options」を閉じて開き直してもDropdownの値は保持されます。
長いリストは上下の続きの印を表示し、ホイール・タッチ・矢印キーで移動できます。
原版の印へのホバーによる自動スクロールと、スクロールに合わせてメニューを上方へ広げる挙動は未対応です。

「Geometry」のVecは成分別に編集できます。Translateは右・下が正、Shiftで5倍、
Altで0.1倍、X/Yで軸を拘束します。PositionはハンドルとX/Yの入力を同期します。
Sizeは中央のチェーンで比率固定を切り替えます。各操作は一回のUndoで戻ります。

「Time and easing」では、Timecodeの右クリックでFrames／SMPTE表示を切り替えます。
SMPTEは桁ごとに入力・ドラッグでき、Shift／Altで単位を上下、T（F）／S／M／Hで
固定し、Qで下位桁の余りを保持します。矢印は秒、Alt併用はフレーム、Shift併用は分です。
Bézierは小さな曲線を開き、2つの制御点をドラッグできます。Tabで制御点を選び、
矢印でも移動できます。ドラッグ中のEscapeは開始値に戻します。

「Generated values」のShuffleはホストが`blue`／`red`を生成し、任意アイコンの
例は値を変えません。「Layer properties」は浅いオブジェクトを編集します。
CodeはEnterで改行、Ctrl／Command+Enterまたはフォーカス移動で確定、
Escapeで下書きを破棄します。「Cancel form」はフィールド値を読み込み時へ戻します。
通常のUndoはフィールド単位で、フォーム全体の復元は一括で戻せます。
フォームの下の「Numeric Shuffle」は `10 → 17` を1件の編集として記録します。

`Pointer lock`をオンにすると、バーのないNumber、相対Angle、スウォッチ、Drum、Translate、Timecodeのドラッグ中にポインターをロックします。
ロックを取得できない場合も、通常のドラッグで調整できます。
Escapeは編集前の値に戻し、ドラッグ中にウィンドウのフォーカスを失った場合も取り消します。

原版Vueの公開版では、Number/HEXのプレビューをEscapeで確定値から戻さない場合があります。
Slint版では既存の取消とUndoに合わせて戻します。Stringの`x`/`i`式、
Colorのホイール色相操作・スポイトは未対応です。
Angleのドラッグガイドは1周分の円弧を表示します。値には複数回転が反映されます。
Radioは均等幅で、原版のラベルに応じた可変幅は未反映です。Drumは隣の候補の
クリップ処理が、ColorはHueリングとドラッグ中のラベルの位置が原版と異なります。

最下部の「Workspace」では、固定Vue `ab8e7aa` を読み込む比較用ホストの実測に合わせ、
200×24pxのRulerに整数・任意目盛、480×96pxのTimelineにホストのラベルとボタンを
置いています。Timelineは横ホイールでパン、Alt+縦ホイールでポインター位置を中心に
ズームできます。縦ホイールだけならギャラリーがスクロールします。
表示範囲・子のクリック結果・ズーム確定回数は作例の表示で確認できます。
起動中のWebギャラリーは `node scripts/check-slint-viewport.mjs <URL>` で追試できます。
Rulerのラベル間隔とCodeポップアップのサイズ・操作も確認するには `--visual-fixes` を付けます。

Workspaceの「Panels」には、固定Vue `ab8e7aa` の比較用ホストに合わせた400×112pxの
Splitと、通常／persistentのExpandable、横／縦Tabsがあります。各部品内のボタンは
ホストが配置したものです。追試は `node scripts/check-slint-viewport.mjs <URL> --panels` です。

WebギャラリーにはSlintの帰属表示があります。バッジはSixtyFPS GmbHの公式素材です。[Slint Brand Guidelines](https://slint.dev/brand-guidelines) · [CC BY-ND 4.0](https://creativecommons.org/licenses/by-nd/4.0/)
