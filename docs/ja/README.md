# GameGirl 日本語ガイド

[プロジェクト概要](../../README.md) · [English guide](../GETTING-STARTED.md)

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

- [DMG の仕様まとめ](../gameboy_architecture_summary.md)
- [命令処理と周辺機器の設計比較](../dmg_core_design.md)
- [仕様書・参考実装・テスト ROM の調べ方](../hot_to_proceed.md)
