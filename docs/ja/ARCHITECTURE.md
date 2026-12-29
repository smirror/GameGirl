# アーキテクチャ

[日本語ガイド](README.md) · [テストと検証結果](TESTING.md) · [English](../ARCHITECTURE.md)

## 入口と責務

[CLI](../../src/main.rs) が起動モードを選び、[ライブラリ](../../src/lib.rs) が本体を再現します。CPU やデバイスはファイルパス、実時間の待機、テスト ROM ごとの合格条件を扱いません。

| 入口 | 処理 |
| --- | --- |
| ROM パスのみ | [ヘッダー](../../src/cartridge.rs)を解析して表示し、カートリッジを構築できるか確認。CPU は実行しない。 |
| `--test-rom` | [診断処理](../../src/rom_test.rs)が `GameBoy::step()` の送信ビットと経過時間を判定。 |
| `--window` / `--gui` | [SDL2 フロントエンド](../../src/window.rs)が入力、描画、音声、保存を担当。`--gui` では[一覧](../../src/window/browser.rs)を開いている間はゲームを停止。 |

[GameBoy](../../src/gameboy.rs) は CPU と Bus を所有します。ブート ROM は実行せず `PC=0x0100` から開始します。`new` はヘッダーで DMG / CGB を選び、`new_dmg` / `new_cgb` では明示指定できます。WRAM は毎回同じ非一様な初期値です。全ゼロでは Patrick の乱数列が止まりますが、個々の実機の電源投入時の値を再現するものではありません。

## 命令と時間

[CPU](../../src/cpu.rs) の読み・書き・内部待機で [Bus](../../src/bus.rs) が時計を進めます。**`Step::m_cycles` はすでに進んだ時間です。呼び出し側で加算し直しません。** `bus().read8()` による観測は時間を進めません。

| 時計 | 用途 |
| --- | --- |
| `m_cycles()` | CPU の M-cycle 数。1 周期につき [Timer](../../src/timer.rs) の分周器が 4 進む。 |
| `base_m_cycles()` | 通常速換算の経過時間。毎秒 1,048,576 周期。CGB 倍速時は CPU の 2 周期に 1 回進み、LCD・音声・RTC の速度を保つ。 |

- [CGB](../../src/cgb.rs) の KEY1 を準備して STOP すると、切替前の 2,050 M-cycles で待ち時間を近似します。通常の STOP では選択中の P1 入力が低くなるまで本体を止め、経過時間とカートリッジだけを進めます。
- HALT 中は 1 M-cycle ずつ待機します。`IE & IF` の下位 5 bit に要求があれば復帰し、IME が有効なら最優先の 1 件を 5 M-cycles で受理します。割り込み先はスタックへの上位・下位バイト書き込みの間に決まり、IE の変更で 0 になる場合があります。EI は次の命令の後、DI と RETI は即時に反映します。
- TIMA は TAC が選んだ信号の立ち下がりで進みます。DIV リセットや TAC 変更も同じ規則です。オーバーフローの 1 M-cycle 後に TMA を転送して IF.2 を立てます。DMG ABC 起動後、分周器は 14 M-cycles で `AC00` に達します。
- `0x76` は `LD (HL),(HL)` ではなく HALT です。CB 命令のうち BIT は書き戻しません。無効な命令はフェッチの 1 M-cycle を消費し、PC を命令先頭に戻して `UnsupportedOpcode` を返します。

## カートリッジと保存

[マッパー](../../src/cartridge/mapper.rs) は ROM バンク、外部 RAM、付属機器を管理します。ROM の欠損部分は `0xFF` です。1 MiB の MBC1 でバンク 16 にも同じロゴがあれば MBC1M 配線と推定します。MBC2 はヘッダーの指定にかかわらず 512×4 bit の内蔵 RAM を使います。

[BatterySave](../../src/save.rs) は RAM と [MBC3 の時計](../../src/cartridge/rtc.rs)を保存します。時計は STOP 中も進み、停止ビットがなければ読込時に保存後の経過秒を加えます。ホスト時計が戻っても負の時間は加えません。[ステート](../../src/state.rs)は別の本体に復元して検証し、成功した場合だけ現在の本体と交換します。ホストとのファイル入出力は[セッション](../../src/window/session.rs)が管理します。[保存時の注意点](CONFIGURATION.md#保存ファイル)

## LCD と DMA

[PPU](../../src/ppu.rs) は基準クロックの 1 M-cycle に 4 dots 進みます。通常の表示行は 456 dots で、OAM 検索 80、転送は最短 172、残りが HBlank です。転送時間には SCX の下位 3 bit、Window 開始時の 6 dots、スプライトごとの 6 dots と同一タイルの先頭で最大 5 dots を加えます。CPU は Mode 2・3 で OAM、Mode 3 で VRAM にアクセスできません。

- 全 154 行のうち LY=144 で VBlank に入り、割り込み許可とは独立に `Step::frame_ready` が立ちます。STAT は有効なモード条件と LY=LYC の論理和の立ち上がりで要求します。DMG では VBlank 入口で OAM 条件も一瞬有効になります。
- LCD 停止で走査位置はリセットされ、VRAM・OAM は残ります。再開時は最初の OAM 検索を省き、最初の行を 4 dots 短縮します。再開後の最初のフレームは白です。
- [OAM DMA](../../src/dma.rs) は FF46 で開始し、準備 1 M-cycle の後、CPU の 1 M-cycle に 1 バイトずつ計 160 バイトを転送します。再指定の準備中は旧転送が続きます。転送元と同じバスの読み出しは転送中の値を返します。VRAM とカートリッジ・WRAM は別バスです。
- CGB は VRAM 2 バンク、WRAM 8 バンクです。GDMA は連続で、HDMA は HBlank に合わせて 16 バイト単位で転送します。1 ブロックは速度にかかわらず基準 8 M-cycles です。

## 画面の合成と入力

[背景](../../src/ppu/background.rs)は Mode 3 終了時に走査行ごとに描画します。SCX / SCY で 256×256 の背景を折り返し、Window は WY の一致を記録して WX−7 から描きます。実際に描いた行だけ Window の内部行番号が進みます。

[スプライト](../../src/ppu/sprites.rs)は OAM 検索終了時に Y 条件を満たす先頭 10 個を選びます。DMG は X が小さい順、同じ X なら OAM 順です。CGB は OPRI で優先順を選び、タイル属性でバンク・反転・パレット・背景優先を指定します。透明色 0 と背景の優先順位はパレット変換前に判定します。

`frame()` は 160×144 の 4 階調（0 が白、3 が黒）、CGB の `color_frame()` は 15 bit カラーです。VBlank で公開バッファを切り替えます。SDL は 4 倍の最近傍表示で、LCD 停止中も基準 17,556 M-cycles ごとにイベントを処理します。

`set_button()` は時計を進めず [Joypad](../../src/joypad.rs) を更新します。FF00 の選択行は負論理で、押下や行選択により入力線が 1 から 0 になると IF.4 が立ちます。[割り当てとフォーカス喪失時の解放](../../src/window/input.rs)は SDL 側の処理です。

## シリアルと周辺機器

[Serial](../../src/serial.rs) の内部クロックは CPU の 128 M-cycles ごとに 1 bit シフトします。未接続の入力は 1 です。8 回目に SC.7 を解除して IF.3 を立てます。外部クロックでは相手からの供給が必要です。`Step::serial_start` は要求時の SB であり、送信完了ではありません。

[step_linked](../../src/link.rs) は 2 台でシフト直前の信号を共有します。[Printer](../../src/link/printer.rs) は初期化・画像データ（RLE を含む）・印刷・状態応答を処理し、`take_page()` がグレースケール画像を返します。カメラの `Cartridge::set_camera_frame()` は 128×112 の輝度を受け取り、`rumble_on()` は MBC5 の振動信号を返します。[撮影と印刷](../../src/window/devices.rs)は明示指定した場合だけ実行します。

### 通信のタイミング

- `step_linked` は基準 M-cycle の半周期単位で進行を比較し、遅い方の本体を進めます。シフト時刻は内部クロック側が決めます。CPU の倍速とは別の CGB 高速シリアル指定（SC.1）は未対応です。
- 通信中の GDMA は 16 バイトごとに `step()` から戻り、CPU を停止したまま次のブロックを処理します。これにより `Step::serial_bit` で 1 bit ずつ観測できます。転送途中のステートは旧版では復元できません。[回帰試験](TESTING.md#通信の回帰試験)

## 音声と精度の限界

[APU](../../src/apu.rs) は分周器の bit 12（倍速時は bit 13）の立ち下がりでフレームシーケンサを進め、矩形波 2 系統・波形・ノイズを 48 kHz ステレオに合成します。`drain_audio()` で PCM を取り出し、[SDL 側](../../src/audio.rs)だけが音声デバイスを操作します。

走査途中のレジスタ・OAM 書き込み、WX の特殊位置、画素取得と DMA の競合、通信端子への同時書き込み、音声のアナログ特性は厳密には再現しません。[設計比較](../dmg_core_design.md)・[検証範囲](TESTING.md)
