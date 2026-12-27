---
gsd_state_version: 1.0
milestone: v1.0
milestone_name: DMG Core
current_phase: 2
current_phase_name: Serial ROM
current_plan: Not started
status: ready_to_plan
---

# 再開位置

Current Phase: 2

[Serial ROM](ROADMAP.md#phase-2-serial-rom) の計画から再開する。最初のテストは、ROM の `0x0100` に置いた `JP 0x0150` を [Bus](../src/bus.rs) 経由で 1 命令実行し、`PC=0x0150`、`SP=0xFFFE`、経過 4 M-cycles を確認する。
