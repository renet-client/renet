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
