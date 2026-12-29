# アーキテクチャ

GameGirl は Rust のライブラリと CLI に分かれます。コアはファイルを開いたり、標準出力に書いたり、特定の ROM の合否を判定したりしません。

## データフロー

```text
CLI ── ヘッダー表示 ──► CartridgeHeader / Cartridge
 ├── --window ────────► GameBoy::frame() ──► SDL2
 └── --test-rom ──────► GameBoy { Cpu, Bus }
         ▲                  │    ├── Cartridge
         │                  │    ├── RAM / I/O / IE / IF
         │                  │    ├── Timer / PPU / OAM DMA
       判定 ◄── Step ────────┘    └── Serial
```

- [main.rs](../../src/main.rs) は拡張子と引数を検査します。通常はヘッダーを表示し、未対応の種別でも種別コードを確認できます。`--test-rom` では `load_cartridge_file` で読み込んだ `Cartridge` を `GameBoy::new` に渡します。
- [cartridge.rs](../../src/cartridge.rs) はバイト列とヘッダーを所有します。短い入力や未対応形式は `CartridgeError` です。
- [バンク制御](../../src/cartridge/mapper.rs) は ROM-only、MBC1、MBC2、振動なしの MBC5 に対応します。ROM の読み出しは範囲を確認し、欠けた部分を `0xFF` とします。1 MiB の MBC1 でバンク 16 にも同じロゴがあれば MBC1M 配線と推定します。MBC2 は外部 RAM のヘッダー設定にかかわらず 512 × 4 bit の内蔵 RAM を使います。RAM の永続化と RTC は未対応です。
- [gameboy.rs](../../src/gameboy.rs) は CPU と Bus を所有します。Boot ROM は実行せず、DMG の起動後を想定したレジスタ値と `PC=0x0100` から開始します。

## 命令と時間

[CPU](../../src/cpu.rs) は転送、[算術・論理演算](../../src/cpu/alu.rs)、分岐、スタック操作と割り込みを処理します。`LD (HL),(HL)` に見える `0x76` は HALT です。CB 命令のオペランド処理を共通化し、BIT だけは書き戻しません。STOP と無効な命令はフェッチの 1 M-cycle を消費し、PC を命令先頭に戻して `UnsupportedOpcode` を返します。

[Bus](../../src/bus.rs) の CPU 用読み書きと内部待機で 1 M-cycle ずつ進めます。`Step::m_cycles` は経過時間の報告で、呼び出し側が機器を再度進める必要はありません。`GameBoy::bus().read8` による観測では時間が進みません。

## タイマーと割り込み

[Timer](../../src/timer.rs) は 1 M-cycle で内部カウンタを 4 進めます。TAC で選んだ信号の立ち下がりを検出し、DIV リセットや TAC 変更も同じ規則で処理します。TIMA のオーバーフローから 1 M-cycle 後に TMA を転送し、IF の bit 2 を立てます。

`step()` は命令実行のほか、HALT 中の待機（1 M-cycle）または割り込み受理（5 M-cycles）を行います。`IE & IF` の下位 5 bit に要求があれば復帰し、IME が有効なときだけ優先順位の最も高い 1 件を受理します。EI は次の命令の後、DI と RETI は即時に IME を変更します。

## LCD の進行

[PPU](../../src/ppu.rs) が LCDC、STAT、LY、LYC、VRAM、OAM を所有します。1 M-cycle で 4 dots、1 行は 456 dots です。表示期間は OAM 検索を 80 dots、転送を 172 dots 固定とし、残りを HBlank とします。CPU は Mode 2・3 で OAM、Mode 3 で VRAM にアクセスできません。LCD を止めると走査位置はリセットされ、メモリは保持されます。

全 154 行のうち 144 行目の開始時に VBlank を要求します。STAT は有効なモード条件と LY=LYC 条件をまとめ、信号が 0 から 1 になるときだけ割り込みを要求します。

## 背景描画と表示

[背景描画](../../src/ppu/background.rs)は各表示行の Mode 3 終了時に VRAM とレジスタを参照します。SCX / SCY で 256×256 の背景を折り返し、LCDC の bit 3 でマップ、bit 4 でタイル番号の符号を選びます。タイルの 2 枚のビットプレーンから色番号を求め、BGP で明るさに変換します。行の途中のレジスタ変更には未対応です。

VBlank で描画用と公開用のバッファを交換します。`GameBoy::frame()` は公開中の `[[u8; 160]; 144]` を参照し、0 が最も明るく、3 が最も暗い値です。`Step::frame_ready` は割り込みの許可状態と無関係に VBlank への移行を通知します。LCD 停止時は白に戻り、再開後の最初のフレームも白です。

[任意の SDL2 表示](../../src/window.rs)は 4 階調を RGB に変換して最近傍法で 4 倍表示します。LCD 停止中も応答できるよう、VBlank を待たず 17,556 M-cycles ごとにイベントを処理します。実時間の調整は表示側のみで行います。

## OAM DMA

`FF46` への書き込みで [DMA](../../src/dma.rs) の転送元ページを選択します。準備に 1 M-cycle を使い、その後は CPU と同じ時計で 1 M-cycle に 1 バイトずつ、計 160 バイトを OAM に転送します。転送中の再指定では準備中も旧ページの転送を続けます。

転送中の CPU は OAM にアクセスできず、転送元と同じバスからは転送中の値を読みます。VRAM のバスと、カートリッジ・WRAM のバスは別です。画素の取り出しとの競合は未検証です。

## シリアル

[Serial](../../src/serial.rs) が `SB` / `SC` を所有します。本体の内部クロックは起動時刻を原点に 128 M-cycles ごとに 1 bit 進みます。未接続の入力は 1 です。8 回目に `SC.7` を解除し、`IF.3` をセットします。外部クロック選択時は自動では進みません。

[診断処理](../../src/rom_test.rs)は `Step::serial_start`（開始時の SB）と `Step::serial_bit`（送信線の値）を区別します。転送中に再開始された不完全なバイトは合否に使いません。

起動直後のクロック位相、LCD 再開直後の特殊な走査時間、転送時間の変動、ゲームボーイの Window レイヤー、スプライト、2 台の同期は未実装です。[設計比較](../dmg_core_design.md)と[テスト範囲](TESTING.md)を参照してください。
