# DMG コア設計の比較：命令の規則性と周辺機器の接続口

[日本語ガイド](README.md) · [English](../dmg_core_design.md)

CPU 実装前の設計調査。下記の 384 枠の比較と通信模型は、[現在の実装](ARCHITECTURE.md)の互換性試験とは別物。[本体の検証範囲](TESTING.md)も参照。

**簡単さの基準は、同じ規則を何か所に書くか、新しい機器のために既存のどこを変更するか。** 命令ごとの時間表と機器ごとの CPU 分岐を増やさず、例外は明示する。他のエミュレータとの総行数や実行速度の比較ではない。

### 最初の実装で増やす境界

```text
GameBoy { cpu, bus }                  1 台分の状態
  Cpu ── read / write / idle ──► Bus   CPU が時間を進める入口
                                ├── Cartridge ── ROM・RAM・機器固有のレジスタ
                                └── Serial    ── 送信線・受信線・クロック
```

[Bus](../../src/bus.rs) を使い、別の `System` やプラグイン管理層は足さない。`FF01/FF02` は汎用 I/O 配列から [Serial](../../src/serial.rs) に移し、二重に保持しない。将来の `A000–BFFF` は一度だけ `Cartridge` に振り分ける。通信ケーブルは 2 台を外側からつなぎ、各本体に相手への参照を持たせない。

## 1. CPU：規則的な命令だけまとめ、時間はアクセスから数える

| 比較した実装（リンクは調査版） | 観察したこと | GameGirl での判断 |
| --- | --- | --- |
| [rubyboy: CPU](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/cpu.rb#L116-L243)・[CB](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/cpu.rb#L300-L555)・[実行ループ](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/emulator.rb#L52-L56) | 下表の 384 枠には個別に `cycles:` がある。命令が返した時間で周辺機器を進める。 | 命令単位では読みやすいが、命令途中の I/O 時刻が必要になる。時間の二重管理は避ける。 |
| [tgbr: 命令表](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L103-L121)・[LD の共通化](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L467-L479)・[読書き](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L876-L891) | マクロで転送処理を共有。読書き後に `tick`。`LD SP,HL` には別途内部待機がある。 | オペランドの読み書きを共有。ただしアクセス回数だけで全命令を説明しようとしない。 |
| [mooneye-gb: Hardware](https://github.com/Gekkio/mooneye-gb/blob/3856dcbca82a7d32bd438cc92fd9693f868e2e23/core/src/hardware.rs#L484-L531)・[デバッグ用命令](https://github.com/Gekkio/mooneye-gb/blob/3856dcbca82a7d32bd438cc92fd9693f868e2e23/core/src/cpu/execute.rs#L36-L45) | 読書き前に時刻を進め、バスを使わないサイクルも持つ。`LD B,B` は外から観測できる。 | CPU の時間操作を `read / write / idle` に絞る。`LD B,B` 自体は通常命令とし、合否はテスト側で判定する。 |

### 命令表との照合

[Pan Docs のビット配置](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/CPU_Instruction_Set.md#L94-L116)から `x = op >> 6`、`y = (op >> 3) & 7`、`z = op & 7` に分解する。`r8` の順序は `B C D E H L (HL) A`。CB 付きでは 2 バイト目を分解する。

| 対象 | 判定方法 | 内訳（フェッチ込み） |
| --- | --- | --- |
| `40–7F` | `LD r8[y],r8[z]`。両方が `(HL)` の `76` だけ HALT | レジスタ間 49 × 1M、メモリ転送 14 × 2M、HALT 命令 1 × 1M（停止期間は別） |
| `80–BF` | `y` が演算、`z` が入力 | レジスタ 56 × 1M、メモリ 8 × 2M |
| [CB 全域](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/CPU_Instruction_Set.md#L175-L192) | `x` で回転・シフト、BIT、RES、SET を選ぶ。`BIT (HL)` は書き戻さない | レジスタ 224 × 2M、メモリ読取 8 × 3M、読取＋書戻し 24 × 4M |

[gbdev/Opcodes.json](https://github.com/gbdev/gb-opcodes/blob/376f61c86fdac2048f7ce5fe838ae756b306017e/Opcodes.json) と命令名、オペランドと間接参照、命令長、T-cycle 数が **384/384 一致**。この範囲では命令ごとの時間定数は不要だった。演算結果・フラグ・実際のアクセス順・残りの通常命令は未検証。分岐や割り込みは個別に記述する。

**時間の所有者は一つ。** CPU がバスを使う 1 回と内部待機 1 回をそれぞれ 1 M-cycle とする。例えば `46`（`LD B,(HL)`）は命令取得とメモリ読取で 2M。`CB 46`（`BIT 0,(HL)`）は命令取得が 2 回になり 3M。`step` の戻り値は経過時間の報告だけに使う。デバッガによる観測は時計を進めない。読書きと機器更新の前後関係は命令表の総時間からは決まらないため、境界時刻のテストで決める。

## 2. 通信：機器の種類とクロックの供給元を分ける

| 比較対象 | 観察したこと | GameGirl での判断 |
| --- | --- | --- |
| [SameBoy: シフト](https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/Core/timing.c#L238-L281)・[プリンタ](https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/Core/printer.c#L188-L221) | 本体がビット転送と割り込みを扱い、プリンタ側で 8 ビットをまとめてコマンドを処理する。 | 本体はビット単位、周辺機器のプロトコルは必要に応じてバイト単位にする。 |
| [PyBoy: SerialSharedMemory](https://github.com/Baekalfen/PyBoy/blob/42f1bb423d5cea35f8afdcd5a890a8c57d1c6472/pyboy/core/serial.py#L151-L207) | ビット単位と一括転送の経路を切り替えられる。 | 最初は 1 経路だけ。転送途中の `SB` が読めることを優先する。 |
| [Gambatte の libretro 版](https://github.com/libretro/gambatte-libretro/blob/5ab5012179b54dd2f8c142f324d3e714c98cecac/libgambatte/libretro/link_serial.cpp#L468-L500)・[BGB 公開通信仕様](https://bgb.bircd.org/bgblink.html) | 前者は時刻を付けた `LS_CLOCK`、後者はタイムスタンプと `sync1/2/3` で相手と同期する。BGB は外部仕様のみ確認。 | 2 台の同期や通信経路の都合を CPU・シリアルレジスタに入れない。まず同一プロセス内で検証する。 |

### 最小の接続規則

1. **本体**の `Serial` は `SB`、`SC`、転送進捗を持つ。`SC.7` が開始、`SC.0` がクロック選択。DMG の内部クロックは 8192 Hz（通常 512 T ごとに 1 bit）。外部選択なら外からのクロックなしには完了しない。
2. **接続側**はシフト時点で両端の送信ビットを先に読み、相手のビットをそれぞれ取り込ませる。最初の API は副作用のない `out_bit()` と、選択したクロックでだけ呼ぶ `shift_in(bit)` で足りる。未接続の入力は 1。2 台の場合は片方だけが命令末尾まで先行しないよう、同じ転送時刻で同期する。
3. **完了**は 8 回目のシフト。`SC.7` を下げ、`IF` の bit 3 を要求する。**記録器**は送信線を観測するだけで、受信値は決めない。転送後の `SB` は受信値なので、送信ログとして読んではいけない。

[通信仕様](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Serial_Data_Transfer_%28Link_Cable%29.md#L12-L95)と [mooneye の起動時クロック試験](https://github.com/Gekkio/mooneye-test-suite/blob/31510e12eea6286d36eea060a6adde755e1067aa/acceptance/serial/boot_sclk_align-dmgABCmgb.s#L21-L30)より、**開始から常に 4096 T 後に完了**とは仮定しない。最初のエッジは時計の位相に依存する。起動後状態から始める GameGirl では初期位相の検証が別途必要。

### 独立した Rust 模型での反証実験

| 実験 | 結果 |
| --- | --- |
| 2 台で全 `256²` バイト対を交換し、各ビットの途中値と完了通知を確認 | 同時に出力を読んだ場合は 65,536 組すべて一致。片方をシフトしてからその出力を読むように変えると **65,280 組が誤り**。 |
| 内部クロックで `A5` を未接続のまま送信 | 最初のシフト後は `SB=4B`、終了時は `FF`。観測した送信値は `A5`。 |
| 外部クロック選択で 70,224 T 待機 | 自動完了せず、外から 7 回与えても未完了、8 回目で完了。 |
| 512 T の倍数でシフトする仮想時計で開始時刻を変える | `t=1` と `t=511` で開始した転送はどちらも `t=4096` で完了。実機の位相を測った値ではない。 |
| [プリンタ INIT](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Gameboy_Printer.md#L15-L51) の応答だけを模した相手と接続 | `88 33 01 00 00 00 01 00 00 00` の最後の 2 バイトで `81 00` を受信。確認したのは応答を返す位置であり、実機接続・印刷・エラー処理ではない。 |

<details>
<summary>再検証：命令表の照合と、シフト順を変えた対照実験</summary>

Python 3 と curl で実行する。固定版の命令表だけを取得し、ファイルは残さない。後半は Rust 模型のうち両端の更新順を検証する部分を独立に書き直したもの。

```sh
python3 - <<'PY'
import json, subprocess
url = 'https://raw.githubusercontent.com/gbdev/gb-opcodes/376f61c86fdac2048f7ce5fe838ae756b306017e/Opcodes.json'
table = json.loads(subprocess.run(['curl', '-fsSL', '--max-time', '30', url], check=True, capture_output=True).stdout)
r = 'B C D E H L (HL) A'.split()
alu = 'ADD ADC SUB SBC AND XOR OR CP'.split()
rot = 'RLC RRC RL RR SLA SRA SWAP SRL'.split()

def decode(op, cb):
    x, y, z = op >> 6, (op >> 3) & 7, op & 7
    if cb:
        name = ['', 'BIT', 'RES', 'SET'][x] if x else rot[y]
        args = ([str(y)] if x else []) + [r[z]]
        return name, args, 2 + (z == 6) + (z == 6 and x != 1)
    if x == 2:
        return alu[y], ['A', r[z]], 1 + (z == 6)
    if y == z == 6:
        return 'HALT', [], 1
    return 'LD', [r[y], r[z]], 1 + (y == 6) + (z == 6)

checked = 0
for cb, codes in [(False, range(0x40, 0xc0)), (True, range(256))]:
    for op in codes:
        row = table['cbprefixed' if cb else 'unprefixed'][f'0x{op:02X}']
        args = [p['name'] if p['immediate'] else '(' + p['name'] + ')' for p in row['operands']]
        name, operands, m = decode(op, cb)
        assert (name, operands, 1 + cb, [4*m]) == (row['mnemonic'], args, row['bytes'], row['cycles']), (cb, op)
        checked += 1

def exchange(a, b, sequential):
    for _ in range(8):
        old_a = a
        a = ((a << 1) & 255) | (b >> 7)
        b = ((b << 1) & 255) | ((a if sequential else old_a) >> 7)
    return a, b

errors = [sum(exchange(a, b, seq) != (b, a) for a in range(256) for b in range(256)) for seq in (False, True)]
print(checked, errors)  # 384 [0, 65280]
assert checked == 384 and errors == [0, 65280]
PY
```

</details>

## 3. 機器が増えたときに変える場所

| 機器 | 変更する場所 | 境界を試す条件 |
| --- | --- | --- |
| 通信ケーブル・プリンタ | 端子間の接続、プリンタのパケット処理 | CPU や Bus に相手の機種名を追加せず、同じ本体で相手だけ交換する。 |
| [4 人用アダプタ](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Four_Player_Adapter.md#L15-L46)・[バーコードボーイ](https://github.com/shonumi/gbe-plus/blob/4db249feade51e827d9690b28106b1273f2feebe/src/docs/technical/Barcode_Boy.txt#L44-L50) | 外部クロックを発生できる接続側 | 前者はアダプタがクロック源。後者は検出後に本体が外部待ちに切り替わる。本体からだけ呼ぶ `exchange_bit()` では進められない。 |
| [カメラ](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Gameboy_Camera.md#L39-L55)・[MBC3 時計](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/MBC3.md#L21-L34)・[HuC1 赤外線](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/HuC1.md#L9-L23) | Cartridge のバンクとレジスタ | `A000–BFFF` の意味をカートリッジが決める。画像・時刻などのホスト入力をテストでは固定する。 |
| [振動付き MBC5](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/MBC5.md#L42-L57) | バンク選択の書き込みと振動出力 | 振動版だけ RAM バンク選択の bit 3 をモーターに使う。 |
| [スーパーゲームボーイ](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/SGB_Command_Packet.md#L1-L9)・[モバイルアダプタ GB](https://github.com/shonumi/gbe-plus/blob/4db249feade51e827d9690b28106b1273f2feebe/src/docs/technical/Mobile_Adapter_GB.txt#L74) | 前者は JOYP と専用ホスト、後者は高速シリアルと通信サービス | DMG の標準シリアルだけでは完結しない。初期の対象外。 |

**次の判断点**：[Phase 2](../../.planning/ROADMAP.md#phase-2-serial-rom) の `SC=81` 書き込み観測はテスト用の開始信号であり、転送成功の証拠ではない。[blargg の出力ルーチン](../../roms/blargg-gb-tests/cpu_instrs/source/common/build_rom.s#L62-L68)も開始後に `delay 2304` を置く。[自作 ROM](../../src/rom_test.rs) は `SC.7` の解除を待ち、未接続で実行できる。次に 2 台の同期、プリンタ INIT の順に試す。汎用 `Attachment` 階層は作らず、二つ目の実装で重複した箇所だけを共通化する。
