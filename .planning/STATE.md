---
gsd_state_version: 1.0
milestone: v1.4
milestone_name: Play and resume
current_phase: 18
current_phase_name: Device simulation
current_plan: 01
status: complete
---

# 再開位置

Current Phase: 18

**Status:** Complete

[Phase 18 まで完了](ROADMAP.md#phase-18-device-simulation)。[DMG 互換性](../docs/ja/TESTING.md#dmg-の互換性と周辺機器)・[実ゲームの操作と再開](../docs/ja/TESTING.md#実ゲームと再開)・[周辺機器の模擬試験](../docs/ja/TESTING.md#周辺機器の模擬試験)を参照。物理的な振動・撮影・紙への出力は未確認。

Last activity: 2026-12-29 - [GAME GIRL ロゴと Crystal](../docs/ja/PLAY.md#起動時のイントロ)を追加。Mac のアプリ録画 3 回で合流と第 2 音の差は最大 12.0 ms。実スピーカーの遅延と物理パッドは未確認。

### Quick Tasks Completed

| # | Description | Date | Commit | Directory |
| --- | --- | --- | --- | --- |
| 261229-m6e | 日英ドキュメント整理・保守性調査 | 2026-12-29 | `ab94639` | [ガイド](../docs/ja/README.md) |
| 261229-mm3 | 混速リンクと長い GDMA の修正、ROM・保存・SDL 処理の整理 | 2026-12-29 | `e29fecb`・`08553d7`・`2362aab` | [回帰試験](../tests/link.rs) |
| 261229-o58 | 2 画面ローカル通信、入力とセーブの分離、ペア復元、通信デモ | 2026-12-29 | `32548cf` | [通信の回帰試験](../docs/ja/TESTING.md#通信の回帰試験) |
| 261229-okx | DMG・CGB 共通の起動演出と省略操作、音声同期とゲーム状態の検証 | 2026-12-29 | `d826819` | [起動演出の回帰試験](../src/window/intro/tests.rs) |
