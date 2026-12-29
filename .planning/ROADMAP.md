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

## v1.3 — DMG の互換性と周辺機器

- [x] **Phase 7: LCD transfer** — 可変長の画素転送。
- [x] **Phase 8: Battery and RTC** — バッテリー RAM と MBC3 の保存・復元。
- [x] **Phase 9: DMG CPU** — STOP、割り込み競合、起動状態。
- [x] **Phase 10: Link and devices** — 通信とカートリッジ周辺機器。
- [x] **Phase 11: DMG audio** — APU とホスト音声。

<details>
<summary>検証方針</summary>

| 目標 | 実装と確認方法 |
| --- | --- |
| CPU の互換性 | MBC1 で [cpu_instrs](../roms/blargg-gb-tests/cpu_instrs/) の全 11 項目と [instr_timing](../roms/blargg-gb-tests/instr_timing/) のシリアル出力を検証済み。[STOP](../tests/cpu_dmg.rs)、割り込み受付中の競合、DMG ABC のレジスタ・DIV 起動位相を検証済み。 |
| 通信・周辺機器 | [接続口の設計比較](../docs/dmg_core_design.md)をもとに、[未接続、2 台の通信、プリンタ初期化](../tests/link.rs)を検証済み。カメラと振動は [Cartridge 側の診断](../tests/cartridge_devices.rs)で確認する。 |
| セーブ | [バッテリー RAM と MBC3 の時計](../src/save.rs)を保存し、[別プロセスでの復元](../tests/save.rs)を検証済み。 |
| 音声 | APU の矩形波 2 系統、波形、ノイズを [dmg_sound](../tests/dmg_sound.rs) で検証し、[CoreAudio 出力](../docs/ja/TESTING.md#実デバイスの出力確認)を確認済み。 |

CGB 固有のメモリバンク、パレット、倍速動作は [Phase 14](#phase-14-cgb-hardware) で取り扱う。

</details>

## v1.4 — ゲームの選択・操作・再開と周辺機器

- [x] **Phase 12: LCD startup** — 初回走査線と STAT の修正。
- [x] **Phase 13: DMG games** — DMG 実ゲームの検証。
- [x] **Phase 14: CGB hardware** — カラー表示、メモリ制御、倍速。
- [x] **Phase 15: Save states** — 中断・復元。
- [x] **Phase 16: Input mapping** — ゲームパッドと設定。
- [x] **Phase 17: Desktop launcher** — GUI から選択・操作・再開。
- [x] **Phase 18: Device simulation** — ゲームパッド・カメラ・プリンタの接続機能と模擬試験。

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

### Phase 7: LCD transfer

**Goal**: 可変 Mode 3 とバスのアクセス期間を同期する。

**Depends on**: Phase 6

**Requirements**: [LCD-07]

**Success Criteria**:
1. mooneye `ppu/intr_2_mode0_timing`、`intr_2_mode0_timing_sprites`、`hblank_ly_scx_timing-GS` が終了位置で BC/DE/HL = 0305/080D/1522 を返す。
2. STAT と VRAM/OAM 制限を境界の前後で確認し、Hello World と入力診断の画素照合を維持する。

### Phase 8: Battery and RTC

**Goal**: バッテリーと時計を再起動後も保つ。

**Depends on**: Phase 6

**Requirements**: [SAVE-08]

**Success Criteria**:
1. MBC3 診断と制御時計で停止、ラッチ、日数桁上がり、経過秒を照合する。
2. 別プロセスで各バッテリー形式のマーカーを復元し、破損時に元ファイルが変わらない。

### Phase 9: DMG CPU

**Goal**: CPU の停止、割り込み、起動を DMG に合わせる。

**Depends on**: Phase 6

**Requirements**: [CPU-09]

**Success Criteria**:
1. STOP 診断でキー入力から復帰し、mooneye `interrupts/ie_push`、`boot_regs-dmgABC`、`boot_div-dmgABCmgb` が終了位置で 0305/080D/1522 を返す。
2. blargg `cpu_instrs` と `instr_timing` の合格を維持する。

### Phase 10: Link and devices

**Goal**: 通信端子とカートリッジ周辺機器を分離する。

**Depends on**: Phase 6

**Requirements**: [LINK-10, CART-10]

**Success Criteria**:
1. 未接続で FF、接続時は双方の送信値と IF.3、プリンタ INIT への 81/00 を診断 ROM と照合する。
2. 固定カメラ入力のタイルと振動のオン・オフをバス経由で確認する。

### Phase 11: DMG audio

**Goal**: DMG の 4 チャンネルをホスト音声出力につなぐ。

**Depends on**: Phase 6

**Requirements**: [APU-11]

**Success Criteria**:
1. blargg `dmg_sound/rom_singles` 01〜12 が結果署名 DE B0 61 と終了コード 00 を返す。
2. 独自のテスト信号で左右のミックスと消音、実デバイスへの出力・終了を確認する。

### Phase 12: LCD startup

**Goal**: DMG の LCD 再起動と STAT を修正する。

**Depends on**: Phase 11

**Requirements**: [LCD-12]

**Success Criteria**:
1. `lcdon_timing-GS`、`lcdon_write_timing-GS`、`stat_lyc_onoff`、`vblank_stat_intr-GS` の 4242/4242/4242 を終了位置で 0305/080D/1522 に改善する。
2. PPU 全 12 本、画素照合、メモリアクセス試験を通す。

### Phase 13: DMG games

**Goal**: 実ゲームの動作を確認する。

**Depends on**: Phase 12

**Requirements**: [GAME-13]

**Success Criteria**:
1. 版と操作を記録した利用可能な DMG ゲームで、開始・入力による変化・継続プレイを確認し、再現した不具合は回帰試験にする。

### Phase 14: CGB hardware

**Goal**: CGB で起動しカラー表示と操作を行う。

**Depends on**: Phase 12

**Requirements**: [CGB-14]

**Success Criteria**:
1. 機種判定、VRAM/WRAM、属性と色・優先度、GDMA/HDMA、KEY1 倍速と PPU・タイマーの時間比を試験する。
2. CGB 実ゲームのカラー画面と操作を確認し DMG の試験を維持する。

### Phase 15: Save states

**Goal**: その時点の本体状態から再開する。

**Depends on**: Phase 14

**Requirements**: [STATE-15]

**Success Criteria**:
1. 両機種のゲームを別プロセスで復元し、同一操作後の本体状態と表示を照合する。
2. 破損・非対応版・別 ROM を拒否し現在の状態やバッテリーセーブを破壊しない。

### Phase 16: Input mapping

**Goal**: ゲームパッドとキーボードの割り当てを保存・復元する。

**Depends on**: Phase 11

**Requirements**: [INPUT-16]

**Success Criteria**:
1. 8 ボタン、同時入力、解放、フォーカス喪失、切断と再接続、設定変更・不正設定からの復帰を試験する。

### Phase 17: Desktop launcher

**Goal**: GUI で起動・切替・再開する。

**Depends on**: Phase 15, Phase 16

**Requirements**: [GUI-17]

**Success Criteria**:
1. Mac 上の通常起動でファイル選択、キャンセル、不正入力からの復帰、DMG/CGB の切替、保存・復元・終了を確認し、CLI も維持する。

### Phase 18: Device simulation

**Goal**: 本体と周辺機器をつなぐ処理を実装し、[シミュレーション](../docs/ja/PLAY.md#周辺機器のシミュレーション)で検証する。

**Depends on**: Phase 16

**Requirements**: [DEVICE-18]

**Success Criteria**:
1. 模擬パッドの入力・切断・再接続と振動開始・停止の信号を確認する。
2. 合成画像のカートリッジ経由での表示と、ROM から転送した画像と模擬印刷先の 1 ページの画素一致を確認する。取得・印刷失敗後の復帰を検証する。
3. 実機の振動・撮影・紙出力は未確認と記す。代替対象はこの 3 種のみで、ゲームと Mac 画面の検証は従来どおりとする。
