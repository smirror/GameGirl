# GameGirl

Rust 製の Game Boy（DMG）・Game Boy Color（CGB）エミュレータです。ROM を一覧から選んで遊ぶほか、画面なしでヘッダーの確認や診断 ROM の実行もできます。

[日本語ガイド](docs/ja/README.md) · [English guide](docs/GETTING-STARTED.md) · [開発者向け](docs/ja/DEVELOPMENT.md)

## ゲームを選んで遊ぶ

[Rust と SDL2 を準備](docs/ja/GETTING-STARTED.md)し、リポジトリ直下で実行します。

```sh
cargo run --release --features window -- --gui ./roms
```

↑↓ で選び、Enter で開きます。初めてなら `hello-world/hello-world.gb`、ボタンを試すなら `joypad/joypad.gb` を選んでください。自分のゲームを遊ぶ場合は、`./roms` を利用権のある ROM のフォルダに替えます。

![同梱の Hello World を実行した画面](docs/images/hello-world.png)

十字キーは矢印、A / B は Z / X、Select / Start は Backspace / Enter です。F1 で一覧に戻り、Esc で一覧をキャンセルするかゲームを終了します。[操作とゲームパッド設定](docs/ja/PLAY.md)

## 2 台で通信する

`--gui` の最初の一覧で **F2** を押すか、次のコマンドで起動します。P1（左）、P2（右）の順に ROM を選ぶと、仮想通信ケーブルを接続した状態で始まります。

```sh
cargo run --release --features window -- --link ./roms
```

プレイ中の F2 は接続・切断、F5 / F8 は 2 台まとめて保存・復元です。1 人用のセーブとは別です。[2 人分の操作と、相手の画面を反転させる通信デモ](docs/ja/PLAY.md#ローカル通信)

## 音声とセーブ

- 音を出すには `--gui`、`--window`、`--link` の後に `--audio` を付けます。Hello World と入力診断 ROM は無音です。
- **F5 で中断状態を保存、F8 で復元**します。1 人用は ROM ごとに 1 スロット（`.ggstate`）、通信時は 2 台で 1 スロット（`.gglink`）です。
- バッテリー付き ROM のセーブ（`.ggsav`）は別ファイルです。古いステートを復元して終了するとゲーム内のセーブも巻き戻ります。[保存先と注意点](docs/ja/CONFIGURATION.md#保存ファイル)

## 画面なしで試す

SDL2 は不要です。ROM パスだけを渡した場合はヘッダーを表示し、ゲームを実行しません。

```sh
cargo run -- roms/hello-world/hello-world.gb
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo test --locked
```

`--test-rom` は先頭に `PASS\n` を送信する診断専用です。blargg や mooneye の判定には[専用のテスト](docs/ja/TESTING.md)を使います。

[CLI と対応カートリッジ](docs/ja/CONFIGURATION.md) · [実ゲームの検証結果](docs/ja/TESTING.md#実ゲームと再開) · [設計と制限](docs/ja/ARCHITECTURE.md) · [ロードマップ](.planning/ROADMAP.md)
