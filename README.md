# GameGirl

Rust で作る初代 Game Boy（DMG）エミュレータです。ROM-only・MBC1・MBC2・MBC5（振動なし）に対応し、背景・Window レイヤー・スプライトを 160×144 の 4 階調で描画します。キーボードで 8 ボタンを操作できます。音声は未対応です。

## Hello World を表示する

Rust と Cargo に加えて、ウィンドウ表示には SDL2 が必要です。macOS では Homebrew の `sdl2` と `pkg-config`、Debian / Ubuntu では `libsdl2-dev` を用意します。

```sh
cargo run --release --features window -- --window roms/hello-world/hello-world.gb
```

![Hello World の背景を SDL2 で 4 倍表示した結果](docs/images/hello-world.png)

Esc キーまたはウィンドウを閉じると終了します。ROM パスの後に `180` を付けると約 3 秒で自動終了します。表示例は実行した ROM の出力で、画像ファイルを読み込んで表示しているわけではありません。

## ボタンを試す

```sh
cargo run --release --features window -- --window roms/joypad/joypad.gb
```

矢印キーで十字キー、`Z` で A、`X` で B、`Backspace` で SELECT、`Enter` で START を操作します。押しているボタンだけ白黒が反転します。ウィンドウからフォーカスを外すとすべてのボタンを離します。

![入力診断 ROM で右と A を同時に押したフレーム](docs/images/joypad.png)

[診断 ROM](roms/joypad/joypad.asm) が VBlank ごとに JOYP を読み、スプライトのパレットを切り替えます。下段の SELECT / START は DMG の Window レイヤーに表示します。ビルド済みの ROM を同梱しているため、実行にアセンブラは不要です。

## 画面なしで試す

以下は SDL2 不要です。リポジトリのルートで実行します。

```sh
cargo run -- roms/hello-world/hello-world.gb          # ヘッダー表示のみ
cargo run -- --test-rom roms/serial/pass.gb 6000     # 送信線から PASS を検出
cargo run -- --test-rom roms/serial/timer_irq.gb 6000 # HALT → タイマー割り込み → RETI
cargo test --test lcd_rom                             # Hello World と mooneye
cargo test --test joypad_rom                          # 8 ボタン、割り込み、押下・解放後の画面
cargo test --release blargg                           # CPU 命令・タイミングの診断
cargo test
```

[ROM 統合テスト](tests/lcd_rom.rs)では Hello World が転送するタイルとマップに加え、背景の全 23,040 画素を[期待画像](tests/fixtures/hello-world.pgm)と照合します。mooneye は ROM ごとの結果通知位置でレジスタを確認します。blargg の `cpu_instrs` と `instr_timing` は送信内容を照合します。カートリッジ RAM は実行中のみ保持し、セーブの永続化には未対応です。

`--test-rom <ROM> [上限M-cycle数]` は、送信が完了した先頭 5 バイトが `PASS\n` のときだけ成功します。`FAIL\n`、想定外の信号、未実装命令、時間切れは PC と経過時間を表示して失敗します。上限は既定で 1,000,000 M-cycles、判定は命令境界です。既存のすべてのテスト ROM に共通する合否判定ではありません。

## 開発資料

- [開発ロードマップ](.planning/ROADMAP.md) — 何を作り、どの ROM で動作を確認するか
- [DMG コア設計の比較](docs/dmg_core_design.md) — 命令処理の共通化、通信・周辺機器の境界、検証結果
- [日本語ドキュメント](docs/ja/README.md) — セットアップ、現在の構成、テスト方法
- [Game Boy 仕様まとめ](docs/gameboy_architecture_summary.md) — CPU、メモリ、割り込み、タイマー、PPU
- [実装の進め方と参考資料](docs/hot_to_proceed.md) — 仕様書、参考実装、テスト ROM の調べ方、開発記事
- [同梱 ROM](roms/) — Hello World、入力診断、blargg、mooneye
