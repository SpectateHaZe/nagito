# nagito

A low-latency PS5 player for Windows and macOS, written in Rust. It plays from a **capture card** or over **PS5 Remote Play** (via chiaki-ng), with sharper upscaling (FSR 1 / RTX VSR on Windows) and built-in 30 → 60 fps frame generation.

## Building on Windows

Needs Rust (stable, `x86_64-pc-windows-gnu`) and MSYS2 with the UCRT64 packages from `.toolchain/setup.sh` (cmake, ninja, ffmpeg, SDL2, openssl, opus, json-c, miniupnpc, protobuf).

```
git submodule update --init --recursive
cargo run --release
```

`build.rs` builds `native/` (a small C library around chiaki-ng) with MSYS2 and copies the DLLs next to the exe. If MSYS2 is not at `.toolchain/msys64`, set `NAGITO_MSYS` to your `msys64` folder.

## Building on macOS

Works on Apple Silicon and Intel Macs (macOS 12+) using Metal, VideoToolbox hardware decoding, AVFoundation capture cards, and CoreAudio.

1. Install Xcode Command Line Tools, Rust (`rustup.rs`), and [Homebrew](https://brew.sh).
2. Install the native dependencies (and Python `protobuf` for nanopb codegen):

```sh
brew install cmake ninja pkg-config ffmpeg sdl2 opus openssl@3 protobuf json-c miniupnpc libevent
pip3 install --user 'protobuf>=5,<6' --break-system-packages
```

3. Build and run:

```sh
git submodule update --init --recursive
cargo run --release
```

4. Optionally package a `.app` bundle (install `dylibbundler` via Homebrew first if you want to copy it to another Mac):

```sh
./scripts/bundle-macos.sh
open dist/nagito.app
```

Notes for macOS:
- **Permissions:** macOS prompts for Local Network access (PS5 discovery), Camera access (HDMI capture cards), and Microphone access (capture audio / DualSense mic).
- **Upscaling & Frame gen:** RTX VSR is Windows/NVIDIA-only and hidden on macOS (falls back to FSR 1). Built-in 30 → 60 fps **Frame gen** runs natively on Metal.

## Playing

**Capture card:** pick it under Source. The picture shows in the launcher right away, so you can check the signal and sharpening before you press Start.

**PS5 Remote Play:**
1. Turn on Remote Play on the PS5: Settings, System, Remote Play.
2. In nagito choose PlayStation 5. Your console shows up when it is on the same network.
3. Choose Sign in to PSN, sign in, then paste the address the browser ends on. That fills in your account ID.
4. Choose Link this console and type the code from the PS5's Link Device screen.
5. Connect a DualSense by USB or Bluetooth (or enable Keyboard & Mouse in Settings) and press Start playing.

**Frame gen** generates a motion-compensated frame between every two source frames so a 30 fps stream plays at 60 fps (adds half a source frame of delay). **Responsive** shows each frame immediately for the lowest delay.

While playing: F1 shows stats, F11 switches fullscreen, Esc returns to the launcher.

## License

The Remote Play code is built from chiaki-ng, which is AGPL-3.0, so nagito is AGPL-3.0 too.
