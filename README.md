# GameGirl

Rust で作る初代 Game Boy（DMG）エミュレータです。ROM-only・MBC1・MBC2・MBC5（振動なし）のプログラムを画面なしで実行し、シリアル通信、タイマー割り込み、LCD の進行と VRAM の内容を検証できます。画面描画・ゲーム操作にはまだ対応していません。

## 試す

Rust と Cargo を用意し、リポジトリのルートで実行します。

```sh
cargo run -- roms/hello-world/hello-world.gb          # ヘッダー表示のみ
cargo run -- --test-rom roms/serial/pass.gb 6000     # 送信線から PASS を検出
cargo run -- --test-rom roms/serial/timer_irq.gb 6000 # HALT → タイマー割り込み → RETI
cargo test --test lcd_rom                             # Hello World と mooneye
cargo test --release blargg                           # CPU 命令・タイミングの診断
cargo test
```

[ROM 統合テスト](tests/lcd_rom.rs)では Hello World が VBlank を待って転送するタイルとマップを全バイト照合します。mooneye は ROM ごとの結果通知位置でレジスタを確認します。blargg の `cpu_instrs` と `instr_timing` は送信内容を照合します。カートリッジ RAM は実行中のみ保持し、セーブの永続化には未対応です。

`--test-rom <ROM> [上限M-cycle数]` は、送信が完了した先頭 5 バイトが `PASS\n` のときだけ成功します。`FAIL\n`、想定外の信号、未実装命令、時間切れは PC と経過時間を表示して失敗します。上限は既定で 1,000,000 M-cycles、判定は命令境界です。既存のすべてのテスト ROM に共通する合否判定ではありません。

## 開発資料

- [開発ロードマップ](.planning/ROADMAP.md) — 何を作り、どの ROM で動作を確認するか
- [DMG コア設計の比較](docs/dmg_core_design.md) — 命令処理の共通化、通信・周辺機器の境界、検証結果
- [日本語ドキュメント](docs/ja/README.md) — セットアップ、現在の構成、テスト方法
- [Game Boy 仕様まとめ](docs/gameboy_architecture_summary.md) — CPU、メモリ、割り込み、タイマー、PPU
- [実装の進め方と参考資料](docs/hot_to_proceed.md) — 仕様書、参考実装、テスト ROM の調べ方、開発記事
- [同梱 ROM](roms/) — Hello World、blargg、mooneye
