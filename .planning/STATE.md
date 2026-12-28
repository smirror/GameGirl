---
gsd_state_version: 1.0
milestone: v1.0
milestone_name: DMG Core
current_phase: 3
current_phase_name: Timer IRQ
current_plan: Not started
status: ready_to_plan
---

# 再開位置

Current Phase: 3

[Timer IRQ](ROADMAP.md#phase-3-timer-irq) の計画から再開する。最初は [Bus](../src/bus.rs) の既存の 1 M-cycle 進行に内部カウンタを接続する。DIV リセット後に `TAC=0x05` を設定し、4 M-cycles で TIMA が一度だけ進むことを確認する。`step` の戻り値は再加算しない。
