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
- [バンク制御](../../src/cartridge/mapper.rs) は ROM-only、MBC1、MBC2、MBC3、MBC5、カメラに対応します。ROM の読み出しは範囲を確認し、欠けた部分を `0xFF` とします。1 MiB の MBC1 でバンク 16 にも同じロゴがあれば MBC1M 配線と推定します。MBC2 は外部 RAM のヘッダー設定にかかわらず 512 × 4 bit の内蔵 RAM を使います。[BatterySave](../../src/save.rs) がバッテリー RAM と [MBC3 の時計](../../src/cartridge/rtc.rs)を保存します。時計は STOP 中も含めて基準クロックの 1,048,576 M-cycles で 1 秒進みます。[CGB の速度と機種判定、バッテリーとステートの違い](PLAY.md)も参照してください。停止ビットがなければ、復元時に保存後の経過秒を加算します。ホスト時計が戻っても負の時間は加えません。
- [gameboy.rs](../../src/gameboy.rs) は CPU と Bus を所有します。Boot ROM は実行せず、DMG の起動後を想定したレジスタ値と `PC=0x0100` から開始します。

## 命令と時間

[CPU](../../src/cpu.rs) は転送、[算術・論理演算](../../src/cpu/alu.rs)、分岐、スタック操作と割り込みを処理します。`LD (HL),(HL)` に見える `0x76` は HALT です。CB 命令のオペランド処理を共通化し、BIT だけは書き戻しません。STOP は選択中の P1 入力が低くなるまで本体クロックを止め、待機中は経過時間とカートリッジだけを進めます。無効な命令はフェッチの 1 M-cycle を消費し、PC を命令先頭に戻して `UnsupportedOpcode` を返します。

[Bus](../../src/bus.rs) の CPU 用読み書きと内部待機で 1 M-cycle ずつ進めます。`Step::m_cycles` は経過時間の報告で、呼び出し側が機器を再度進める必要はありません。`GameBoy::bus().read8` による観測では時間が進みません。

## タイマーと割り込み

[Timer](../../src/timer.rs) は 1 M-cycle で内部カウンタを 4 進めます。TAC で選んだ信号の立ち下がりを検出し、DIV リセットや TAC 変更も同じ規則で処理します。TIMA のオーバーフローから 1 M-cycle 後に TMA を転送し、IF の bit 2 を立てます。

`step()` は命令実行のほか、HALT 中の待機（1 M-cycle）または割り込み受理（5 M-cycles）を行います。`IE & IF` の下位 5 bit に要求があれば復帰し、IME が有効なときだけ優先順位の最も高い 1 件を受理します。EI は次の命令の後、DI と RETI は即時に IME を変更します。割り込み先はスタックへの上位バイト書き込み後、下位バイト書き込み前に決めます。上位バイトで IE が変わると割り込み先が 0 になることがあります。DMG ABC の起動後は 14 M-cycles で分周器が `AC00` に達します。

## LCD の進行

[PPU](../../src/ppu.rs) が LCDC、STAT、LY、LYC、VRAM、OAM を所有します。1 M-cycle で 4 dots、1 行は 456 dots です。OAM 検索は 80 dots、転送は最短 172 dots です。SCX の下位 3 bit、Window 開始時の 6 dots、スプライトごとの 6 dots と同一タイルの先頭での最大 5 dots を加算し、残りを HBlank とします。CPU による OAM と STAT のモード読み出しは、転送境界の直前の dot を参照します。CPU は Mode 2・3 で OAM、Mode 3 で VRAM にアクセスできません。LCD を止めると走査位置はリセットされ、メモリは保持されます。

全 154 行のうち 144 行目の開始時に VBlank を要求します。STAT は有効なモード条件と LY=LYC 条件をまとめ、信号が 0 から 1 になるときだけ割り込みを要求します。

## 画面の合成と入力

[背景描画](../../src/ppu/background.rs)は各表示行の Mode 3 終了時に VRAM とレジスタを参照します。SCX / SCY で 256×256 の背景を折り返し、LCDC の bit 3 でマップ、bit 4 でタイル番号の符号を選びます。タイルの 2 枚のビットプレーンから色番号を求め、BGP で明るさに変換します。行の途中のレジスタ変更には未対応です。

VBlank で描画用と公開用のバッファを交換します。`GameBoy::frame()` は公開中の `[[u8; 160]; 144]` を参照し、0 が最も明るく、3 が最も暗い値です。`Step::frame_ready` は割り込みの許可状態と無関係に VBlank への移行を通知します。LCD 停止時は白に戻り、再開後の最初のフレームも白です。

[任意の SDL2 表示](../../src/window.rs)は 4 階調を RGB に変換して最近傍法で 4 倍表示します。LCD 停止中も応答できるよう、VBlank を待たず 17,556 M-cycles ごとにイベントを処理します。実時間の調整は表示側のみで行います。

DMG の Window は走査行の開始時に WY の一致を記録し、WX−7 から背景を置き換えます。実際に描いた行だけ内部の行番号が進みます。[スプライト](../../src/ppu/sprites.rs)は Mode 2 終了時に OAM を参照し、Y 座標が条件を満たす先頭 10 個を選びます。透明な色番号 0 を除き、X が小さい順、同じ X なら OAM 順で決めます。勝ったスプライトを背景の後ろに回すかどうかは、パレット変換前の背景または Window の色番号で判定します。

`GameBoy::set_button` は時計を進めずに [Joypad](../../src/joypad.rs) を更新します。FF00 で選択した行の入力は負論理で、ボタンの押下または行選択の変更により下位 4 bit のいずれかが 1 から 0 に変わると IF.4 を立てます。キー割り当てとフォーカス喪失時の解放は SDL 側の処理です。

## OAM DMA

`FF46` への書き込みで [DMA](../../src/dma.rs) の転送元ページを選択します。準備に 1 M-cycle を使い、その後は CPU と同じ時計で 1 M-cycle に 1 バイトずつ、計 160 バイトを OAM に転送します。転送中の再指定では準備中も旧ページの転送を続けます。

転送中の CPU は OAM にアクセスできず、転送元と同じバスからは転送中の値を読みます。VRAM のバスと、カートリッジ・WRAM のバスは別です。画素の取り出しとの競合は未検証です。

## シリアル

[Serial](../../src/serial.rs) が `SB` / `SC` を所有します。本体の内部クロックは起動時刻を原点に 128 M-cycles ごとに 1 bit 進みます。未接続の入力は 1 です。8 回目に `SC.7` を解除し、`IF.3` をセットします。外部クロック選択時は自動では進みません。

[診断処理](../../src/rom_test.rs)は `Step::serial_start`（開始時の SB）と `Step::serial_bit`（送信線の値）を区別します。転送中に再開始された不完全なバイトは合否に使いません。

[step_linked](../../src/link.rs) は経過時間が短い本体を進め、両端がシフト前の信号を参照します。`Printer::step` は初期化・画像データ（RLE を含む）・印刷・状態応答を処理し、`take_page` でグレースケール画像を渡します。物理出力は [SDL 側](../../src/window/devices.rs) で明示指定した場合に限ります。通信端子とは別に、`Cartridge::set_camera_frame` でセンサー処理後の輝度 128×112 画素を渡し、`Cartridge::rumble_on` で MBC5 の振動信号を取得できます。

## 音声と精度の限界

[APU](../../src/apu.rs) のフレームシーケンサは DIV リセットを含む内部カウンタ bit 12 の立ち下がりで進みます。矩形波 2 系統・波形・ノイズを 48 kHz ステレオに合成します。`GameBoy::drain_audio` でバッファから PCM を取り出し、[SDL 側](../../src/audio.rs)だけが実際の音声デバイスを操作します。

OAM は 1 行に 1 回参照します。走査中の書き込み、WX の特殊位置、LCD 再開直後の時間、通信端子への同時書き込み、音声のアナログ特性は厳密には再現しません。[設計比較](../dmg_core_design.md)と[テスト範囲](TESTING.md)を参照してください。
