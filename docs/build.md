# Building ReNet

## Overview

The `crates/ddnet-resources` build script automatically fetches the pinned commit (`DDNET_COMMIT` in `crates/ddnet-resources/build.rs`) into `build/ddnet-resources/` and tracks it in `build/res.json`. Whenever `DDNET_COMMIT` changes or `build/res.json` does not match, Cargo re-fetches `build/ddnet-resources/`.

## Prerequisites

### Common
- **Rust 1.85+** (edition 2024) via `rustup`
- **Git** and **Python 3**
- **C++20 compiler** and **CMake** (for `renet-backend-vulkan`, `renet-server`, bundled FreeType/OpenSSL/zlib)
- **Shader tools:** `glslangValidator` (or `glslang`) and optionally `spirv-opt`

### Linux (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`)
- System development headers for dev builds (`sdl2`, `vulkan-headers`, `ffmpeg`, `opusfile`, `wavpack`), or set `RENET_PREFER_BUNDLED_LIBS=1` on `x86_64` to use static libraries from `build/ddnet-resources/ddnet-libs` (`aarch64` always uses system development libraries).
- `tar` and `zstd` for creating `.tzst` release archives.

### Windows cross-compilation from Linux (`x86_64-pc-windows-gnu`)
- `rustup target add x86_64-pc-windows-gnu`
- MinGW-w64 toolchain (`x86_64-w64-mingw32-gcc`, `x86_64-w64-mingw32-g++`, `x86_64-w64-mingw32-windres`)

### macOS (`aarch64-apple-darwin` / `x86_64-apple-darwin`) — experimental / untested
- Xcode Command Line Tools (`clang`, Apple SDK)
- LunarG Vulkan SDK (`VULKAN_SDK`) or Homebrew `vulkan-loader` / `molten-vk`
- `tar` and `zstd` for creating `.tzst` release archives (`brew install zstd`)
- Building for `x86_64-apple-darwin` on Apple Silicon (or vice versa) requires `rustup target add <triple>`. Cross-compiling macOS from Linux requires an external macOS SDK / `osxcross` C/C++ toolchain.

### Android (`aarch64-linux-android` / `arm64-v8a`)
- `rustup target add aarch64-linux-android`
- `cargo-ndk` (`cargo install cargo-ndk`)
- Java 21 JDK (`JAVA_HOME`)
- Android SDK (`ANDROID_HOME` / `ANDROID_SDK_ROOT` with platform 36 and build-tools `36.1.0`), Android NDK (`ANDROID_NDK_HOME`), and `platform-tools` (`adb`) for `-i`/`-r` device actions

## Dev Build (`scripts/dev.py`)

`scripts/dev.py` builds the client for the current host platform using your environment variables:

```sh
python3 scripts/dev.py
```

Build a release binary with `dev.py`:

```sh
RENET_PROFILE=release python3 scripts/dev.py
# or
python3 scripts/dev.py --release
```

Build and optionally install/launch an Android `arm64-v8a` APK:

```sh
python3 scripts/dev.py -a          # build debug APK
python3 scripts/dev.py -a -i -r    # build, adb install -r, and launch de.shareui.renet/.ClientActivity
python3 scripts/dev.py -a --no-server --release
```

`crates/gameclient/build.rs` automatically places `data/` (including YAML localizations from `data/languages/`) next to the built binary in `target/<profile>/`, and `Storage` resolves `data/` relative to the executable path, so dev builds can be launched from any working directory:

```sh
cd /tmp && /path/to/renet/target/debug/renet
```

## Release Build (`scripts/release.py`)

`scripts/release.py` is an interactive script that builds self-contained portable archives in `build/output/`:

```sh
python3 scripts/release.py
```

1. Choose one or more target platforms by number (comma-separated, or press `Enter` for the host target):
   - `1. linux (x86_64-unknown-linux-gnu)` -> `build/output/ReNet-x86_64-unknown-linux-gnu-<version>.tzst` (tar + max `zstd`)
   - `2. linux (aarch64-unknown-linux-gnu)` -> `build/output/ReNet-aarch64-unknown-linux-gnu-<version>.tzst` (tar + max `zstd`; links against system `aarch64` libraries rather than bundled `x86_64` `ddnet-libs`)
   - `3. windows (x86_64-pc-windows-gnu)` -> `build/output/ReNet-x86_64-pc-windows-gnu-<version>.zip` (`DEFLATE` level 9)
   - `4. macos (aarch64-apple-darwin)` -> `build/output/ReNet-aarch64-apple-darwin-<version>.tzst` (tar + max `zstd`, experimental)
   - `5. macos (x86_64-apple-darwin)` -> `build/output/ReNet-x86_64-apple-darwin-<version>.tzst` (tar + max `zstd`, experimental)
   - `6. android (aarch64-linux-android)` -> `build/output/ReNet-aarch64-linux-android-<version>.apk` (signed `arm64-v8a` APK; defaults to `~/.android/debug.keystore` unless `RENET_ANDROID_KEYSTORE*` is set)
2. Keep default release flags or enter custom values (`-` clears an optional variable).

Each desktop release archive includes `ReNet` (`ReNet.exe` on Windows, plus a `DDNet -> ReNet` symlink on Linux and macOS), `DDNet-Server` (`DDNet-Server.exe`), `data/` (with YAML localizations), `storage.cfg`, licenses, and required non-system runtime libraries (`libSDL2-2.0.so.0` on Linux with `$ORIGIN` rpath; `.dll` files from `ddnet-libs` on Windows; `SDL2.framework`, FFmpeg `.dylib`s, and optional `VULKAN_SDK` `.dylib`s on macOS with `@executable_path` rpath), while linking FFmpeg (static on Linux), x264, Opus, WavPack, FreeType, zlib, curl, OpenSSL (Unix) / Schannel (Windows), and `libstdc++` (Linux/Windows) statically. Android APKs package `librenet.so`, `libDDNet-Server.so` (unless excluded), Vulkan-only config, and `asset_integrity_files/` assets with `integrity.txt`.

## Environment Variables

| Variable | Purpose |
| --- | --- |
| `RENET_PROFILE` | `debug` (default) or `release` in `scripts/dev.py` |
| `RENET_TARGET` | Optional Rust target triple for `scripts/dev.py` |
| `RENET_CARGO_FLAGS` | Extra arguments passed to `cargo build` |
| `RENET_PREFER_BUNDLED_LIBS` | `1` uses `ddnet-libs` static libraries instead of system `pkg-config` and enables `$ORIGIN` rpath + static `libstdc++` |
| `RENET_VIDEO_REQUIRE_LIBS` | `1` fails the build if FFmpeg libraries are missing |
| `RENET_SOUND_REQUIRE_LIBS` | `1` fails the build if `opusfile`, `wavpack`, or `sdl2` are missing |
| `RENET_SOUND_NO_SDL` | `1` disables SDL audio output |
| `RENET_SDL2_LIB` | Explicit path to `libSDL2-2.0.so.0` |
| `RENET_DATA_DIR` | Compile-time override for `$DATADIR` |
| `RENET_BINARY_DIR` | Compile-time override for `$BINARYDIR` |
| `DDNET_SOURCE_DIR` | Overrides the DDNet source path used by `renet-server` |
| `NUM_JOBS` | Parallel job count for CMake when building `renet-server` |
| `VULKAN_SDK` | Optional LunarG Vulkan SDK root (used on macOS for Vulkan/MoltenVK headers, linking, and release `.dylib` staging) |
| `DDNET_DRIVER` | Runtime override (`Vulkan` or `OpenGL`, ignored on Android where Vulkan is always used) |
| `ANDROID_HOME` / `ANDROID_SDK_ROOT` | Android SDK location for Android builds and `adb` |
| `ANDROID_NDK_HOME` | Android NDK location for `cargo-ndk` and `renet-server` CMake build |
| `JAVA_HOME` | Java 21 JDK used by Android Gradle builds |
| `CARGO_NDK_API` | Android API level (defaults to `24`) |
| `RENET_ANDROID_KEYSTORE` | Release APK keystore path (defaults to `~/.android/debug.keystore`) |
| `RENET_ANDROID_KEYSTORE_PW` | Keystore and key password (defaults to `android`) |
| `RENET_ANDROID_KEY_ALIAS` | Signing key alias (defaults to `androiddebugkey`) |
