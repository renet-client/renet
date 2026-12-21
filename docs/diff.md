# User-Facing Differences from DDNet

This document tracks visible differences between ReNet and the original DDNet client.

1. **Graphics backends: Vulkan and OpenGL 3.3 only**
   - In Graphics Settings (and backend selection), ReNet provides only **Vulkan** (default) and **OpenGL 3.3** (`GRAPHICS_DRIVER_AGE_TYPE_MODERN`).
   - Legacy OpenGL backends from upstream DDNet (such as OpenGL 2.0, OpenGL 1.x, and OpenGL ES) are not included.

2. **Socket QoS defaults and console commands (`net_iptos`, `net_tclass`)**
   - UDP sockets default to `0` (best effort) for both IPv4 `IP_TOS` and IPv6 `IPV6_TCLASS` instead of `0xB8` (DSCP EF).
   - Added two client console commands accepting decimal values (`0..=255`, default `0`; call with no arguments to print the current value):
     - `net_iptos [value]` — gets or sets IPv4 `IP_TOS` on client UDP sockets.
     - `net_tclass [value]` — gets or sets IPv6 `IPV6_TCLASS` on client UDP sockets (applied on non-Windows platforms).

3. **Android build (`de.shareui.renet`, Vulkan-only)**
   - Targets `aarch64-linux-android` (`arm64-v8a`, API 24+) under application ID `de.shareui.renet` and app name `ReNet`, with Kotlin `ClientActivity` and `ServerService` wrappers (`librenet.so` + `libDDNet-Server.so`).
   - Uses **Vulkan** exclusively on Android (no OpenGL ES fallback); the Renderer dropdown is hidden in Graphics Settings on Android.

4. **Custom Audio, Cursor, and Arrow assets with live in-game reload**
   - `Storage` automatically creates `assets/audio/`, `assets/cursors/`, and `assets/arrows/` in the user save directory (`TYPE_SAVE`) if missing.
   - Default audio (`data/audio/`), UI cursor (`data/gui_cursor.png`), and direction arrow (`data/arrow.png`) remain in their original locations and appear as `Default` in the **Assets** settings tabs (`Audio`, `Cursors`, `Arrows`).
   - `assets/audio/<folder name>/` supports custom `.wv` and `.opus` files matching upstream audio filenames (falling back per-file to default `audio/`). `assets/cursors/` and `assets/arrows/` support `<name>.png` or `<name>/gui_cursor.png` / `<name>/arrow.png`.
   - Added saved console commands (`cl_asset_audio`, `cl_asset_cursors`, `cl_asset_arrows`) and `reload_assets`, plus full live in-game reloading when selecting or clicking Reload (`F5` / `Ctrl+R`) in **Settings -> Assets**.
   - On Android, **Settings -> Assets** replaces `Assets directory` with **Import texture** (document picker supporting `.png` and `.zip` archives with a live import progress bar; desktop keeps `Assets directory`). Holding a texture tile (or right-clicking on desktop) opens a styled context menu with **Export** (Android share sheet via `FileProvider`, zipping directory assets) and **Delete** (for user-added assets in `TYPE_SAVE`).

5. **No default sprite fallback on transparent custom asset cells**
   - In custom sprite sheets (`game`, `emoticons`, `particles`, `hud`, `extras`), fully transparent sprite cells stay transparent instead of falling back to the default `data/*.png` sprite.

6. **Address-only copy button in in-game Server Info**
   - In the in-game pause/server info menu (`RenderServerInfo`), a `Copy` icon button is placed next to `Address: <address>` to copy only the server address (`info.address`) to the clipboard.
