# GameGirl 開発ロードマップ

初代 Game Boy（DMG）の ROM を、**実行結果 → 割り込みからの復帰 → 映像メモリの内容 → 描画と入力** の順で確かめる。CPU 全命令の完成を待たず、各 ROM に必要な命令を正しいフラグと所要時間のテスト付きで増やす。

[設計方針](PROJECT.md) · [合格条件と要件 ID](REQUIREMENTS.md) · [次の作業](STATE.md)

## v1.0 — 画面なしで検証できる DMG コア

**出発点（Phase 1 完了）**：[CLI](../src/main.rs) はヘッダーを表示し、[Cartridge](../src/cartridge.rs) は ROM-only を受け付ける。[Bus](../src/bus.rs) 経由でメモリを読み書きする。

- [x] **Phase 2: Serial ROM** — 自作 ROM がシリアルで合否を返す。
- [x] **Phase 3: Timer IRQ** — タイマーで HALT から復帰し、元の処理を続行する。
- [x] **Phase 4: LCD timing** — [同梱 ROM のテスト](../tests/lcd_rom.rs)で VBlank 待ち、VRAM の更新、mooneye の成功通知を検証する。

## v1.1 — 最初の画面

- [x] **Phase 5: DMG background** — 背景を 160×144 のバッファに描き、[期待画像](../tests/fixtures/hello-world.pgm)と照合して [SDL2 のウィンドウ](../src/window.rs)に表示する。

## v1.2 — 操作できる DMG

- [x] **Phase 6: Window, sprites and Joypad** — [診断 ROM](../roms/joypad/joypad.asm) が入力を読み、Window とスプライトの合成結果を[全画面で検証](../tests/joypad_rom.rs)する。

<details>
<summary>その先の互換性と周辺機器</summary>

| 目標 | 実装と確認方法 |
| --- | --- |
| CPU の互換性 | MBC1 で [cpu_instrs](../roms/blargg-gb-tests/cpu_instrs/) の全 11 項目と [instr_timing](../roms/blargg-gb-tests/instr_timing/) のシリアル出力を検証済み。STOP、割り込み受付中の競合、実機の起動タイミングは別に検証する。 |
| 通信・周辺機器 | [接続口の設計比較](../docs/dmg_core_design.md)をもとに、未接続、2 台の通信、プリンタ初期化を同じ本体で試す。カメラや振動は通信ポートではなく Cartridge 側で扱う。 |
| セーブ | [MBC1・MBC2・振動なしの MBC5](../src/cartridge/mapper.rs) のバンク切り替えと RAM は実装済み。MBC3 / RTC とバッテリー付き RAM の永続化に対応し、再起動後の復元を確認する。 |
| 音声 | APU の矩形波 2 系統、波形、ノイズを [dmg_sound](../roms/blargg-gb-tests/dmg_sound/) で検証してから音声出力につなぐ。 |

CGB 固有のメモリバンク、パレット、倍速動作は DMG の回帰テストが安定してから扱う。

</details>

## 各段階の完了条件

### Phase 2: Serial ROM

**Goal**: テストから本物の命令列を実行し、誤動作と無限ループを区別できるようにする。

**Requirements**: [BOOT-01, CPU-01, CPU-02, CPU-03, CPU-06, SERIAL-01, TEST-02, TEST-03]

**Success Criteria**:
1. [自作 ROM](../roms/serial/pass.gb) は `0x0100` からジャンプし、`LD` と `LDH` で `SB` / `SC` に書き、転送完了を待つ。`cargo run -- --test-rom roms/serial/pass.gb 6000` で実行できる。
2. [診断テスト](../src/rom_test.rs)で、送信済みの `PASS\n` だけが合格。`FAIL\n`、想定外の信号、未実装命令、終了しないループを区別する。

### Phase 3: Timer IRQ

**Goal**: CPU が命令を実行していない間も、同じ時計でタイマーと割り込みが進むことを示す。

**Depends on**: Phase 2

**Requirements**: [CPU-04, CPU-05, TIME-01, TIME-02, TIME-03, INT-01, INT-02]

**Success Criteria**:
1. [自作 ROM](../roms/serial/timer_irq.gb) がタイマー割り込みだけを許可して HALT し、割り込み先 `0x0050` で WRAM を更新する。`RETI` 後に更新値と復帰を確認して初めて `PASS\n` を送る。
2. 同じ ROM でタイマーだけを止めると復帰しない。実時間ではなく、経過 M-cycle 数の上限で検出できる。

### Phase 4: LCD timing

**Goal**: 画素を描く前に、LCD の進行とメモリアクセスの制約を ROM から検証する。

**Depends on**: Phase 3

**Requirements**: [PPU-01, PPU-02, PPU-03, TEST-01, TEST-04]

**Success Criteria**:
1. [Hello World](../roms/hello-world/hello-world.gb) が [VBlank 待ち](../roms/hello-world/hello-world.asm#L14-L58)を抜け、LCD を止めてタイルとマップを転送し、再開して `Done` に達する。VRAM の `0x9000` と `0x9800` からそれぞれ `0x460`、`0x240` バイトを ROM の転送元と比較する。画面表示はまだ不要。
2. [mooneye `reg_f.gb`](../roms/mooneye/acceptance/bits/reg_f.gb) が[結果通知](../roms/mooneye/acceptance/bits/reg_f.sym#L78-L92)の `LD B,B` に達し、`B,C,D,E,H,L` が `03,05,08,0D,15,22`（16 進）なら合格。全て `42` なら失敗。終了処理にも LY 待ちがあるため、この段階で実行する。

### Phase 5: DMG background

**Goal**: CPU が書き込んだ VRAM と LCD レジスタから最初の背景画面を再現し、コアと表示先を分離する。

**Depends on**: Phase 4

**Requirements**: [BG-01, BG-02, VIEW-01]

**Success Criteria**:
1. Hello World が実際に転送した背景を 160×144 の 4 階調で描き、独立して作った期待画像と全画素を照合する。
2. 同じバッファを整数倍でウィンドウに表示する。既定のテスト・ヘッダー表示・シリアル診断には GUI を要求しない。

### Phase 6: Window, sprites and Joypad

**Goal**: DMG の Window、スプライト、入力を ROM の実行でつなぐ。

**Depends on**: Phase 5

**Requirements**: [WIN-01, OBJ-01, PAD-01, PAD-02]

**Success Criteria**:
1. Window と OBJ の重なり、優先順位、行制限を画素で確認する。
2. キー入力を本体のボタンに変換し、ROM-only の診断 ROM で JOYP の選択、割り込み、画面変化まで再現する。
