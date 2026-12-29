# ゲームを選んで再開する

[日本語ガイド](README.md) · [セットアップ](GETTING-STARTED.md) · [起動オプションと保存先](CONFIGURATION.md) · [English](../CONFIGURATION.md)

```sh
cargo run --release --features window -- --gui ./roms
```

`./roms` は利用権のある ROM を置いた書き込み可能なフォルダに替えられます。音を出す場合は `--gui` の後に `--audio` を付けます。

- ↑↓ または Page Up / Down で移動し、Enter または → で開きます。← または Backspace で親フォルダに戻ります。
- 一覧ではファイルのクリックやドロップでも開けます。名前が `?` で表示された場合はウィンドウのタイトルを確認してください。
- 読み込めない ROM を選ぶと一覧にエラーが表示されます。別のファイルを選ぶか、Esc で元のゲームに戻れます。

## 起動時のイントロ

`--gui` では最初の一覧を開く前に、`--window` では ROM の読み込みに成功してゲームが始まる前に、約 2.3 秒のイントロが起動ごとに 1 回だけ流れます。DMG と CGB で共通の演出で、ブート ROM ではありません。再生中はゲームのフレームが進みません。`--audio` を付けたときだけ、GAME GIRL ロゴの合流に合わせて Crystal の 2 音が鳴ります。

- **Enter / Z** または SDL コントローラーの **Start / A** でスキップします。Esc を押すかウィンドウを閉じると終了します。
- 最初から省くには `--gui` または `--window` の後に `--skip-intro` を付けます。`--window` で最大フレーム数（`max-frames`）または `--resume` を指定した場合や、`--link` で起動した場合も流れません。
- ROM の切り替え、F1 での一覧表示、F8 でのステート復元、リセットでは再生されません。

### Advance 版の起動画面を試す

下段に ADVANCE が現れる Affine 版は、ROM なしでプレビューできます。次のコマンドは Crystal Advance の完成音とともに約 2.3 秒間再生し、自動で終了します。無音にするには末尾の `-- --audio` を省きます。

```sh
cargo run --release --features window --example advance_intro -- --audio
```

このプレビューは GBA のエミュレーションではありません。通常の `--gui` と `--window` は引き続き DMG・CGB 共通の起動画面を使用します。

## ローカル通信

`--gui` の最初の一覧で **F2** を押すか、`--link ./roms` で起動します。P1（左）、P2（右）の順に選択します。同じ ROM を 2 回選んでも、[セーブは別々](CONFIGURATION.md#保存ファイル)です。ゲーム内で通信メニューに入り、それぞれのソフトの手順に従ってください。別々に起動したアプリ同士やネットワーク越しには接続できません。

| 操作 | P1（左） | P2（右） |
| --- | --- | --- |
| 十字キー | 矢印 | W / A / S / D |
| A / B | Z / X | J / K |
| Select / Start | Backspace / Enter | U / I |
| ゲームパッド | 最初の 1 台 | 次の 1 台 |

- **F2**：ケーブルを切断・再接続。初期状態は `LINK ON` です。切断中も両方のゲームは進みます。
- **F5 / F8**：2 台とケーブルの状態をまとめて保存・復元。再起動後は同じ順序で ROM を開きます。
- **F1**：両方のバッテリーを保存して新しいペアを選択。Esc で 1 つ前に戻ります。選び直しをキャンセルすれば元の 2 台を続行できます。プレイ中の Esc は終了です。下のバーもクリックできます。

### 通信デモ

手持ちのゲームなしでも試せます。1 行目は初回だけ実行してください。既存の診断 ROM は上書きしません。

```sh
cargo run --example device_roms -- --link target/link-demo
cargo run --release --features window -- --link target/link-demo/link-p1.gb target/link-demo/link-p2.gb
```

それぞれの画面に**相手の A ボタン**を表示します。Z を押すと右、J を押すと左だけが反転します。F2 で切断すると両方が白くなり、再接続すると表示が戻ります。これは[通信経路の診断](TESTING.md#通信の回帰試験)で、実ゲームの通信互換性を保証するものではありません。

![通信デモで P1 の Z を押して右画面だけが反転した状態](../images/local-link.png)

## 保存と再開

macOS では Ctrl の代わりに Cmd も使えます。

| 操作 | キー | 動作 |
| --- | --- | --- |
| 一覧を開く | F1 / Ctrl+O | 1 人用の `--gui` では同じパスを選ぶと続行。別の ROM に切り替えるときはバッテリー RAM を保存。 |
| ステート保存 | F5 / Ctrl+S | その ROM の 1 スロットに保存。成功すると `State saved`。 |
| ステート復元 | F8 / Ctrl+L | 保存時点に戻して入力を解除。成功すると `State restored`。 |
| 終了 | Esc | プレイ中と起動直後の一覧では終了。プレイ中に開いた一覧ではキャンセル。 |

再起動後は**同じ ROM を開いて F8** を押します。古いステートに戻すとゲーム内のセーブも巻き戻ることがあります。`State error` が出たら、端末のエラーと[保存先](CONFIGURATION.md#保存ファイル)を確認してください。

直接起動でも保存・復元できます。次の例では、最初に 600 期間（約 10 秒）実行して保存し、次にその続きから始めます。

```sh
cargo run --release --features window -- --window --save-state path/to/game.gb 600
cargo run --release --features window -- --window --resume path/to/game.gb
```

## キーとゲームパッド

| Game Boy | キーボード | SDL GameController |
| --- | --- | --- |
| 十字キー | 矢印 | D-pad |
| A / B | Z / X | A / B |
| Select / Start | Backspace / Enter | Back / Start |

複数の入力元で同じボタンを押すと、すべて離すまで押下が続きます。フォーカスを外すと全ボタンと振動を解除します。パッドを認識しない場合は USB 接続、OS のペアリング、SDL の対応を確認します。

```sh
cargo run --release --features window -- --window --controls controls.txt roms/joypad/joypad.gb
```

初回は `controls.txt` がなければ雛形を作ります。終了後に編集し、同じ引数で再起動してください。`--gui` でも指定できます。

- 形式は `ボタン = SDL キー名, SDL コントローラーボタン名`。例：`A = Space, y`。
- 8 ボタンすべてを指定し、キーとパッドのボタンはそれぞれ重複させません。Esc、F1、F5、F8 は予約済みです。
- 未知の名前、重複、16 KiB 超過などはファイルを書き換えず既定値に戻します。ファイル自体を読み書きできない場合は起動を中止します。

![入力診断 ROM で右と A を押した表示。押しているボタンだけが反転する](../images/joypad.png)

## 周辺機器のシミュレーション

機器なしで確認するには[模擬試験](TESTING.md#周辺機器の模擬試験)を使います。物理的な振動、撮影、紙への印刷は未確認です。[実ゲームで確認した操作と再開](TESTING.md#実ゲームと再開)とは別の試験です。

## 実機を使う診断

[診断 ROM](../../examples/device_roms.rs) は空の専用フォルダに作ります。同名のファイルは上書きしません。

```sh
cargo run --example device_roms -- ./local-diagnostics
cargo run --release --features window -- --window ./local-diagnostics/rumble.gb
```

振動対応パッドでは A を押した間だけ絵が反転して振動するか、離したとき・フォーカス喪失時・切断時に止まるかを確認します。再接続後も試します。

**撮影・印刷は対象と許可を確認してから**、上の `--window` 以降を次のどちらかに置き換えてください。`--gui` では撮影・印刷は行いません。診断中は `--resume` や F8 などで復元できません。

- `--window --camera "カメラ名" ./local-diagnostics/camera.gb`：macOS の FFmpeg / AVFoundation で音声なしの 1 枚を取得します。他の機器と区別できる正式名を指定します。番号、数字で始まる名称、画面入力は使えません。白黒のテストカード以外は写さず、中央の 128×112 画素で配置と向きを確認します。RAM やステートに画像が残り得るため、外部と同期しないでください。
- `--window --printer キュー名 ./local-diagnostics/printer.gb`：ROM が転送した 160×64 のテストカードを 1 ページの PDF にし、指定した CUPS キューへ `lp` で 1 部送信します。ジョブ ID は受付結果にすぎません。紙の絵柄と左から白・明灰・暗灰・黒の順を確認します。中断したらキューを確認し、重複送信を避けてください。
