# ReNet Resources Inventory

ReNet splits its assets, native sources, and prebuilt dependencies between two places:

1. **Fetched upstream checkout (`build/ddnet-resources/`)**: managed automatically by `crates/ddnet-resources/build.rs`.
2. **Checked-in repository files**: YAML localizations, Vulkan shaders/backend C++ files, generated protocol/console tables, FFmpeg C wrapper, parity shims, and build scripts.

---

## 1. Upstream Fetching Mechanism (`crates/ddnet-resources`)

- **Source repo:** `https://github.com/ddnet/ddnet.git` (`DDNET_REPO` in `crates/ddnet-resources/build.rs`)
- **Pinned commit:** `81a2cb137033e75048ef3427432bc381720f6766` (`DDNET_COMMIT` in `crates/ddnet-resources/build.rs`)
- **Checkout location:** `build/ddnet-resources/` (shallow fetch + `ddnet-libs` submodule)
- **Manifest:** `build/res.json` stores `repo` and `commit`. Whenever `DDNET_COMMIT` changes, `build/res.json` mismatches, or expected files are absent, Cargo re-clones `build/ddnet-resources/`.
- **Cargo wiring:** exposes `DEP_DDNET_RESOURCES_DIR` and `DDNET_RESOURCES_DIR`.

---

## 2. Resources Taken from `build/ddnet-resources/`

### 2.1 Runtime `data/` and Root Files
Copied into `target/<profile>/data/` by `crates/gameclient/build.rs`, into `target/<profile>/renet-server/` by `crates/server/build.rs`, and into release archives (`build/output/`) by `scripts/release.py`:

- **Root config & license files:**
  - `storage.cfg` (default storage search paths, staged into release archives and `renet-server/`)
  - `license.txt` (staged into release archives as `license-ddnet.txt`)
- **Top-level game spritesheets & UI textures (`data/*.png`):**
  - `arrow.png`, `background_noise.png`, `blob.png`, `deadtee.png`, `debug_font.png`, `emoticons.png`, `extras.png`, `game.png`, `gui_buttons.png`, `gui_cursor.png`, `gui_icons.png`, `gui_logo.png`, `hud.png`, `particles.png`, `race_flag.png`, `strong_weak.png`
- **Top-level data/config files (`data/`):**
  - `announcement.txt`, `autoexec_server.cfg`, `censorlist.txt`, `touch_controls.json`, `wordlist.txt`
- **Asset directories (`data/*/`):**
  - `assets/` (custom entity/hud overlays)
  - `audio/` (sound effects & UI audio files)
  - `communityicons/` (community icons)
  - `countryflags/` (country flag sprites)
  - `editor/` (map editor icons, UI sprites, automap rules)
  - `fonts/` (`.ttf`, `.otf`, `.ttc` fonts and `index.json`)
  - `mapres/` (tilesets, backgrounds, map resources)
  - `maps/` (0.6/DDNet maps, including editor/tutorial/test maps)
  - `maps7/` (0.7 maps)
  - `menuimages/` (menu graphics)
  - `shader/` (OpenGL 3.3 GLSL shaders loaded at runtime by `renet-backend-gl`)
  - `skins/` (0.6/DDNet tee skins)
  - `skins7/` (0.7 tee skins)
  - `themes/` (menu background themes)

> **Override note:** `build/ddnet-resources/data/languages/` (`.txt` files) is explicitly skipped when staging `data/` in `crates/gameclient/build.rs` and `scripts/release.py`; ReNet uses its repository-local YAML translations in `data/languages/` instead.

### 2.2 C/C++ Sources Compiled into Production Binaries
- **`crates/backend-vulkan/build.rs`** compiles from `build/ddnet-resources/src/`:
  - `engine/gfx/image.cpp`, `engine/gfx/image_manipulation.cpp`
  - `base/mem.cpp`, `base/io.cpp`, `base/fs.cpp`, `base/str.cpp`, `base/time.cpp`, `base/log.cpp`, `base/aio.cpp`, `base/secure.cpp`, `base/dbg.cpp`, `base/color.cpp`, `base/thread.cpp`, `base/sphore.cpp`
  - `base/unicode/tolower.cpp`, `base/unicode/tolower_data.cpp`
  - `base/windows.cpp` (when targeting Windows)
  - Plus include headers from `build/ddnet-resources/src/`.
- **`crates/sdl/build.rs`** (Android targets) compiles from `build/ddnet-resources/src/`:
  - `android/android_main.cpp`, `base/hash.cpp`, `base/hash_bundled.cpp`, `base/hash_libtomcrypt.cpp`, `engine/external/md5/md5.c`, `engine/shared/linereader.cpp` (linked with `crates/sdl/cpp/android_shim.cpp` for storage unpack & JNI service IPC).
- **`crates/server/build.rs`** drives CMake directly on `build/ddnet-resources/` (`target game-server` -> `DDNet-Server`, `DDNet-Server.exe`, or `libDDNet-Server.so` on Android, building the upstream C++ & Rust server modules, `autoexec_server.cfg`, `storage.cfg`, and server `data/`).

### 2.3 Bundled Libraries & Tooling (`build/ddnet-resources/ddnet-libs/`)
Used when `RENET_PREFER_BUNDLED_LIBS=1`, when cross-compiling to `x86_64-pc-windows-gnu`, or as Linux fallback:

- **`sdl/`:**
  - Windows: `windows/lib64/{SDL2.lib,SDL2.dll}`, headers in `include/windows/` (used by `renet-sdl`, `renet-sound`, `renet-backend-vulkan`, `crates/gameclient/build.rs`, `scripts/release.py`)
  - Linux: `linux/lib64/libSDL2-2.0.so.0` (used by `renet-sdl`, `renet-sound`, `crates/gameclient/build.rs`, `scripts/release.py`)
  - Android: `android/libarm64/libSDL2.a`, headers in `include/android/` (linked with `+whole-archive` by `renet-sdl` and as static `SDL2` by `renet-sound`, plus `include/android/` in `renet-backend-vulkan`)
- **`vulkan/`:**
  - Headers in `include/` (Linux, Windows, and Android in `renet-backend-vulkan`)
  - Windows: `windows/lib64/{vulkan-1.lib,vulkan-1.dll,glslangValidator.exe}`
- **`ffmpeg/`:**
  - Headers in `include/` (`renet-video`, disabled on Android)
  - Linux: static `linux/lib64/lib{avformat,avcodec,swscale,swresample,avutil,x264}.a`
  - Windows: `windows/lib64/{avformat,avcodec,swscale,swresample,avutil}.lib` and `{avcodec-61,avformat-61,avutil-59,swresample-5,swscale-8}.dll`
- **`opus/`:**
  - Headers in `include/` (`renet-sound`)
  - Linux: static `linux/lib64/lib{opusfile,opus,ogg}.a`
  - Android: static `android/libarm64/lib{opusfile,opus,ogg}.a`
  - Windows: `windows/lib64/opusfile.lib` and `{libopusfile,libopus,libogg,libwinpthread-1}.dll`
- **`wavpack/`:**
  - Headers in `include/` (`renet-sound`)
  - Linux: static `linux/lib64/libwavpack.a`
  - Android: static `android/libarm64/libwavpack.a`
  - Windows: `windows/lib64/{wavpack.lib,libwavpack-1.dll}`
- **`zlib/`:**
  - `include/webasm/` used as include path (`CFLAGS_x86_64_pc_windows_gnu`) in `scripts/dev.py` and `scripts/release.py` so bundled `freetype-sys` / `libpng` compiles cleanly under MinGW-w64.
- **`curl/`, `sqlite3/`, `ssp/`:**
  - Used by `crates/server/build.rs` (upstream DDNet CMake build).
  - Windows runtime DLLs (`curl/windows/lib64/{libcurl.dll,zlib1.dll}`, `sqlite3/windows/lib64/sqlite3.dll`, `ssp/windows/lib64/libssp-0.dll`) are staged alongside `DDNet-Server.exe` by `crates/server/build.rs` and into the release archive by `scripts/release.py`.

### 2.4 Codegen Scripts & Differential Parity Test Inputs
- **`crates/ddnet-resources/build.rs`** runs DDNet Python generators (if `python3`/`python` is available) to emit generated C++ sources into `target/vendor-gen/src/generated/`:
  - `datasrc/compile.py` (`client_data.{h,cpp}`, `data_types.h`, `protocol.{h,cpp}`, `server_data.{h,cpp}`)
  - `datasrc/seven/compile.py` (`client_data7.{h,cpp}`, `protocol7.{h,cpp}`)
  - `datasrc/crosscompile.py` (`protocolglue.h`, `protocolglue_generated.cpp`)
  - `scripts/wordlist.py` (`wordlist.h`), `scripts/git_revision.py` (`git_revision.cpp`)
- **Differential parity crates & tests** compile upstream `src/` files (including `src/engine/external/glew` in `backend-gl-parity`) and read `data/` (`maps/`, `audio/`, `fonts/`, `fonts/index.json`) from `build/ddnet-resources/`:
  - `crates/parity`, `crates/backend-gl-parity`, `crates/graphics-parity`, `crates/image-parity`, `crates/render-parity`, `crates/text-parity`
  - Optional features `parity` (`crates/console`, `crates/ui`) and `cpp-parity` (`crates/sound`)
  - Integration tests in `crates/map`, `crates/sound`, and `crates/ui`

### 2.5 Third-Party C Libraries Bundled by Cargo Crates
In addition to `ddnet-resources`, Cargo builds static C/C++ dependencies directly from crates.io source tarballs for self-contained binaries:
- `freetype-sys` (`features = ["bundled"]`) in `renet-text` (FreeType + libpng)
- `libz-sys` (`features = ["static"]`) in `renet-engine`
- `curl-sys` (`features = ["static-curl", "poll_7_68_0"]`, plus `static-ssl` on Unix; Windows uses Schannel) in `renet-engine`
- `libsqlite3-sys` (`features = ["bundled"]`) in `renet-engine`

---

## 3. Resources Stored Directly in the ReNet Repository

### 3.1 YAML Localization Files (`data/languages/`)
- 39 files tracked directly in the repository: `data/languages/index.yaml` plus 38 language translation YAML files (`arabic.yaml`, `azerbaijani.yaml`, `belarusian.yaml`, `bosnian.yaml`, `brazilian_portuguese.yaml`, `bulgarian.yaml`, `catalan.yaml`, `chuvash.yaml`, `czech.yaml`, `danish.yaml`, `dutch.yaml`, `esperanto.yaml`, `estonian.yaml`, `finnish.yaml`, `french.yaml`, `galician.yaml`, `german.yaml`, `greek.yaml`, `hungarian.yaml`, `italian.yaml`, `japanese.yaml`, `korean.yaml`, `kyrgyz.yaml`, `norwegian.yaml`, `persian.yaml`, `polish.yaml`, `portuguese.yaml`, `romanian.yaml`, `russian.yaml`, `serbian.yaml`, `serbian_cyrillic.yaml`, `simplified_chinese.yaml`, `slovak.yaml`, `spanish.yaml`, `swedish.yaml`, `traditional_chinese.yaml`, `turkish.yaml`, `ukrainian.yaml`).
- **Dual delivery:** `crates/gameclient/build.rs` generates `$OUT_DIR/languages_embed.rs` (embedding every YAML file via `include_bytes!`) AND copies `data/languages/` into `target/<profile>/data/languages/`. `scripts/release.py` also copies `data/languages/` into release archives.
- **Runtime application:** Selecting a language in the menu or setting `cl_languagefile` in the console applies it without restarting. Deferred game-client handling reloads translations, updates the font language variant, and invalidates component text caches. Empty `cl_languagefile` selects English, and legacy `.txt` paths resolve to `.yaml`; external edits to language files are not watched or automatically reloaded.

### 3.2 Custom Fonts (`data/fonts/`)
- 9 `.ttf` fonts tracked in the repository (`Cabin-Regular.ttf`, `FreeSansBold.ttf`, `GoogleSans-Regular.ttf`, `Inter_24pt-Regular.ttf`, `Inter_24pt-SemiBold.ttf`, `minecraft_font.ttf`, `Montserrat-Regular.ttf`, `Nunito-Black.ttf`, `Rubik-Regular.ttf`).
- **Merge staging:** `crates/gameclient/build.rs`, `scripts/release.py`, and `scripts/androidBuild.py` merge `data/fonts/` on top of `build/ddnet-resources/data/fonts/` (keeping `index.json` and the default DDNet fonts) into `target/<profile>/data/fonts/`, release archives, and Android APK `asset_integrity_files/data/fonts/`.

### 3.3 Vulkan Backend Shaders & C++ Fragment (`crates/backend-vulkan/`)
- **`crates/backend-vulkan/shaders/`** (17 GLSL shader files):
  - `color_lut.frag`, `prim.vert`, `prim.frag`, `prim3d.vert`, `prim3d.frag`, `primex.vert`, `primex.frag`, `quad.vert`, `quad.frag`, `spritemulti.vert`, `spritemulti.frag`, `text.vert`, `text.frag`, `tile.vert`, `tile.frag`, `tile_border.vert`, `tile_border.frag`
  - Compiled at build time into 39 `.spv` SPIR-V variants (`glslangValidator` / `glslang`, plus `spirv-opt` when present) and embedded into the crate via `$OUT_DIR/shaders_embed.rs`.
- **`crates/backend-vulkan/cpp/`**:
  - `engine/client/backend/backend_base.h`, `engine/client/backend/backend_base.cpp`
  - `engine/client/backend/vulkan/backend_vulkan.h`, `engine/client/backend/vulkan/backend_vulkan.cpp`
  - `shim.cpp` (Rust FFI bridge)

### 3.4 Other Checked-In Assets, Codegen Outputs & Build Scripts
- **`crates/video/src/ffmpeg.c`**: C wrapper bridging Rust `renet-video` to FFmpeg structs.
- **`crates/protocol/src/generated/`**: pre-generated Rust protocol & content tables (`data.rs`, `data7.rs`, `data_types.rs`, `game.rs`, `game7.rs`, `glue.rs`).
- **`crates/console/src/generated/`** and **`crates/console/tools/`**: checked-in config/key tables plus `gen_config.py` / `gen_keys.py` generators.
- **`crates/client/build.rs`**: captures `rustc --version` into `$OUT_DIR/rustc-version`.
- **Parity test C++ shims & file lists**: `crates/*/cpp/*.{cpp,list}`, `crates/console/parity/`, `crates/ui/parity/`, `crates/sound/parity/`.
- **Build scripts, docs & legal**: `scripts/dev.py`, `scripts/androidBuild.py`, `scripts/release.py`, `LICENSE`, `README.md`, `docs/`.

### 3.5 Android App Wrapper (`android/`)
- **Gradle & manifest**: `android/build.gradle`, `android/settings.gradle`, `android/gradle.properties`, `android/proguard-rules.pro`, `android/gradlew`, `android/gradlew.bat`, `android/gradle/wrapper/`, `android/src/main/AndroidManifest.xml`, `android/src/main/res/` (icons, strings, Vulkan shortcut).
- **Kotlin entry points (`android/src/main/java/de/shareui/renet_e/`)**: `ClientActivity.kt`, `ServerService.kt`.
- **Editable SDL2 Java wrapper (`android/src/main/java/org/libsdl/app/`)**: copied from `ddnet-libs/sdl/java/org/libsdl/app/` directly into the repository so it can be modified independently of `build/ddnet-resources/`.
- **Staged APK payload (`build/android/stage/`)**: populated by `scripts/androidBuild.py` with `jniLibs/arm64-v8a/{librenet.so,libDDNet-Server.so}` and `assets/asset_integrity_files/{integrity.txt,data/}`.
