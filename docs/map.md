# Repository Map

ReNet is organized as a Rust Cargo workspace under `crates/`, paired with repository-local YAML translations in `data/`, build automation in `scripts/`, documentation in `docs/`, and an auto-fetched upstream DDNet resource checkout in `build/ddnet-resources/`.

---

## 1. Top-Level Directory Layout

| Path | Purpose |
| --- | --- |
| `Cargo.toml`, `Cargo.lock` | Workspace definition (`version = "20.4.0"`, Rust edition `2024`, profiles) and locked dependencies |
| `LICENSE`, `README.md` | Project licenses (`MIT` for ReNet; preserved `zlib`, `CC-BY-SA 3.0`, and `SIL OFL 1.1` upstream notices) and overview |
| `crates/` | All workspace crates (production client, engine, server wrapper, and parity test crates) |
| `android/` | Android Gradle application (`de.shareui.renet`), `AndroidManifest.xml`, Kotlin `ClientActivity.kt` & `ServerService.kt`, editable SDL2 Java sources (`org.libsdl.app`), and app icons/strings |
| `data/` | Repository-owned runtime data: YAML localization files in `data/languages/` |
| `scripts/` | Build scripts (`dev.py` for host/Android dev builds, `androidBuild.py` for `cargo-ndk` + Gradle staging, `release.py` for portable `.tzst`/`.zip`/`.apk` artifacts) |
| `docs/` | Developer documentation (`build.md`, `resources.md`, `map.md`, `diff.md`) |
| `build/` | Build-time artifacts (gitignored): `ddnet-resources/`, `res.json` manifest, `android/stage/` APK staging, and release outputs in `build/output/` |
| `target/` | Cargo build outputs, `target/vendor-gen/` generated reference C++ files, and staged `data/` next to binaries |

---

## 2. Crate Architecture & Roles

### 2.1 Core, Protocol & World Data
| Crate | Package Name | Role |
| --- | --- | --- |
| `crates/shared` | `renet-shared` | Port of DDNet `src/base/str.cpp` (C-string, UTF-8, truncation/sanitizing helpers) and `src/engine/shared` primitives (packer, Huffman compression, checksums) |
| `crates/protocol` | `renet-protocol` | Generated 0.6/DDNet & 0.7 network protocol messages, snapshot objects, UUID messages, and `g_pData` content tables |
| `crates/snapshot` | `renet-snapshot` | Snapshot items, delta compression, snapshot storage, and snapshot builder (`engine/shared/snapshot`) |
| `crates/map` | `renet-map` | Datafile container reader/writer, map items/layers loader, and map collision (`game/collision`, `engine/shared/datafile`) |
| `crates/demo` | `renet-demo` | Demo recording, playback, slicing, and ghost file handling (`engine/shared/demo`, `engine/client/ghost`) |
| `crates/net` | `renet-net` | Client UDP networking, packet chunks, connection state machine, STUN, and DNS host lookup (`base/net`, `engine/shared/network*`) |
| `crates/console` | `renet-console` | Command console, config variables, binds, and line reader (`engine/shared/console`, `config`, `linereader`); optional `parity` feature |

### 2.2 Graphics, Audio, Video & Windowing
| Crate | Package Name | Role |
| --- | --- | --- |
| `crates/image` | `renet-image` | Image structures, color/pixel manipulation, and PNG load/save (`CImageInfo`, `image_manipulation`, `image_loader`) |
| `crates/graphics` | `renet-graphics` | Graphics command-buffer frontend (`CGraphics_Threaded`), `Backend` trait, GPU capabilities/list types, and primitive batching |
| `crates/backend-gl` | `renet-backend-gl` | Pure-Rust OpenGL 3.3 backend (`CCommandProcessorFragment_OpenGL3_3` + GLSL compiler/preprocessor) using `glow` |
| `crates/backend-vulkan` | `renet-backend-vulkan` | Vulkan graphics backend compiling DDNet's Vulkan fragment C++ (`cpp/`) and GLSL->SPIR-V shaders (`shaders/`) |
| `crates/sdl` | `renet-sdl` | SDL2 windowing, OpenGL context creation, Vulkan surface/extension glue, Android JNI/asset unpack helpers (`android.rs`), and input handling (`backend_sdl`, `input`) |
| `crates/text` | `renet-text` | FreeType font loading (`fonts/index.json`), glyph atlas packing, and text layout/containers (`CTextRender`) |
| `crates/render` | `renet-render` | Map renderer (`render_map`, `render_layer`, envelopes) and shared tee/particle/entity render tools (`game/client/render`) |
| `crates/sound` | `renet-sound` | Audio mixer, positional voices, Opus/WavPack decoding, and SDL audio output (`engine/client/sound`); optional `cpp-parity` & `videorecorder` features |
| `crates/video` | `renet-video` | Demo-to-MP4 video/audio recorder via FFmpeg (`engine/client/video`, `src/ffmpeg.c`) |

### 2.3 Client Engine, Game Logic & UI
| Crate | Package Name | Role |
| --- | --- | --- |
| `crates/engine` | `renet-engine` | Client engine services: `Storage` (paths, config/asset I/O), `Jobs`, `Http` (curl), JSON (`serde_json` wrapper), server info, server browser, friends, favorites |
| `crates/client` | `renet-client` | Core engine client loop (`engine/client/client.cpp`): server connection, map download, snapshots, demo/rcon integration; also builds `renet-engine-stub` |
| `crates/game` | `renet-game` | Shared game physics (`gamecore`), tuning parameters, DDRace teams, and client-side prediction world |
| `crates/ui` | `renet-ui` | Immediate-mode UI framework (`CUi`, `CUIRect`, `CScrollRegion`, `CListBox`, `CLineInput`, tooltips, built-in popups); optional `parity` feature |
| `crates/editor` | `renet-editor` | In-game map editor (`game/editor`): layers, tiles, quads, envelopes, brushes, automap, file browser, embedded local server runner |
| `crates/gameclient` | `renet-gameclient` | Top-level game client (`game/client/gameclient.cpp`), HUD, menus, scoreboard, chat, camera, YAML localization loader, desktop **`renet`** binary, and Android `librenet.so` (`SDL_main`) `cdylib` |

### 2.4 Server & Build Infrastructure
| Crate | Package Name | Role |
| --- | --- | --- |
| `crates/ddnet-resources` | `renet-ddnet-resources` | Build-time resource manager: clones pinned DDNet commit into `build/ddnet-resources/`, writes `build/res.json`, and generates reference C++ outputs in `target/vendor-gen/` |
| `crates/server` | `renet-server` | Wraps upstream DDNet's CMake build (`game-server` target) to compile and stage **`DDNet-Server`** (`DDNet-Server.exe` on Windows, `libDDNet-Server.so` on Android) alongside its runtime `data/` |

### 2.5 Differential Parity Test Crates (`publish = false`)
These crates compile original DDNet C++ components from `build/ddnet-resources/src/` via `cc` and assert identical behavior against the Rust ports:

| Crate | Package Name | Target Under Test |
| --- | --- | --- |
| `crates/parity` | `renet-parity` | Snapshot, map, game physics, demo, net, engine, client, and gameclient parity |
| `crates/backend-gl-parity` | `renet-backend-gl-parity` | `renet-backend-gl` vs original OpenGL 3.3 C++ backend (offscreen GLX/Xvfb + GL call trace & pixel diff) |
| `crates/graphics-parity` | `renet-graphics-parity` | `renet-graphics` vs `CGraphics_Threaded` |
| `crates/image-parity` | `renet-image-parity` | `renet-image` vs `image.cpp` / `image_manipulation.cpp` / `image_loader.cpp` |
| `crates/render-parity` | `renet-render-parity` | `renet-render` vs `game/map/*.cpp` + `game/client/render*.cpp` |
| `crates/text-parity` | `renet-text-parity` | `renet-text` vs `CTextRender` |

---

## 3. High-Level Dependency Flow

```text
renet-ddnet-resources (build/ddnet-resources + build/res.json)
  |
  +---> renet-server ----------------------> DDNet-Server / DDNet-Server.exe
  |
  +---> renet-backend-vulkan, renet-sdl, renet-sound, renet-video
          |
          v
renet-shared -> renet-protocol -> renet-snapshot / renet-map / renet-net
                                                        |
        +-----------------------------------------------+-----------------------+
        v                                               v                       v
  renet-image -> renet-graphics -> {renet-backend-gl, renet-backend-vulkan}   renet-console
                       |                        |                               |
                       v                        v                               v
                  renet-text -> renet-render -> renet-sdl               renet-engine -> renet-client
                                       |                                        |
                                       +----> renet-ui ----+---> renet-editor --+--> renet-gameclient (`renet`)
                                                           |
                                                      renet-game
```
