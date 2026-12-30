# GameGirl 日本語ガイド

![GameGirl のロゴ](../images/gamegirl.png)

GameGirl は Rust 製の Game Boy（DMG）・Game Boy Color（CGB）エミュレータです。1 台のパソコンで 2 人の通信プレイを楽しんだり、画面なしで診断 ROM を実行したりできます。

[English overview](../../README.md) · [English documentation](../README.md)

## ゲームを選んで遊ぶ

[Rust と SDL2 を準備](GETTING-STARTED.md)し、リポジトリ直下で実行します。

```sh
cargo run --release --features window -- --gui ./roms
```

↑↓ で選び、Enter で開きます。初めてなら `hello-world/hello-world.gb`、ボタンを試すなら `joypad/joypad.gb` を選んでください。自分のゲームを遊ぶ場合は、`./roms` を利用権のある ROM のフォルダに替えます。

![同梱の Hello World を実行した画面](../images/hello-world.png)

十字キーは矢印、A / B は Z / X、Select / Start は Backspace / Enter です。F1 で一覧に戻り、Esc で一覧をキャンセルするかゲームを終了します。[操作とゲームパッド設定](PLAY.md#キーとゲームパッド)

## 2 台で通信する

`--gui` の最初の一覧で **F2** を押すか、次のコマンドで起動します。P1（左）、P2（右）の順に ROM を選ぶと、仮想通信ケーブルを接続した状態で始まります。

```sh
cargo run --release --features window -- --link ./roms
```

プレイ中の F2 は接続・切断、F5 / F8 は 2 台まとめて保存・復元です。1 人用のセーブとは別です。[通信デモ](PLAY.md#通信デモ)では相手のボタン操作に応じて画面が変わります。

## 音声とセーブ

- 音を出すには `--gui`、`--window`、`--link` の後に `--audio` を付けます。Hello World と入力診断 ROM は無音です。
- **F5 で中断状態を保存、F8 で復元**します。1 人用は ROM ごとに 1 スロット（`.ggstate`）、通信時は 2 台で 1 スロット（`.gglink`）です。
- バッテリー付き ROM のセーブ（`.ggsav`）は別ファイルです。古いステートを復元して終了するとゲーム内のセーブも巻き戻ります。[保存先と注意点](CONFIGURATION.md#保存ファイル)

## 画面なしで試す

SDL2 は不要です。ROM パスだけを渡した場合はヘッダーを表示し、ゲームを実行しません。

```sh
cargo run -- roms/hello-world/hello-world.gb
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo test --locked
```

`--test-rom` は先頭に `PASS\n` を送信する診断専用です。blargg や mooneye の判定には[専用のテスト](TESTING.md)を使います。

## 使う

| やりたいこと | 参照先 |
| --- | --- |
| ビルドして同梱 ROM を試す | [セットアップとトラブル対処](GETTING-STARTED.md) |
| ゲームを切り替える、保存位置から再開する | [操作ガイド](PLAY.md)・[ボタンの割り当て](PLAY.md#キーとゲームパッド) |
| 2 台で通信する、通信デモを試す | [ローカル通信](PLAY.md#ローカル通信) |
| 起動オプションや保存先を調べる | [CLI・対応カートリッジ・保存ファイル](CONFIGURATION.md) |
| 動作確認の範囲を知る | [実ゲームと再開](TESTING.md#実ゲームと再開)・[周辺機器の模擬試験](TESTING.md#周辺機器の模擬試験) |

## 開発する

- [開発手順と CI](DEVELOPMENT.md)・[テストの選び方と判定方法](TESTING.md)・[変更提案と不具合報告](CONTRIBUTING.md)
- [現在の構成と精度の限界](ARCHITECTURE.md)・[実装順](../../.planning/ROADMAP.md)・[合格条件](../../.planning/REQUIREMENTS.md)

## 仕様を調べる

以下は実装状況ではなく、ハードウェアの仕様や設計の背景を調べるための資料です。

- [DMG の仕様まとめ](gameboy_architecture_summary.md)
- [命令処理と周辺機器の設計比較](dmg_core_design.md)
- [仕様書・参考実装・テスト ROM の調べ方](hot_to_proceed.md)
