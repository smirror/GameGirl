---
gsd_state_version: 1.0
milestone: v1.4
milestone_name: Play and resume
current_phase: 18
current_phase_name: Physical devices
current_plan: 01
status: executing
---

# 再開位置

Current Phase: 18

**Status:** Executing — 実機確認待ち

Phase 12〜17 の検証結果は [LCD 回帰試験](../tests/lcd_rom.rs) と [ゲーム・ステート・操作の確認](../docs/ja/PLAY.md) を参照。Phase 18 は [診断 ROM](../examples/device_roms.rs) と模擬接続まで。振動対応パッド、試験対象を指定したカメラ、印刷先と試し刷りの許可が必要。

[Phase 7〜11](ROADMAP.md#phase-7-lcd-transfer) の DMG 互換性、セーブ、通信・周辺機器、音声まで完了。[検証手順とデバイス出力結果](../docs/ja/TESTING.md#dmg-の互換性と周辺機器)・[操作方法](../README.md#音声とセーブ)・[精度の限界](../docs/ja/ARCHITECTURE.md#音声と精度の限界)を参照。Phase 12〜18 の条件は [ロードマップ](ROADMAP.md#phase-12-lcd-startup)を参照。
