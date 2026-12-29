# テストと検証結果

[日本語ガイド](README.md) · [開発手順と CI](DEVELOPMENT.md) · [English](../TESTING.md)

`cargo test --locked` は SDL2 不要、`cargo test --locked --all-features` は SDL2 を使うテストも実行します。どちらも実ゲームの持ち込みや実機は不要です。**ヘッダーを読めたこと、ROM が合格を通知したこと、実画面で操作できたことは別の結果です。**

## シリアル診断

```sh
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo run -- --test-rom roms/serial/timer_irq.gb 6000
cargo test --test serial_rom
```

[診断処理](../../src/rom_test.rs)は送信開始時の SB ではなく、送信線から復元した先頭 5 バイトが `PASS\n` のときだけ成功します。`FAIL\n`、想定外の信号、未対応命令、時間切れは PC と経過 M-cycle 数を表示して失敗します。上限は `step()` ごとに判定し、上限をまたいだ完了も失敗です。

同梱の `pass.gb` は生成元と全バイトを照合します。`timer_irq.gb` は HALT から復帰し、タイマー割り込み処理後に RETI で戻って WRAM の値を検査します。タイマー停止なら時間切れ、値だけを変えれば `FAIL\n` になることも試します。

## DMG の互換性と周辺機器

| 対象 | コマンド | 判定 |
| --- | --- | --- |
| CPU | `cargo test --release blargg` | `cpu_instrs` 統合版（11 項目）と `instr_timing` のシリアル出力を最後まで比較。 |
| 起動・割り込み | `cargo test --test cpu_dmg --test lcd_rom` | STOP 復帰、起動レジスタ、DIV 位相、割り込み取消、タイマー、DMA、バス時刻、バンク制御。 |
| LCD | `cargo test --test lcd_rom mooneye_ppu` | 起動時の読み書き、LYC・STAT、SCX、OBJ、OAM を含む **12 本**。`cargo test --lib ppu::` でドット境界も検査。 |
| 入力 | `cargo test --test joypad_rom` | [診断 ROM](../../roms/joypad/joypad.asm) の全画面を押下前後で比較。各ボタンの 8×8 画素だけが反転し、解放で元に戻る。右と A は同じ入力線を共有。 |
| バッテリー | `cargo test --test save` | 8 種の基板で別プロセスの保存・復元、時計、破損、別 ROM、競合を検査。 |
| 通信 | `cargo test --test link` | 2 台のデータ交換と IF.3、未接続時の入力、プリンタの初期化・圧縮データ・パレット・不正パケット後の復帰。 |
| OAM 破損・音源 | `cargo test --lib ppu::oam::` と `cargo test --lib apu::` | 行の破損規則、電源・波形 RAM・再トリガーの機種差。[診断 ROM 32 本と対照試験](#oam-破損と音源の診断)。 |

[mooneye の対象一覧](../../tests/lcd_rom.rs)は各 ROM の `.sym` にある `quit@serial_dump` で `LD B,B` を実行したときに BC・DE・HL を検査します。`0305 080D 1522` は合格、`4242 4242 4242` は失敗です。`bits/reg_f` は入力を変えた対照例でも失敗を確認します。バンク制御の全値試験では上限を 7,000,000 M-cycles に延ばします。

### OAM 破損と音源の診断

```sh
cargo test --locked --release --lib gameboy::oam_bug -- --nocapture
cargo test --locked --release --test dmg_sound --test cgb_sound -- --nocapture
```

[共通の判定](../../tests/common/blargg.rs)は 1 本につき 32,000,000 M-cycles 以内にカートリッジ RAM の署名 `DE B0 61`、実行中 `80` から正常終了 `00` への遷移、`Passed` の行をすべて要求します。`oam_bug` のヘッダーは `0x80` ですが、初代の現象を調べるため `new_dmg` を指定します。

| 個別診断 | 修正前（`cb6c81f`） | 修正後（無介入） | 自動試験 |
| --- | --- | --- | --- |
| [DMG の OAM 破損](../../tests/common/oam_bug.rs) | 3/8（2・4・5・7・8 が失敗） | 7/8 | 8/8（7 番のみログ回収あり） |
| [CGB 音源](../../tests/cgb_sound.rs) | 7/12（08〜12 が失敗） | 12/12 | 12/12 |
| [DMG 音源](../../tests/dmg_sound.rs) | 12/12 | 12/12 | 12/12 |

**個別版は無介入で 31/32 本、自動試験の基準では 32/32 本が合格します。** 最初のコマンドで次の 2 試験を実行し、両方が上記の共通判定と以下の条件を満たした場合に限り OAM の 7 番を合格に数えます。

- 個別版 `7-timing_effect.gb` だけで、テスト側がログを 7,936 バイト回収し、出力カーソルの上位バイト `D884` だけを戻します。ROM、CRC 計算、CPU レジスタ、判定領域は変更しません。
- 別途、統合版 `oam_bug.gb` を無介入で実行し、`01:ok` から `08:ok` までの全項目を確認します。7 番の CRC 照合時には、HRAM の計算値と ROM 内の `LD BC`・`LD DE` 命令のオペランドから復元した期待値を自動比較します。期待値はテストに埋め込みません。

[7 番](../../roms/blargg-gb-tests/oam_bug/source/7-timing_effect.s) は 10,525 バイトを出力します。[出力ルーチン](../../roms/blargg-gb-tests/oam_bug/source/common/shell.s)は `A004` から文字列を追記しますが、`BFFF` までの領域は 8,188 バイトです。無介入では 13,576,609 M-cycles 時点で終端の 0 が実行コードの先頭 `C000` を上書きします。13,699,990 M-cycles で初めて上書き後の命令（`C052` で `F5` の代わりに `2D`）を実行し、CRC 照合まで到達しません。

対照試験として、統合版 `oam_bug.gb` と個別版の実行をメモリに書き込まずに追跡しました。両方とも反復処理を含む `C000`〜`C171` のコードは同一で、上書きまでにその処理が出力しようとした 8,171 バイトも一致します。詳細ログを保存しない統合版は 116 回の反復を終え、計算した CRC が ROM 内の `7D792E7C` と一致し、`01:ok` から `08:ok` までの全項目と `Passed` を出します。

次のコマンドで無介入時の個別版の失敗を再現できます。

```sh
GAME_GIRL_BLARGG_RAW=1 cargo test --locked --release --lib gameboy::oam_bug::timing_effect -- --exact --nocapture
```

タイムアウトを合格とは扱いません。音源試験は CPU から観察できる挙動が対象で、実機のアナログ出力は比較していません。

同じ試験コードを修正前のコアに適用して、元の 10 件の失敗も再現しました。修正後は `cargo test --locked` で 223 件、`cargo test --locked --all-features` で 256 件が合格し、どちらも無視した試験はありません。`cargo fmt --all -- --check` と `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` も通過しました。

### 通信の回帰試験

`cargo test --test link` では、倍速側・通常速側のどちらがクロックを供給しても両端で同じ 8 ビットを交換できることを確認します。長い GDMA 中の送信、途中のステート復元、プリンタからの応答も検査します。

`cargo test --all-features --test link_window --test linked_save --test device_roms` は以下を検査します。

- [SDL ダミー表示での起動](../../tests/link_window.rs)：合成 DMG / CGB が `0xA5` と `0x3C` を交換し、相手の値が各バッテリーに残ること。同一 ROM を 2 回開いた場合の保存先の分離と、再起動後の続行。
- [通信途中の復元](../../tests/linked_save.rs)：最終ビットを片方だけが処理した時点で保存し、次のステップから結果が一致すること。順序違い・破損・時刻不整合の拒否。
- [通信デモ](PLAY.md#通信デモ)：相手の A ボタンに応じて画面が反転し、切断・再接続後に元に戻ること。実ゲーム同士の対戦・交換や物理パッド 2 台での動作は未検証です。

次は不具合を再現した合成 ROM での修正前後の比較です。

| 条件 | 修正前（`4eba09c`） | 修正後 |
| --- | --- | --- |
| 倍速 CGB と DMG で 1 バイト交換後もループし `step_linked` を計 30,000 回呼ぶ | 基準時計の差 21,979 M-cycles | 差 1 M-cycle。両方通常速・両方倍速の対照は差 0。 |
| `PASS\n` の各バイトの送信開始直後に 128 ブロックの GDMA を実行 | 40 bit 中 5 bit だけを観測し時間切れ | 全 40 bit を観測し、5,255 M-cycles で合格。1 ブロックの対照は 5,122 M-cycles。 |

### 背景の期待画像と表示

`cargo test --test lcd_rom hello_world` では [Hello World](../../roms/hello-world/hello-world.asm) が転送したタイル 1,120 バイトとマップ 576 バイト、LCD 再開直後の白いフレーム、続く背景の全 23,040 画素を検査します。

[期待画像](../../tests/fixtures/hello-world.pgm)はエミュレータの出力ではなく、アセンブリの `Tiles` と `Tilemap` から作った PGM（P5、160×144、最大値 255）です。タイルを 2 バイトずつ上位ビットから読み、2 バイト目を色番号の上位ビットとします。BGP=`E4` の色番号 0〜3 を輝度 255・170・85・0 に変換し、各行 32 タイルの左 20 タイルを 18 行分並べます。

`cargo test --features window window` ではソフトウェア描画の 640×576 画素を 4 倍の期待画像と照合し、ダミー表示で CLI の自動終了を確認します。実際の OS の入力配送やモニター出力は検査しません。

### 実デバイスの出力確認

macOS では映像だけをダミーにして CoreAudio（48 kHz ステレオ）に短いパルス音を送り、キューの消費と正常終了を確認しました。コアの出力は 6 期間で左右同一の 4,821 フレーム、ピーク 64/32768 でした。スピーカーの音圧や音質は測定していません。

再現用の `pulse.gb` は同梱していません。ゼロ埋めした 32 KiB ROM の `0100` から次の各組（レジスタ下位、値）を `3E 値 E0 下位` で書き、最後に `18 FE` で待機します。音量を下げてから実行してください。

```text
(26,00) (26,80) (24,00) (25,22) (16,80) (17,10) (18,E0) (19,86)
```

```sh
SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software SDL_AUDIODRIVER=coreaudio cargo run --release --features window -- --window --audio pulse.gb 6
```

### 命令単体の独立照合

[SingleStepTests/sm83 v1](https://github.com/SingleStepTests/sm83/tree/f9c30210245dd691661db39f5ace022c465ecc2f/v1) と `src/cpu.rs` を 64 KiB の平坦なメモリで比較しました。通常命令 242 種と CB 命令 256 種（HALT、STOP、無効命令を除く）各 1,000 ケースで PC、SP、AF、BC、DE、HL、指定メモリと M-cycle ごとの読み書き・待機が一致しました。別のエミュレータ由来のデータとの単発の比較で、IME / IE や周辺回路の検証ではありません。通常のテストでは外部データを使いません。

## CGB とステート

- `cargo test --test cgb`：機種判定、バンク、色と優先順位、GDMA / HDMA、KEY1 と倍速時のタイマー・描画・音声を確認します。
- `cargo test --test states`：DMA や通信の途中でも復元後の動作を比較し、破損・別 ROM・非対応版を拒否した後の本体状態も確認します。
- `cargo test --all-features --test cli`：ダミーの SDL ドライバーで CLI を再起動し、設定の再読込、ステート復元、バッテリーセーブと既存ファイルの保全を確認します。

## 実ゲームと再開

次の MIT ライセンスのゲームを使った個別の確認です。ROM は同梱していません。

| ゲーム | ROM SHA-256 | 右入力で変化した画素 | A 入力と無入力の差 |
| --- | --- | ---: | ---: |
| [Patrick’s Pocket Challenge v1.1](https://github.com/tobiasvl/pocket-patrick/releases/tag/v1.1)（DMG） | `12311025217904b6a69068062519595e487945199e6260e0aa29328e80cc5655` | 135 | 283 |
| [GB Tic-Tac-Toe d20409c](https://github.com/colortelevision/gb-tictactoe/tree/d20409c58e4fa4a25ce5f07dbfd51de64d864c3c)（CGB、RGBDS 1.0.5 用にアセンブラ構文のみ更新） | `252009cb20347028974fa64a1796946141a1d8f4600ea110185ece238555ae45` | 56 | 174 |

```sh
cargo run --release --example verify_games -- path/to/Patrick.gb path/to/TicTacToe.gb
```

**コア試験**：[検証プログラム](../../examples/verify_games.rs)が 300 期間待ち、CGB では下で 2 人対戦を選び、両方で Start → 右 → 保存 → A と進めます。DMG では開始行以外に 4 種類の絵柄、CGB では無彩色以外の画素を確認しました。別プロセスで復元後に A を 3 期間押して 70 期間離すと、連続実行と本体状態（DMG 87,705 / CGB 204,578 バイト）・全 23,040 画素が一致しました。

**Mac の実画面**：`--gui` で短すぎる ROM のエラーから DMG を開き、一覧のキャンセル、CGB への切替、保存、DMG 経由での CGB 再起動、復元、Esc 終了を確認しました。CGB の保存時と復元時の画面は全画素一致しました。DMG のプレイ開始以降を確認したのはコア試験です。

## 周辺機器の模擬試験

```sh
cargo test --locked --release --all-features --test device_roms --test link --test cartridge_devices
cargo test --locked --release --all-features --bin game_girl window::
```

| 対象 | 模擬した操作と結果 |
| --- | --- |
| パッド | SDL イベントで押下・解放、切断・再接続を再現。振動 `(0x6000, 200 ms)` と停止 `(0, 0)` の指示が計 5 組一致。診断 ROM では A で表示が反転し、解放で復帰。 |
| カメラ | 短いフレームで失敗後に再起動。模擬 `ffmpeg` の 128×112 の合成画像をカートリッジで 4 階調に変換し、余白を含む LCD 全 23,040 画素が一致。 |
| プリンタ | 模擬 `lp` のジョブ拒否後に再起動。送信先と部数を検査し、1 ページの PDF 全 10,240 画素が ROM の 160×64 のカードと一致。 |

[コア側の試験](../../tests/device_roms.rs)とは別に、[ホスト側の試験](../../tests/device_roms/host.rs)では Unix の一時ディレクトリ内の模擬コマンドに `PATH` を限定し、ダミー表示で保存した本体状態から画素を比較します。カメラ入力経路は macOS 限定です。**物理的な振動、撮影、紙への出力は未確認**です。[実機を使う診断](PLAY.md#実機を使う診断)とは区別してください。
