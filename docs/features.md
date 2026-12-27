# ReNet Extented Features

All extended settings are available in **Settings → Extented** and organized into four tabs: **Visuals**, **QoL**, **Bind wheel**, and **Network & Input**. Additional key binds live in **Settings → Controls → ReNet Extented**.

## Visuals

### Font

- Choose from additional bundled fonts or open the custom fonts folder directly from the menu to add your own.
- Font changes apply immediately without restarting the client.
- Adjust the global interface and HUD font size from `70%` to `150%`.
- View a compact live font preview showing English text, symbols, and a sample in your currently selected client language.

### Tee & Hammer

- **Hammer mode**: keep standard hammer behavior, rotate the hammer toward your cursor, or rotate it with gun-style recoil and hand rendering.
- **White feet**: draw custom-colored tee feet using crisp white foot textures.
- **Keep skin when frozen**: display players' actual skins instead of forcing the ninja skin while frozen, with an optional **Show selected weapon** toggle to display each frozen tee's selected weapon instead of hiding weapons, plus a **Frozen skin filter** (**Off**, **Darken**, **Ice tint**, **Desaturate**, or **Pulse**), adjustable **Filter intensity**, custom **Frozen skin tint** color, and **Tint frozen feet**.
- **Frozen hammer hold icon**: show a small hammer texture beside frozen players who are holding hammer attack, with configurable **Frozen hammer scope** (**All**, **Teammates**, or **Own**), **Frozen hammer size**, and **Frozen hammer alpha**.

### Hammer hit

Replaces the standard hammer hit effect with custom animated effects:

- Choose from 6 visual styles: **Shockwave Nova**, **Magic Circle**, **Particle Burst**, **Blackhole Implosion**, **Directional Slash** (aligned to the strike direction), and **New Year** (scattering vector snowflakes and frost sparkles).
- Pick the effect color from your tee color, the hit player's color, or a custom color.
- Adjust the effect size (`50%` to `200%`).

### Jump height

Shows a vertical indicator from your tee up to its maximum jump apex so you can judge jump clearance before jumping.

- Customize the line color, thickness, and opacity.
- Optionally stop the indicator at overhead ceilings instead of showing full physical jump height.
- Optionally hide the indicator when you have no air/double jump left.
- Can also be toggled or held via the **Show jump height** key bind.

> [!NOTE]
> Some servers or communities disallow jump height indicators. Only enable this feature where it is allowed.

### Nameplates

- **Ping indicator**: display player latency next to nameplates as a colored **Circle**, **Numbers** (`ms`, with an optional **Hide "ms" suffix** toggle to show digits only), or mobile-style **Signal** bars, placed on either the **Left** or **Right** of the name.
- **Country flags**: show each player's country flag next to their nameplate when a non-default country is set.
- **Show "in menu" status icon**: renders a small white settings gear icon above players who currently have a menu open.
- **Hide my "in menu" status**: prevents sending your own in-menu status flag to other players while keeping your menu controls unaffected.
- **Show map finish status**: renders a green finish flag beside a player's nickname on their nameplate when they already have a map record.
- **Dim overlapping names in spec**: while spectating and hovering close to a tee, dims other overlapping nameplates so the hovered player's name stays readable.

### Menu

- **Use main tee skin as cursor**: replaces the default menu arrow cursor with your main tee skin, centered where the cursor points.
- **Hover animation**: smoothly animates hover highlights and press feedback across menu items and buttons.
- **Settings animation**: smoothly animates hover, press, active tab highlights, and tab switches in Settings.
- **Other animations**: animates main menu opening, dropdown selector open/close transitions, dialogs and popups, checkbox toggles and reset buttons, text input focus/caret movement/typing, and slider movement.
- **UI sounds**: enables interface sound feedback (`hover`, `activate`, `adjust`, `open`, `close`, `enable`, `disable`, `focus`, `tab`), revealing individual selectors for **Hover**, **Button**, **Checkbox**, **Slider**, **Menu open**, **Menu close**, **Text input**, and **Tab** (each selectable as **No sound** or any bundled English clip name with instant preview).

### Pet

Renders a local companion pet tee that follows your movement smoothly in-game:

- Toggle **Show the pet** and customize **Pet skin**, **Pet size** (`10–500%`), and **Pet opacity** (`10–100%`).

### Identity hide

Locally conceals your player identity on screen without changing data sent to the server:

- **Apply to dummy**: extends local identity hiding to your dummy as well.
- **Hide nickname everywhere**: replaces occurrences of your nickname across nameplates, HUD, scoreboard, spectator menu, chat, and info messages with a customizable **Replacement alias**.
- **Decolorize & default tee**: locally displays your tee with the `default` skin colored white.
- **Hide own messages**: hides your own chat messages locally.
- **Hide clan, flag & eyes**: hides your clan name and country flag and forces normal tee eyes locally.

### Camera

- **Camera drift**: smoothly drifts the camera toward velocity/movement direction with adjustable **Drift amount**, **Drift smoothness**, and **Reverse drift**.
- **Dynamic FOV**: dynamically scales camera zoom according to speed with adjustable **Dynamic FOV amount** and **Dynamic FOV smoothness** without altering your base zoom level.
- **Smooth freeview camera**: applies smooth easing to freeview spectator/demo camera movement with configurable **Freeview smoothness**.
- **Smooth spectator target transition**: smoothly glides the camera (and zoom) without abrupt snaps when switching spectator targets, toggling between freeview, player-follow, and multi-view modes, or entering and exiting spectate mode, with an adjustable **Transition smoothness** slider.
- **Smooth camera on death**: holds the camera at your death position while dead and smoothly glides to your respawn point when you respawn, with an adjustable **Death transition smoothness** slider.
- **Smooth dummy switch**: smoothly glides the camera when switching between your main tee and dummy, with an adjustable **Dummy transition smoothness** slider.
- **Smooth zoom**: smoothly eases camera zoom transitions toward each zoom step without shrinking the step size, with an adjustable **Zoom smoothness** slider.
- **Instant zoom reverse**: snaps zoom velocity cleanly when reversing zoom direction.

### Floating chat

Displays sent chat messages in rounded rectangles directly above each player's nameplate (or tee, enabled by default):

- **Colors & filters**: preserves normal, team, mention/highlight, and incoming whisper colors and respects your client chat filters.
- **Stacking & lifetime**: configure the **Message duration** (defaulting to `4 s`), **Max messages per player** (defaulting to `2`, smoothly fading out the oldest when exceeded), and bubble **Animation** (**Slide & fade**, **Fade**, **Pop & slide**, or **Off**).
- **Show above self** (enabled by default): displays your own sent messages and a dimmed live typing preview above your tee (`All:` / `Team:` while the input is empty, switching to your typed text with typing/erase animations and `!t` translation support, and morphing smoothly into the sent bubble when submitted).
- **Replace typing emote with status**: hides the default chatting emoticon for all players and shows a **Typing...** status bubble with animated dots above chatting players (with an **Animation only** option to display just the three animated dots without text), smoothly expanding into their sent message when submitted or fading out if cancelled.
- **Appearance**: customize **Max width**, **Font size**, **Padding**, **Corner rounding**, **Gap**, **Vertical offset**, **Background color**, **Background opacity** (default `40%`), **Text opacity**, and **Typing preview opacity**.

### Mention bubbles

Displays incoming chat mentions and whispers as compact stacked on-screen bubbles (up to 4 at once) with each sender's tee portrait, colored name, and truncated message preview:

- **Disable when visible in floating chat** (enabled by default): automatically hides the on-screen mention bubble when **Floating chat** is enabled and the sender's floating bubble is already visible on screen.
- Configure **Bubble font size**, **Bubble horizontal position**, **Bubble vertical position**, and **Bubble disappear time** (`1–15 s`).

### HUD

- **Weapon bar switch animation**: animates the HUD weapon bar with smooth spring scaling, bounce on switching active weapons, fade transitions, and horizontal sliding on pickup or drop (**Off**, **Reduced**, or **Full**).
- **Notify when last alive**: displays a rounded HUD bubble when only one unfrozen player remains in your team (defaulting to centered below the race timer, or in the timer's place when the timer is hidden). Configure **If another player is unfrozen** (enabled by default), **Only in team**, **Ignore dummy** (excludes your connected dummy from team counts so playing alone with your dummy never triggers it), custom **Text**, **Font size**, **Text color**, **Background color** and **Background opacity**, plus **Horizontal offset** and **Vertical offset**.

### Emote wheel

- Adjust the opening and closing animation speed (`0–1000 ms`, or turn animation off).
- Switch between **Standard** opening and clockwise **One by one** animation.
- Enable **Enlarge on hover** to scale and nudge the hovered emote, with a separate **Hover animation speed** slider.

### Hook wheel

Shows a compact countdown ring between a hooked player and the player hooking them so you can see exactly how much hook time remains:

- Toggle **Show for other players** in addition to your own hook.
- Enable **Smooth position animation** with adjustable **Smoothness** so the wheel trails hook movement smoothly instead of snapping rigidly, plus **Wheel glow and pulse effects** (halo glow, urgent pulse near release, and grab/release ripples).
- Choose the **Endless hook style** (**Infinity** symbol or flowing **Rainbow ring**).
- Customize **Wheel size**, **Base color**, **Warning color**, and **Urgent color**.

### Freeze timer

Displays the remaining freeze duration as a `0.00` second counter directly beneath each freeze bar:

- Adjust **Timer font size** (`7–22 px`).
- Enable **Colorize by landing safety** to predict what happens if the frozen player is released at the current moment:
  - **Safe color** (green): enough vertical clearance (`Safe height (tiles)`, default `3`) or **Green over safe surface** when a solid floor lies cleanly below.
  - **Warning color** (orange): tight clearance (`Warning height (tiles)`, default `1`) above floor or hazard.
  - **Danger color** (red): releasing now would immediately fall into freeze, death, or evil teleport tiles.

### Detailed votes

- **Voter count**: adds a compact bar right below the vote panel showing green `yes` votes on the left, `unvoted / total` in the center, and red `no` votes on the right.
- **Enhanced vote bar**: makes the vote progress bar taller and clearer with a darker track and `yes` / `no` percentages shown inside the filled sides when space allows.

### Frozen tees

Displays a live HUD panel showing players as frozen or active tee portraits:

- Choose between **Horizontal**, **Vertical left**, or **Vertical right** layouts.
- Show player skins or clean silhouettes, and optionally filter to **Only in team**.
- Show an optional counter (`Off`, `Alive / Total`, or `Frozen / Total`) and adjust portrait size and maximum rows/columns.

### Tile outlines

Highlights map tiles with crisp colored borders so freeze, kill, and teleport boundaries are easier to read:

- Toggle outlines independently for **Solid**, **Freeze**, **Unfreeze**, **Kill**, and **Tele** tiles.
- Customize border width and color (with transparency) for each tile type.
- Optionally show outlines **Only in entities** mode.

### RGB colors

Applies animated color effects to **Tees**, **Weapons**, **Hook**, and optionally **Other players**:

- Choose from **Rainbow**, **Pulse**, **Darkness**, and **Random** modes.
- Adjust the color cycling speed.

### Tee tail

Draws smooth motion trails behind your tee (and optionally **Other players**):

- Choose from 7 trail styles: **Simple**, **Sparkle pixels**, **Neon glow**, **Helix** (`2–4` strands), **Plasma orbs**, **New Year** (leaving spinning vector snowflakes along your path), and **Constellation** (animating twinkling stars connected by glowing constellation lines), with density, particle size, spread, and animation speed controls on particle styles.
- Color the trail using a **Solid** custom color, **Tee color**, **RGB**, or **Speed**-based coloring.
- Customize trail width, length, opacity, **Fade**, and **Taper**.

### Cursor draw

Draw freehand notes or paths directly in the game world background at your cursor:

- Customize brush color, stroke width, optional auto-fade timer, and maximum stored strokes.
- Use the **Clear** button in settings or bind **Draw at cursor**, **Erase cursor drawings**, and **Clear cursor drawings** in **Controls**.

### Player indicators

Draws directional markers (circles or mini tees) around your camera/player pointing toward other players:

- Filter targets with **Freeze only**, **Team only**, and **Hide visible** (hide players already on screen).
- Configure separate colors for **Alive**, **Freeze**, and **Saving** states, plus indicator size, opacity, and distance-based offset scaling.
- Optional **Smooth animations**, **Indicator trail**, and **Event reactions** (pulses when players unfreeze, get hit, or are saving).

### Gradient

Applies smooth animated color gradients to player nicknames and clan tags across nameplates, the scoreboard, and HUD indicators (flag carriers, top ranks, and spectator targets):

- **Nickname gradient** and **Clan gradient** toggles, plus **Target** (**Own**, **Others**, or **All**).
- Choose from 3 **Mode** options: **Skin** (uses tee body and feet colors), **Custom** (pick 2–4 custom colors with **Color count**), or **Rainbow**.
- Adjust **Animate speed** (`0–100%`, or `0%` for a static gradient).

### 3D Particles

Renders floating 3D wireframe particles in the game world and optionally in menus:

- Choose **Particle type**: **Cube**, **Heart**, **Snowflake**, or **Mixed**.
- Choose **Color mode** (**Custom** or **Random**), customize **Color**, and toggle **Glow**.
- Adjust **Size**, **Speed**, **Depth**, **Density**, **Opacity**, **Push radius**, and **Push strength**, plus toggle **Particles collide**.
- Choose **In-game reaction** (**Tee**, **Cursor**, **Tee & Cursor**, or **Off**) to control what physically pushes particles in the game world, and toggle **Cursor physics** to enable or disable pushing particles with the cursor across both menus and the game world.
- Toggle **Only when entities are shown** (enabled by default so world particles appear when entity overlays are active) and **Show in menu**.

### Weapon Lasers

Replaces standard Rifle Laser and Shotgun laser beams with stylized animated beams, rings, and impact effects:

- Enable and configure **Laser** and **Shotgun** independently, with a live preview in **Settings → Extented → Visuals**.
- For each weapon, choose **Mode** (**Classic**, **Prism**, **Pulse**, or **Crystal**), adjust **Power** (`0–100%`), and customize beam **Color**.

### Motion Blur

Applies an adjustable screen-space persistence trail to fast camera and world motion on both OpenGL and Vulkan renderers:

- Toggle **Enable** and adjust **Blur strength** (`0–95%`, defaulting to `10%`).

### Color correction

Applies real-time full-screen color grading across both OpenGL and Vulkan renderers:

- Choose a **Preset** (**Standard**, **Night**, **Cinema**, **Monochrome**, **Noir**, **High Contrast**, **Vibrant**, **Gloomy**, **Warm**, **Cool**, or **Manual**) and adjust **Intensity** (`0–100%`).
- When **Manual** is selected, fine-tune **Brightness**, **Contrast**, **Saturation**, **Vibrance**, **Temperature**, **Tint**, and **Gamma** individually.
- Enable **Adaptive time-of-day colors** with adjustable **Adaptive strength** (`0–100%`) to shift warmth and brightness subtly throughout the day based on your local system clock.

### Color blindness

Compensates screen colors so players with color vision deficiencies can distinguish elements closer to the original palette, supporting multiple simultaneous conditions with individual **Degree** (`10–100%`) sliders:

- **Anomalous trichromacy**: **Protanomaly**, **Deuteranomaly**, and **Tritanomaly** (cone-contrast opponent redistribution).
- **Dichromacy**: **Protanopia**, **Deuteranopia**, and **Tritanopia** (Daltonization error projection onto remaining sensitive cones, plus red luminance separation for protanopia).
- **Monochromacy**: **Rod monochromacy** (red-luminance restoration, hue-contrast encoding, and glare peak limiting) and **Blue cone monochromacy** (S-cone/rod opponent contrast boosting and glare peak limiting).
- **Acquired deficiencies**: **Verriest I** (red-green plus scotopic compensation), **Verriest II** (red-green compensation with preserved luminosity curve), and **Verriest III** (blue-yellow S-cone compensation with optical yellowing correction).

### Pistol FX

- **Pistol recoil**: adds punchy pistol kickback and upward barrel flip recoil when firing the pistol with an adjustable **Recoil strength** slider (`25–250%`).
- **Muzzle smoke**: emits wispy smoke puffs from the pistol barrel on each shot.
- **Shell casings**: ejects spinning brass shell casings that tumble with gravity and bounce lightly off solid tiles.

### Elastic tee on hit

Deforms tees with a short spring squash-and-stretch wobble when hit by a hammer:

- Configure **Elasticity** (`20–200%`) to control how strongly the tee compresses and rebounds.

### Jump shockwave

Renders a translucent refractive shockwave ripple when jumping from the ground that expands and blurs space across roughly two tiles:

- Toggle **Other players** to show jump shockwaves for other tees in addition to your own.
- Adjust **Wave radius (0.1 tiles)** (`1.0–4.5` tiles) and **Distortion strength** (`10–200%`).

### Hook glow

Renders a luminous multi-layer glow along active hook chains and highlights the hook head texture:

- Switch **Show for** between **Own** and **All** hooks.
- Choose **Color mode** (**Solid**, **Tee color**, **RGB**, or **Speed**) matching tee trails, with custom **Glow color** or **RGB speed** controls plus **Thickness** (default `3`) and **Glow intensity** (default `70%`) sliders.

### Screen stretch

Stretches the viewport aspect ratio while keeping your native display resolution and crisp pixel clarity intact (explained in the section's `?` help popup):

- Choose an **Aspect ratio** preset (**Off**, **16:9**, **16:10**, **4:3**, **5:4**, **21:9**, **1:1**, or **Custom** with a **Custom ratio** slider).
- Independently toggle **Apply to world** (checked by default), **Apply to HUD**, and **Apply to menus**.

## QoL

### Misc

- **Hide join info**: hides the automatic MOTD popup when joining a server (you can still view server info from the menu).
- **Always show cursor in TAB**: automatically unlocks the cursor whenever you open the scoreboard.
- **Select hammer on connect**: automatically switches to Hammer when connecting to a server.
- **Hide my chatting status**: hides your outgoing chatting status flag from other players while keeping local chat input controls active, with an optional **Only when typing /c or /w** sub-option to keep your normal chatting status visible until `/c` or `/w` is entered in the chat input line.
- **Unpause/unspec on position change**: automatically leaves pause or spectator mode when your tee's server coordinates change (for example, when pushed or moved by others), with an optional **Only if player is frozen** filter.
- **Close chat on position change**: automatically closes open chat input (preserving drafts if **Save chat draft** is enabled) when your tee's server coordinates shift, with an optional **Only if player is frozen** filter.
- **Close pause menu on position change**: automatically closes the in-game pause menu when your tee's server coordinates shift, with an optional **Only if player is frozen** filter.
- **Show muted icon in TAB**: displays a red muted icon next to the nicknames of players you have muted in the scoreboard.
- **Log muted player messages in console**: logs messages sent by muted players to the client console while keeping them hidden from the in-game chat.
- **Death on touching freeze**: automatically kills/resets your tee when frozen, with an **If tee has fallen** sub-option to trigger only when frozen while on solid ground.

### Accidental press protection

- **Block pause in midair**: blocks `/pause` and `/spec` commands whenever your tee is not on the ground (does not block unpausing or exiting spectator mode; standing on top of other players is treated as a surface by default), with independent options to **Allow when hooked to wall**, **Allow when solid surface below** (hookable or unhookable solid blocks directly beneath your tee with no freeze/death obstacles in the way), **Allow when frozen** (permits pausing/spectating even in midair while your tee is frozen), **Disallow on players** (blocks pausing/spectating while standing on one or more players), and **Notify in notification center** (shown when **Notification center** is enabled).
- **Block chat in midair**: blocks opening chat input while your tee is not on the ground (standing on other players is allowed by default), with its own **Allow when hooked to wall**, **Allow when solid surface below**, **Allow when frozen**, **Disallow on players**, and **Notify in notification center** options.

### Voting

- **Keep failed vote reason**: restores the entered vote reason inside the server control menu if the server rejects calling the vote.
- **Vote queue**: lets you queue a vote from the call-vote menu or console while another vote is already running, displays a **Queued vote** panel under the active vote HUD, and allows cancelling via the menu button or key bind.
- **Auto vote F4 when far**: automatically votes no (`F4`) on server option change votes (ignoring ban, kick, mute, pause, and move votes, as well as votes called by yourself, your dummy, friends, or teammates) once your race time reaches **Minimum race time** (default `10 min`), with optional **Tag vote caller** and customizable **Chat message** (default `far %t race time f4 pls`, where `%t` expands to `hh:mm:ss`).

### Desktop notifications

Displays operating-system desktop notifications when the game window is inactive:

- Separate toggles for the standard triggers (all enabled by default): **Chat mention / highlight**, **Vote started (RCON)**, and **Server & mod alerts**.
- Optional event triggers (off by default): **Tee hooked** (another player hooks your tee), **Position changed** (your server coordinates change in any state while the window is inactive), **Local finish** (your tee finishes a run), **Friend joined** (works independently of the in-game notification center), and **Tee froze alone on screen** (a tee visible on screen falls into freeze and no other unfrozen tees remain on screen).

### Auto replies

Automatically replies in chat (tagging the sender, or whispering back on incoming whispers) when another player mentions or whispers you:

- **Auto-reply when window is minimized**: sends a customizable reply (default `Im tabbed out now`) when you are mentioned while the game window is inactive.
- **Auto-reply to muted player**: sends a customizable reply (default `Iv been muted u`) when a player you have muted mentions or whispers you, taking priority over the minimized-window reply.
- Replies follow the incoming chat channel (global chat, team chat, or whisper) and include per-player cooldown protection to prevent spam.

### Chat filter

Censors words loaded from `renet_bannedwords.txt` inside your user configuration directory (where your client settings are stored, not next to the binary):

- Create `renet_bannedwords.txt` in the user config folder (the exact path and **Open folder** / **Reload** buttons are shown directly in the **Chat filter** section) and list banned words separated by commas (for example: `word1, word2, word3`).
- Matching words are replaced character-by-character using either `*` or `#`.
- Configure **Whole words only** (enabled by default), **Filter console**, **Filter server messages**, and **Filter sender names**.

### Notification center

Displays animated toast notifications in the top-right corner while connected to a server:

- **Event toggles** (available once enabled):
  - **Finish messages** (enabled by default): displays race finishes and personal records in the notification center and disables the default **Show finish messages** option in **Appearance** until turned back off.
  - **Death & kill messages** (enabled by default): displays kills, deaths, and team deaths in the notification center and disables the default **Show kill messages** option in **Appearance** until turned back off. When either finish or death/kill notifications are turned off, any remaining default top-right messages automatically shift left while overlapped by active notifications.
  - **Friend joined server** and **Friend left server**: notifies you when a friend connects to or disconnects from the server, showing their nickname and tee skin.
  - **Friend died**: sends separate friend-death notifications and hides friends' deaths from the default top-right kill feed (and from **Death & kill messages** so you never get duplicate notifications when both are enabled). When turned off, friends' deaths behave like normal players.
  - **Tee movement while paused**: notifies you when you press **Left**, **Right**, or **Jump** while locally paused or spectating (with a configurable hold threshold defaulting to `500 ms`, repeating every 2 seconds during continuous movement).
  - **Tee moved while paused/spec**: records your tee's position when entering pause or spectate and notifies you whenever external forces (such as another player pushing or hooking your tee) move it to new coordinates, updating the saved position after each move so repeated pushes continue notifying.
  - **Last alive in team**: notifies you once whenever only one unfrozen player remains in your team, with **If another player is unfrozen** (enabled by default), **Only in team**, and **Ignore dummy** (excludes your connected dummy so solo play with your dummy never notifies) filters.
- **Appearance & effects**: toggle icons and tee previews on or off, pick an animation style (**Slide & fade**, **Fade**, **Pop & slide**, or **Off**), toggle the colored category **Accent bar** (**Left** / **Right**) and lifetime **Progress bar** (**Top** / **Bottom**), and customize notification **Duration**, **Max visible**, **Width**, **Font size**, **Corner rounding**, **Vertical offset**, **Gap**, **Background color** / opacity, and **Text color** / opacity.

### Info panel

Replaces the default right-side movement info box with a fully customizable HUD card:

- **9 live metrics**: **Local time**, **Race time**, **FPS**, **Ping**, **Prediction**, **Position**, **Velocity**, **Angle**, and **Zoom**.
- **Interactive preview**: drag rows in settings to reorder them, click any row to configure its options, hover to hide an item, or click `+` chips below the preview to add items back.
- **Icons & labels**: toggle item icons on or off, move icons to the **Left** or **Right** (behind values), switch labels between **Short**, **Full**, and **Hidden**, enable **Group dividers**, and enable **Dynamic colors** (for ping, velocity changes, and low race timer).
- **Style & Layout**: choose **Bottom**, **Center**, or **Top** anchor, vertical offset, width, **Auto-fit width**, font size, corner rounding, background/text/label colors and opacity, and an optional colored **Accent bar**.
- **Per-item formatting**: toggle 12-hour clock, seconds, and UTC timezone offset; choose `Current / Average / Max` FPS; toggle `"ms"` suffixes for ping and prediction; and switch coordinates/velocity between **Single line** and **Separate X/Y**.

### Enhanced chat

Configurable chat improvements with individual switches for every option:

- **Remove `***` prefix from server messages**: hides the leading `*** ` from server system lines for cleaner reading.
- **Remove `—` prefix from echo messages**: hides the leading `— ` from local echo/client messages.
- **Hide client IDs in chat**: hides client ID prefixes inside the chat feed without affecting IDs in the scoreboard, spectator menu, or info panel.
- **Message-type colored bar on left**: draws a thin rounded vertical accent bar along the left edge of each message bubble matching its message type color (system, client, highlight, team, or regular chat), leaving the outer top-left and bottom-left rounded corners visible while merging consecutive messages of the same color into one continuous bar.
- **Gap between bubbles**, **Bubble rounding** & **Bubble opacity**: separates consecutive chat lines into distinct bubbles (`0–6 px` gap), lets you adjust corner rounding (`0–100%`), and lets you override chat bubble background opacity (`0–100%`).
- **Right-click message actions**: unlocks the mouse cursor while chat is open, highlights the hovered/selected bubble, and lets you right-click any bubble for **Copy**, **Translate** (placeholder for upcoming translation), or **Mute** / **Unmute**.
- **Select chat text (`Ctrl+C`)**: drag across chat bubbles with Left Mouse Button to select message text (including player names and IDs) and copy it via `Ctrl+C`, or drag across text inside the chat input line (`Ctrl+C`, `Ctrl+V`, `Ctrl+X`).
- **Multi-select messages**: holding its bound key while chat is open lets you toggle or drag-select multiple bubbles and right-click to run **Copy**, **Translate**, or **Mute** across all selected messages.
- **Player mention picker**: while chat is open, holding your bound key opens a spectator-style player grid showing teams and skins; hovering a player and releasing the key (or clicking) inserts their name into the chat input.
- **Command suggestions on `/`**: typing `/` or `/prefix` opens a navigable list of server commands above the input line that you can browse with **Up**/**Down** arrows, scroll/hover/click with the mouse, or insert via **Tab** / **Enter**, plus shows parameter and description hints while typing arguments.
- **Fix wrong layout in `/commands`**: automatically converts a `/command` typed in the wrong keyboard layout (such as `/еуфь 86` -> `/team 86`) when it matches a server command, leaving command arguments and ordinary chat messages untouched, and shows matching suggestions while typing.
- **Show active keyboard layout**: displays a live layout code badge (such as `EN`, `RU`, `DE`) to the left of the chat prefix (`All:` / `Team:`) and shifts the input line slightly right, updating automatically when you switch OS layouts.
- **Save chat draft**: preserves unfinished message text when closing chat and restores it the next time you open chat until the message is sent; includes **Share between all and team chat** to carry one shared draft across both modes, a **Reset draft after** timer (`0–3600 s`, defaulting to `300 s` / 5 minutes, `0` disables auto-reset), and optional **Notify when draft saved** and **Notify when draft reset** toggles for the notification center.
- **Chat scroll** & **Scrollbar position**: lets you hover over open chat and scroll through the full current server session history with the mouse wheel or by dragging/clicking the scrollbar, and lets you place the scrollbar on the **Left** or **Right**. Session history is stored temporarily only for your active server connection and deleted when you disconnect or exit the game.
- **Smooth chat animations**: separate toggles to animate opening/closing/expanding the chat, incoming and shifted chat feed messages, per-character typing and erasing transitions in the input line, and smooth cursor movement.

### Enhanced chat: Translation

Translates both incoming chat messages and your own outgoing messages into any target language:

- **Provider**: switch between **Google** and **LibreTranslate** (with optional **LibreTranslate URL** and **LibreTranslate API key** fields when LibreTranslate is selected).
- **Your language**: choose **As in client** (follows your active client language automatically) or pick any language supported by the client for incoming translations.
- **Translate command**: configure the outgoing command prefix (default `!t`). Start a message with `<command> <ISO 639-1 language code> <message>` (for example `!t en Привет`, `!t ru Hello`, `!t de Привет`, or regional codes like `zh-CN`, `zh-TW`, `pt-BR`) and press **Enter** to translate before sending, or bind **Open translate chat** in **Controls** to open chat with the command pre-filled. While translating, the input shows **Translating...**; closing chat or editing/erasing cancels the request and restores your text. Once ready, the translated text replaces your input without the prefix so you can review, edit, or undo back to the original text via `Ctrl+Z` (or a custom bind in **Controls**).
- **Instant send**: when enabled, using the translate command closes the chat immediately and sends the translated message automatically as soon as the translation finishes.
- **Right-click Translate action**: right-click any message bubble (or multi-select several messages) and click **Translate** to translate in place; right-clicking an already translated message offers **Revert <ISO>** (or **Revert err** if no source language was detected) to restore the original text.

## Bind wheel

A customizable radial command wheel with highlighted target sectors, opening animations, and an interactive preview editor:

### Binds & Interactive Preview

- Add, update, duplicate, reorder (**Move prev** / **Move next**), delete, or clear up to `64` console-command entries, each with an optional custom sector highlight color and per-bind **Hide command** toggle.
- Add icons inside bind names using the **+** button next to **Name** to pick from a searchable icon list, or type `:name:` tokens directly (for example `:hammer:`, `:heart:`, `:star:`, `:skull:`).
- Configure **Open bind wheel** and **Toggle bind wheel** keys in **Settings → Controls → ReNet Extented** (left-click executes the hovered bind).
- Hovering any sector in the live preview or in game highlights that exact sector area inside the ring and displays the bind's name and console command in the center deadzone. Left-click a sector in preview to edit it, right-click another sector to swap positions, or middle-click to select without overwriting the text fields.

### Behavior

- **Activation mode**: switch between **Hold** (hold key and release on a sector, or left-click to run early) and **Toggle** (press to open, left-click to run, right-click / `Esc` / re-press to cancel).
- **Reset position of mouse when opening bindwheel**: recenter the wheel cursor on open.
- **Show command in center**: display the hovered console command underneath its name in the center ring.

### Appearance & Animations

- **Color palette**: automatically color wheel sectors using **Rainbow**, **Pastel**, **Ocean**, **Sunset**, or **Neon** palettes (or **Off** for single-color styling), while still honoring any custom per-bind sector color.
- **Color effect** & **Color effect speed**: enable dynamic **Shifting rainbow**, clockwise **Wave**, or **Pulse** animations across the wheel (`10–300%` speed).
- **Animation** & **Animation speed**: choose between **Standard**, **One by one**, **Expand**, and **Elastic** opening animations (`0–1000 ms`).
- **Enlarge on hover** & **Hover animation speed**: scale up and nudge the hovered label outward.
- **Smooth sector highlight**: smoothly glide the active sector highlight around the wheel.
- Customize **Outer radius**, **Inner deadzone**, **Sector gap**, **Sector dividers**, **Font size**, and colors/opacity for **Background**, **Accent**, and **Border**.

## Network & Input

### Input prediction

Reduces visual input delay by projecting your movement and hook position ahead across predicted ticks:

- **Prediction modes**: choose **Off** or pick from **TClient**, **Best**, **Saiko**, **Delta**, **F**, **Cloud**, **Meow**, **Snow**, **Next**, **AClient**, **aX30**, **aXv2**, and **aXv3**.
- **Mode offset & tuning**: adjust the lookahead amount (`ms` for **TClient**, `0.01 ticks` for tick-based modes, or fine `0.001 ticks` steps for **F**), plus **Offset smoothing** (**Best**) and **Latency compensation** (**Best** and **AClient** modes).
- **Combinable modifiers**: mix and match on top of any active mode:
  - **Trajectory**: choose **Auto**, **Linear**, **Cubic**, **Smooth**, **Catmull-Rom**, **Monotone Hermite**, or **Harmonic PCHIP** (plus an **Auto curve** preset when using **Auto** with **Best** or **AClient**).
  - **Adaptive jitter**: dynamically adjust prediction offset based on **Ping variance**, **RTT + Snap jitter**, **EWMA + Loss**, or **Auto**.
  - **Boundary filter**: prevent visually extrapolated tees from clipping into solid walls or freeze tiles (**Auto**, **Line clamp**, **Binary probe**, **Axis wall-slide**, or **Off**).
  - **Hook & other players**: enable a **Separate hook offset**, inherit the hook offset onto hooked players (**Snow hook link**), toggle **Predict other players** with an optional separate offset, **Only frozen other players**, and **Others smoothing** (**Auto**, **Immediate**, or **Smoothed**).

### Input enhancements

- **Sub-tick aiming**: enables finer mid-tick aim updates, or when disabled lets you enable **Repredict on mid-tick hook direction change (may lag)**.
- **Always repredict every frame**: refreshes local physics prediction on every rendered frame instead of only on new ticks or input changes.
- **Input debounce**: preserves ultra-short key presses (shorter than one 20 ms tick) for movement, jump, and hook so quick taps are never lost.
- **Snap Tap (A/D priority)**: when both Left and Right are held, automatically prioritizes the key you pressed most recently, with an adjustable **Switch delay** (`0–200 ms`).
- **A/D micro-tap (short step)**: guarantees brief Left/Right taps walk smoothly for a configurable duration (**1–5 ticks**, so ultra-fast taps are never dropped), configurable for **Always**, **Ground only**, or **Air only**, without interrupting normal walking when holding the key.

### Gores mode

Helps with rapid hammer-while-gun gameplay:

- When Hammer is selected, keeps the Gun equipped between hits. Each fire input switches to Hammer for one strike and automatically returns to Gun after reloading.
- Adjust the extra **Return delay** (`0–500 ms`) after reload before switching back.
- **Buffer next hit**: queues at most one extra click during hammer reload so rapid clicks still fire cleanly without building an unwanted backlog.
- **Show hammer in HUD**: displays Hammer as the selected weapon in your HUD even while Gun is held between hits.
- **Notify on hammer switch**: briefly displays an animated top-center pill bubble (**Hammer active** / **Hammer inactive**) whenever your logical Gores hammer state switches, with an adjustable **Notification duration** (`50–2000 ms`, default `200 ms`).

### Anti Latency Tools

- Quick slider for **Prediction margin** (`10–75 ms`, unclamped) plus **Auto prediction margin**, which adjusts margin automatically from your ping and connection jitter.
- **Fast map download (0.6)**: speeds up map downloads on 0.6 servers by requesting chunks in pipelined batches with an adjustable **Chunk window** (`10–500`).
- **Remove prediction & antiping in freeze**: smoothly fades out prediction and antiping while your tee is frozen, with configurable **Wait before disabling** and **Transition duration** timers.
- **Don't predict other players if you are frozen**: switches other tees to their unpredicted server positions while you are frozen.
- **Adjust prediction margin while frozen**: applies a separate **Frozen margin** while your tee is frozen.

### Anti Ping Smoothing

- Quick toggles and sliders for standard Anti-Ping prediction (**Enable Anti-Ping**, **Other players**, **Predict grenades**, **Predict weapons**, **Predict gunfire**, **Use pre-inputs**, **Smooth other players**, **Anti-Ping limit**, and **Anti-Ping percent**).
- **Use new smoothing algorithm**: uses an improved motion-uncertainty algorithm when predicting other players, tunable with **Optimistic prediction in stable direction**, **Remember instability for longer**, and **Uncertainty duration**.

### World & Effects Prediction

- **Predict DDNet teleports**: predicts DDNet teleport tiles locally when they have a single destination.
- **Predict death tiles** and **Predict teleports to death**: show death particle effects immediately when touching death tiles or teleports whose exits lead into death tiles.
- **Predict others death effects**: also show predicted death tile particle effects for other players.
- **Predict Gores grenade teleport**: predicts Gores weapon-teleport tile behavior for grenade projectiles.
- **Vanilla hammer wall fix**: prevents false hammer-hit feedback when aiming through solid walls on Vanilla servers.

## Controls

### ReNet Extented key binds

In **Settings → Controls**, the **ReNet Extented** section lets you bind keys for:

- **Show jump height**
- **Draw at cursor**
- **Erase cursor drawings**
- **Clear cursor drawings**
- **Chat player picker**
- **Chat multi-select**
- **Open translate chat**
- **Undo chat translation**
- **Cancel queued vote**
- **Open bind wheel**
- **Toggle bind wheel**

## Profiles

Available in **Settings → Profiles** (below **Assets**) for managing saved **Player** and **Dummy** setups (`add_profile`):

- Save, overwrite, load (double-click or **Load**), duplicate, reorder, delete, clear, or search profiles.
- Independently choose which fields a profile applies (custom colors, skin, body/feet colors, clan with **Overwrite clan even if empty**, name, emote, and country flag).
- Inspect live **Current → After load** tee and nameplate comparison previews before applying a profile.
