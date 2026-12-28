# アーキテクチャ

GameGirl は Rust のライブラリと CLI に分かれます。コアはファイルを開いたり、標準出力に書いたり、特定の ROM の合否を判定したりしません。

## データフロー

```text
CLI ── ヘッダー表示 ──► CartridgeHeader / Cartridge
 └── --test-rom ──────► GameBoy { Cpu, Bus }
         ▲                  │    ├── Cartridge
         │                  │    ├── RAM / I/O / IE
       判定 ◄── Step ────────┘    └── Serial
```

- [main.rs](../../src/main.rs) は拡張子と引数を検査します。通常はヘッダーを表示し、未対応の種別でも種別コードを確認できます。`--test-rom` では `load_cartridge_file` で読み込んだ `Cartridge` を `GameBoy::new` に渡します。
- [cartridge.rs](../../src/cartridge.rs) はバイト列とヘッダーを所有し、ROM-only の固定領域を扱います。短い入力や未対応形式は `CartridgeError` です。
- [gameboy.rs](../../src/gameboy.rs) は CPU と Bus を所有します。DMG の Boot ROM 実行後を想定し、`PC=0x0100` から `step()` で 1 命令ずつ進めます。

## 命令と時間

[CPU](../../src/cpu.rs) は NOP、8 ビット転送、16 ビット即値ロード、LDH、即値 CP、絶対 JP の一部を実行します。`LD (HL),(HL)` に見える `0x76` は HALT なので転送として扱いません。未実装の命令はフェッチの 1 M-cycle を消費し、PC を命令先頭に戻して `UnsupportedOpcode` を返します。

[Bus](../../src/bus.rs) の CPU 用読み書きと内部待機で 1 M-cycle ずつ進めます。`Step::m_cycles` は経過時間の報告で、呼び出し側が機器を再度進める必要はありません。`GameBoy::bus().read8` による観測では時間が進みません。

## シリアル

[Serial](../../src/serial.rs) が `SB` / `SC` を所有します。本体の内部クロックは起動時刻を原点に 128 M-cycles ごとに 1 bit 進みます。未接続の入力は 1 です。8 回目に `SC.7` を解除し、`IF.3` をセットします。外部クロック選択時は自動では進みません。

[診断処理](../../src/rom_test.rs)は `Step::serial_start`（開始時の SB）と `Step::serial_bit`（送信線の値）を区別します。転送中に再開始された不完全なバイトは合否に使いません。

起動直後のクロック位相、CPU の割り込み受理、タイマー、PPU、2 台の同期は未実装です。[設計比較](../dmg_core_design.md)と[テスト範囲](TESTING.md)を参照してください。
