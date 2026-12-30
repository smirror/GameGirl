# Choose a game and pick up where you left off

[Documentation](README.md) · [日本語](ja/PLAY.md)

[Getting started](GETTING-STARTED.md) · [Command line and saves](CONFIGURATION.md)

```sh
cargo run --release --features window -- --gui ./roms
```

Replace `./roms` with any writable folder containing ROMs you have permission to use. For sound, add `--audio` after `--gui`.

- Use ↑/↓ or Page Up/Down to move through the list. Press Enter or → to open a file or folder, and ← or Backspace to go up one folder.
- You can also click a file in the browser or drop one onto the window. If you see `?` in a filename, check the window title for the full name.
- If a ROM fails to load, the browser shows an error. Choose another file or press Esc to return to the game you were playing.

## Startup intro

The intro plays once per launch and lasts about 2.3 seconds. In `--gui`, it plays before the browser opens. In `--window`, it plays after the ROM loads successfully but before the game starts. DMG and CGB share the same animation. It isn't a boot ROM, and the game doesn't advance during the intro. With `--audio`, you'll hear the two notes of the Crystal chime as the GAME GIRL logo comes together.

- Press **Enter** or **Z** on the keyboard, or **Start** or **A** on an SDL controller, to skip the intro. Press Esc or close the window to quit.
- To skip it from the outset, add `--skip-intro` after `--gui` or `--window`. GameGirl also skips the intro if you specify a frame limit (`max-frames`) or `--resume` with `--window`, or if you launch with `--link`.
- Switching ROMs, opening the browser with F1, restoring a state with F8 or resetting the game won't replay the intro.

### Preview the Advance intro

You can preview the Affine animation, which adds ADVANCE below the logo, without a ROM. This command plays the animation with the Crystal Advance chime as the logo settles into place, then exits automatically after about 2.3 seconds. For a silent preview, omit the trailing `-- --audio`.

```sh
cargo run --release --features window --example advance_intro -- --audio
```

This preview does not emulate a GBA. Regular `--gui` and `--window` launches still use the shared DMG and CGB intro.

## Local link

Press **F2** in the initial `--gui` browser or start with `--link ./roms`. Choose a ROM for P1 (left), then one for P2 (right). Each player has [separate saves](CONFIGURATION.md#save-files), even if you choose the same ROM twice. Open the link menu in each game and follow its instructions. You can't link separate instances of GameGirl or play over a network.

| Control | P1 (left) | P2 (right) |
| --- | --- | --- |
| D-pad | Arrow keys | W / A / S / D |
| A / B | Z / X | J / K |
| Select / Start | Backspace / Enter | U / I |
| Gamepad | First controller | Second controller |

- **F2** disconnects or reconnects the cable. It starts connected (`LINK ON`). Both games keep running while disconnected.
- **F5 / F8** save and restore both systems and the cable together. After restarting GameGirl, open the same ROMs in the same order.
- **F1** saves both games' battery RAM and lets you choose a new pair. Press Esc to go back one step. If you cancel the selection, you can continue playing the original pair. During play, Esc quits. You can also click the bar at the bottom of the window.

### Link demo

You can try local link without bringing your own games. Run the first command only once to generate the diagnostic ROMs. It won't overwrite existing files.

```sh
cargo run --example device_roms -- --link target/link-demo
cargo run --release --features window -- --link target/link-demo/link-p1.gb target/link-demo/link-p2.gb
```

Each screen shows the **other player's A button**. Hold Z to invert only the right screen, or J to invert only the left. Press F2 to disconnect and both screens turn white. Reconnect to bring the displays back. This [tests the link connection](TESTING.md#local-link), but doesn't guarantee that linking will work in any particular game.

![Link demo with P1 holding Z and only the right screen inverted](images/local-link.png)

## Save and resume

On macOS, you can use Cmd instead of Ctrl.

| Action | Shortcut | What happens |
| --- | --- | --- |
| Open the browser | F1 / Ctrl+O | In single-player `--gui` mode, choosing the same path resumes the game. Switching to another ROM saves the current game's battery RAM. |
| Save a state | F5 / Ctrl+S | Saves to the ROM's single state slot. Look for `State saved`. |
| Restore a state | F8 / Ctrl+L | Returns to the saved point and releases all buttons. Look for `State restored`. |
| Quit or cancel | Esc | Quits during play or from the initial browser. Cancels browsing if you opened the browser during play. |

After restarting GameGirl, **open the same ROM and press F8**. Restoring an older state can also roll back your in-game save. If you see `State error`, check the error message in the terminal and the [save file location](CONFIGURATION.md#save-files).

You can also save and restore states when launching a ROM directly. The first command runs the game for 600 frame periods (about 10 seconds) and saves a state. The second picks up where you left off.

```sh
cargo run --release --features window -- --window --save-state path/to/game.gb 600
cargo run --release --features window -- --window --resume path/to/game.gb
```

## Controls

| Game Boy | Keyboard | SDL GameController |
| --- | --- | --- |
| D-pad | Arrow keys | D-pad |
| A / B | Z / X | A / B |
| Select / Start | Backspace / Enter | Back / Start |

If you hold the same button on multiple devices, it stays pressed until you release it on all of them. When the window loses focus, GameGirl releases all buttons and stops rumble. If GameGirl doesn't detect your gamepad, check the USB connection, your system's pairing settings and SDL support for the controller.

```sh
cargo run --release --features window -- --window --controls controls.txt roms/joypad/joypad.gb
```

If `controls.txt` doesn't exist, GameGirl creates a template on the first run. Quit, edit the file and run the same command again. You can also use `--controls` with `--gui`.

- Use `button = SDL key name, SDL controller button name`, for example `A = Space, y`.
- Assign all eight buttons. Use each key and each controller button only once. Esc, F1, F5 and F8 are reserved.
- If the file contains unknown names or duplicate assignments, exceeds 16 KiB or is otherwise invalid, GameGirl uses the defaults without rewriting the file. If it can't read or write the file, startup stops.

![Joypad diagnostic ROM with Right and A held. Only the pressed buttons are inverted.](images/joypad.png)

## Simulated peripherals

Use the [simulated tests](TESTING.md#peripherals) to check peripheral behavior without hardware. Physical rumble, camera capture and printing on paper remain unverified. These tests are separate from the [gameplay and resume checks](TESTING.md#games-and-resume) with real games.

## Diagnostics with physical devices

Create the [diagnostic ROMs](../examples/device_roms.rs) in an empty folder set aside for this purpose. The generator won't overwrite files with the same names.

```sh
cargo run --example device_roms -- ./local-diagnostics
cargo run --release --features window -- --window ./local-diagnostics/rumble.gb
```

With a rumble-capable gamepad, hold A and check that the image inverts and the controller vibrates only while you hold the button. Check that rumble stops when you release A, switch focus away from the window or disconnect the controller. Reconnect it and try again.

**Before taking a picture or printing, confirm the target device and make sure you have permission to use it.** Replace everything from `--window` onward in the command above with one of the following options. `--gui` never takes pictures or prints. You can't restore states with `--resume`, F8 or other shortcuts during camera or printer diagnostics.

- `--window --camera "Camera name" ./local-diagnostics/camera.gb`: On macOS, FFmpeg uses AVFoundation to capture one frame without audio. Specify the camera's exact name so it uniquely identifies the device. Device numbers, names beginning with a digit and screen inputs aren't accepted. Keep everything but a black-and-white test card out of view. Check the card's position and orientation in the central 128×112 pixels. RAM and save states can retain the image, so keep these files out of sync services.
- `--window --printer QueueName ./local-diagnostics/printer.gb`: GameGirl turns the 160×64 test card sent by the ROM into a one-page PDF and uses `lp` to send one copy to the named CUPS queue. A job ID only confirms that the queue accepted the job. Check the printed pattern and verify that the shades run from white to light gray, dark gray and black from left to right. If printing is interrupted, check the queue before retrying to avoid duplicate jobs.
