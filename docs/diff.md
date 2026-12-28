# User-Facing Differences from DDNet

This document tracks visible differences between ReNet and the original DDNet client.

1. **Graphics backends: Vulkan and OpenGL 3.3 only**
   - In Graphics Settings (and backend selection), ReNet provides only **Vulkan** (default) and **OpenGL 3.3** (`GRAPHICS_DRIVER_AGE_TYPE_MODERN`).
   - Legacy OpenGL backends from upstream DDNet (such as OpenGL 2.0, OpenGL 1.x, and OpenGL ES) are not included.

2. **Socket QoS defaults and console commands (`net_iptos`, `net_tclass`)**
   - UDP sockets default to `0` (best effort) for both IPv4 `IP_TOS` and IPv6 `IPV6_TCLASS` instead of `0xB8` (DSCP EF).
   - Added two client console commands accepting decimal values (`0..=255`, default `0`; call with no arguments to print the current value); non-zero values are persisted to `settings_ddnet.cfg` on config save:
     - `net_iptos [value]` — gets or sets IPv4 `IP_TOS` on client UDP sockets.
     - `net_tclass [value]` — gets or sets IPv6 `IPV6_TCLASS` on client UDP sockets (applied on non-Windows platforms).

3. **Android build (`de.shareui.renet`, Vulkan-only)**
   - Targets `aarch64-linux-android` (`arm64-v8a`, API 24+) under application ID `de.shareui.renet` and app name `ReNet`, with Kotlin `ClientActivity` and `ServerService` wrappers (`librenet.so` + `libDDNet-Server.so`).
   - Uses **Vulkan** exclusively on Android (no OpenGL ES fallback); the Renderer and Window Mode dropdowns are hidden in Graphics Settings on Android.
   - Supports Android resolution scaling via `SurfaceHolder.setFixedSize` (percentage scales plus `16:9`, `16:10`, and `4:3` presets alongside native resolution) with View-normalized touch coordinates, and switches hardware display refresh rates via `Display.getSupportedModes()`, `preferredDisplayModeId`, and `Surface.setFrameRate` (prioritizing the highest supported hardware refresh rate by default).
   - Loads system CA certificates from `/apex/com.android.conscrypt/cacerts` and `/system/etc/security/cacerts` into memory for `libcurl` (`CURLOPT_CAINFO_BLOB`) because `openssl-src` builds OpenSSL with `no-stdio` on Android.
   - Hides UI pointer cursor rendering on mobile targets (`android` / `ios`) and hides the **Cursors** tab in **Settings -> Assets** on Android.

4. **Custom Audio, Cursor, and Arrow assets with live in-game reload**
   - `Storage` automatically creates `assets/audio/`, `assets/cursors/`, and `assets/arrows/` in the user save directory (`TYPE_SAVE`) if missing.
   - Default audio (`data/audio/`), UI cursor (`data/gui_cursor.png`), and direction arrow (`data/arrow.png`) remain in their original locations and appear as `Default` in the **Assets** settings tabs (`Audio`, `Cursors`, `Arrows`; on Android the **Cursors** tab is hidden).
   - `assets/audio/<folder name>/` supports custom `.wv` and `.opus` files matching upstream audio filenames (falling back per-file to default `audio/`). `assets/cursors/` and `assets/arrows/` support `<name>.png` or `<name>/gui_cursor.png` / `<name>/arrow.png`.
   - Added saved console commands (`cl_asset_audio`, `cl_asset_cursors`, `cl_asset_arrows`) and `reload_assets`, plus full live in-game reloading when selecting or clicking Reload (`F5` / `Ctrl+R`) in **Settings -> Assets**.

5. **Mobile asset import button and Export / Delete context popup (`Settings -> Assets`)**
   - On Android, **Settings -> Assets** replaces the desktop `Assets directory` button with an **Import texture** button (system document picker supporting `.png` files and `.zip` archives for sounds, with a live import progress bar).
   - Holding a texture/asset tile on mobile opens an **Export / Delete** context popup (`Export` shares the file or zipped directory via Android `FileProvider`; `Delete` removes user-added assets from `TYPE_SAVE`, also available on desktop via hold/right-click).

6. **No default sprite fallback on transparent custom asset cells**
   - In custom sprite sheets (`game`, `emoticons`, `particles`, `hud`, `extras`), fully transparent sprite cells stay transparent instead of falling back to the default `data/*.png` sprite.

7. **Address-only copy button in in-game Server Info**
   - In the in-game pause/server info menu (`RenderServerInfo`), a `Copy` icon button is placed next to `Address: <address>` to copy only the server address (`info.address`) to the clipboard.

8. **LAN discovery loopback fallback & deduplication**
   - When sending UDP packets with `NETTYPE_LINK_BROADCAST`, `UdpNetSocket::send` also sends a copy to loopback (`127.0.0.1` for IPv4, `::1` for IPv6) so local servers on the same machine remain visible in the LAN browser even when routers/hotspots/AP-isolation or offline hosts drop broadcast/link-local multicast traffic.
   - `ServerBrowser::on_server_info_update` deduplicates `TYPE_LAN` responses from the same port and server identity when at least one response address is loopback.

9. **Modifier and `modifier+key` completion in console (`bind`, `binds`, `unbind`)**
   - `possible_keys` suggests modifier prefixes (`ctrl+`, `shift+`, `alt+`, `gui+`) alongside key names, and after typing `<modifier>+` (or chained non-duplicate modifiers such as `shift+ctrl+`) suggests remaining modifiers and matching keys with that prefix.

10. **Instant opening and sequential background loading in `Settings -> Assets`**
    - Opening or reloading **Settings -> Assets** only scans asset names immediately instead of synchronously decoding all preview PNGs on the UI thread; preview textures decode sequentially in the background via `JobPool` (prioritizing items matching the active search filter) and upload one-by-one, displaying a progress spinner on unloaded tiles and a loading status indicator with count and progress bar in the bottom bar.

11. **No upstream DDNet version update check or start menu banner**
    - `Client::load_ddnet_info` does not parse `"version"` from `ddnet-info.json` or compare it against `GAME_RELEASE_VERSION`, and the start menu does not render the `"DDNet <version> is out!"` notice or `Download` (`https://ddnet.org/downloads/`) button. ReNet update checking will be connected separately later.
