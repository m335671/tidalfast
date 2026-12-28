<div align="center">

<img src="packaging/icons/tidalfast.svg" width="112" alt="Tidalfast icon">

# Tidalfast Forked

**A native desktop client for TIDAL. Written in Rust, no browser inside.**

## [m335671](https://github.com/m335671)'s fork of Tidalfast, with native mods

[![Latest release](https://img.shields.io/github/v/release/CIoudGuy/tidalfast?style=flat-square&label=release&labelColor=000000&color=33ffee)](https://github.com/CIoudGuy/tidalfast/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/CIoudGuy/tidalfast/total?style=flat-square&labelColor=000000&color=33ffee)](https://github.com/CIoudGuy/tidalfast/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-33ffee?style=flat-square&labelColor=000000)](LICENSE)
[![Platforms: Windows, Linux, and macOS](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-33ffee?style=flat-square&labelColor=000000)](#install)
[![Written in Rust](https://img.shields.io/badge/Rust-33ffee?style=flat-square&logo=rust&logoColor=ffffff&labelColor=000000)](https://www.rust-lang.org)

[This fork](#this-fork) · [Native mods](#native-mods) · [Install](#install) · [Features](#features) · [Screenshots](#screenshots) · [Plugins](#tidaluna-plugins) · [FAQ](#faq) · [Build](#build-from-source) · [Credits](#credits)

<br>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/images/readme-home-light.jpg">
  <img src="docs/assets/images/readme-home-dark.jpg" alt="Tidalfast Home with library, recommendations, and player bar" width="900">
</picture>

**[▶ Watch the trailer](https://github.com/CIoudGuy/tidalfast/releases/download/v1.0.0/tidalfast-1.0.0-trailer.mp4)**

</div>

## This fork

This is a personal fork of [Tidalfast by CIoudGuy](https://github.com/CIoudGuy/tidalfast), not the official project. It is the latest official release, plus:

- **[Native mods](#native-mods)**, a manager and a format for changing how the app looks. They exist only here.
- **Fixes and memory savings** that are also proposed to the official project, before they are merged there.

It follows the official releases. This branch is based on **1.5.4**.

> [!IMPORTANT]
> - The downloads, website and trailer linked on this page are the official ones, **without native mods**. This fork has no download yet.
> - Builds of this fork do not update themselves. Installing an official release instead leaves you without native mods.
> - Please do not report problems with native mods to the official project.

## Native mods

A native mod is a folder with a `mod.json` in it. It can:

- **Style the app's parts** with CSS properties: the player bar, covers, sidebar, seek bar, lists and more.
- **Draw the backdrop** of the now-playing view, or of the whole app, with a shader.
- **Animate the change of cover** from one song to the next, with a shader.
- **Change the now-playing lyrics:** size, glow, blur, timing and instrumental dots.
- **Add its own settings and buttons:** sliders, switches, choices and colours.

A mod holds no program. It cannot read your files, use the network or reach your TIDAL sign-in. Its shaders run on your graphics card, and a badly written one can slow or freeze the display, so use mods you trust.

### Use a mod

1. Open **Settings > Mods**.
2. Add the mod, in one of two ways:
   - **From a link:** paste the link to its folder on GitHub, or to its `mod.json`, and choose **Install**.
   - **By hand:** choose **Open folder**, copy the mod's folder there, then choose **Reload**.
3. Turn it on. Mods are off until you do. Its settings appear under it.

**Update** gets a mod installed from a link again, and **Remove** deletes it with its settings.

Two small examples to try. Paste either link:

| Mod | What it shows | Link |
| --- | --- | --- |
| Glass | A floating glass player bar and round covers, with styles alone | `https://github.com/m335671/tidalfast/tree/mods-1.5.4/examples/mods/glass` |
| Drift | The cover's colours drifting behind the now-playing view, with a shader | `https://github.com/m335671/tidalfast/tree/mods-1.5.4/examples/mods/drift` |

Good to know:

- Several mods can style the app at once, but only one at a time draws the backdrop, the cover or the lyrics.
- Native mods and [TidaLuna plugins](#tidaluna-plugins) do not run together. While a mod is on, TidaLuna is stopped and greyed out, and it comes back as it was once no mod is on.

### Make a mod

Make a folder in the mods folder, with this `mod.json`:

```json
{
  "api": 1,
  "name": "Round covers",
  "settings": [
    { "key": "corner", "label": "Corners", "min": 0, "max": 40, "default": 16 }
  ],
  "styles": [
    { "part": "card-cover:*", "style": { "border-radius": "{corner}px" } }
  ]
}
```

Choose **Reload**, turn it on, and move its slider. After each edit, **Reload** shows the result. **Show the names of parts** tells you the name of whatever is under the pointer, to use as `part`.

The full reference, with shaders, conditions, buttons and lyrics, is in [Native Mods](docs/_reference/native-mods.md). [`mod.schema.json`](examples/mods/mod.schema.json) lets your editor complete and check the file.

## Features

<table>
  <tr>
    <td width="33%"><b>Lossless & Max</b><br>Bit-exact 16-bit FLAC and 24-bit Max streams.</td>
    <td width="33%"><b>Bit-perfect output</b><br>Optional WASAPI / ALSA exclusive mode at native rates.</td>
    <td width="33%"><b>Fast & light</b><br>Sub-second start, ~120 MB RAM, near 0% idle CPU.</td>
  </tr>
  <tr>
    <td><b>Native TIDAL UI</b><br>Home, Explore, Feed, Collection, lyrics, credits, similar tracks.</td>
    <td><b>Music videos</b><br>Up to 1080p in queue, Compact mode, or PiP.</td>
    <td><b>Offline mode</b><br>Download albums, playlists, and mixes. Zero network offline.</td>
  </tr>
  <tr>
    <td><b>Studio & Upload</b><br>Studio hub, in-app Profile editing, Upload folders, mic recording, and Insights.</td>
    <td><b>Activity & scrobbling</b><br>My Activity stats, plus native Last.fm and ListenBrainz.</td>
    <td><b>TidaLuna plugins</b><br>Optional runtime (off by default) and 51 catalogue themes.</td>
  </tr>
</table>

<details>
<summary><b>More features</b></summary>

- **Audio:** Adaptive streaming, ReplayGain, graphic/parametric EQ, AutoEQ search, BS2B crossfeed.
- **Scrobbling:** Built-in Last.fm and free ListenBrainz (plus custom servers) with love sync, tag cleanup, and offline queue.
- **Desktop:** Quality-tinted playback highlights, tray playback, media keys, MPRIS/SMTC, launch at login, 16 languages.

</details>

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/assets/images/readme-home-dark.jpg" alt="Home in the dark theme"></td>
    <td width="50%"><img src="docs/assets/images/readme-home-light.jpg" alt="Home in the light theme"></td>
  </tr>
  <tr>
    <td align="center">Dark theme</td>
    <td align="center">Light theme</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/assets/images/readme-now-playing.jpg" alt="Now playing with similar tracks, credits, and lyrics"></td>
    <td width="50%"><img src="docs/assets/images/readme-album-light.jpg" alt="Album page in the light theme"></td>
  </tr>
  <tr>
    <td align="center">Now playing</td>
    <td align="center">Album page</td>
  </tr>
</table>

<sub>Screenshots use Tidalfast's demo mode.</sub>

## Install

> [!NOTE]
> These are the official builds, without native mods. See [This fork](#this-fork).

Get builds from the **[latest release](https://github.com/CIoudGuy/tidalfast/releases/latest)** or **[download page](https://cioudguy.github.io/tidalfast/download/)**. Requires a TIDAL subscription.

- **Windows 10/11 (`x86_64` and `aarch64` ARM64 for Snapdragon X / NVIDIA N1X):** per-user `-setup.exe` / `.msi` installer (no admin) or portable `.zip`. On SmartScreen warning: **More info > Run anyway**.
- **Linux (`x86_64` and `aarch64` ARM64 for Asahi / ARM laptops):** `.AppImage` (self-updating), `.deb`, `.rpm`, or portable `.tar.gz`. Needs glibc 2.39+ (Ubuntu 24.04, Debian 13, Fedora 41+), ALSA/PulseAudio/PipeWire, and Wayland or X11.
- **macOS (Universal Apple Silicon & Intel, macOS 11+):** `-macos-universal.dmg`. Ad-hoc signed; on first launch use **System Settings > Privacy & Security > Open Anyway**.

## Quick start

1. Click **Log in** (Lossless) or **Log in with Max** (24-bit Max) and approve in your browser.
2. Click the quality pill in the player bar anytime to open **Settings > Playback**.

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Keys | Action |
| --- | --- |
| `Space` / `M` / `B` | Play/pause / mute / favourite |
| `Ctrl+←` / `Ctrl+→` / `Shift+←` / `Shift+→` | Prev/next / seek 10 s |
| `Ctrl+↑` / `Ctrl+↓` | Volume |
| `S` or `Ctrl+S` / `R` | Shuffle / repeat |
| `Q` / `L` / `Ctrl+Shift+M` / `F11` | Queue / lyrics / Compact / fullscreen |
| `Ctrl+F` or `/` / `Ctrl+B` / `Alt+←` / `Alt+→` | Search / sidebar / back & forward |
| `Ctrl+H` / `Ctrl+L` / `Ctrl+Shift+A` / `Ctrl+Shift+B` | Home / Tracks / playing artist / album |
| `Ctrl+A` / `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Delete` | Track list selection & playlist edits |
| `Ctrl+,` / `Ctrl+/` / `Esc` / `Ctrl+W` / `Ctrl+Q` | Settings / shortcuts / close / quit |

</details>

## TidaLuna plugins

Off by default (zero overhead). Enable under **Settings > Plugins (TidaLuna)** for plugin stores, 51 themes, and Luna settings import.

- HTTPS-only remote installs; sensitive capabilities (programs, sign-in, OpenAPI, saving audio, local files, global hotkeys, pipes) prompt per plugin.
- Uninstall removes all plugin data; **Reset to defaults** clears settings and permissions. DRM/Atmos streams are never decrypted.

> [!WARNING]
> Plugins share one JavaScript engine, as in TidaLuna. Install only plugins you trust.

Developer guide: [Making plugins for Tidalfast](docs/_guide/making-plugins.md).

## Privacy

No accounts, ads, or analytics. Connects to TIDAL, the update host (version, OS, optional random install ID), and services you enable. See [How it connects](docs/_reference/how-it-connects.md) and [Privacy](docs/_reference/privacy.md).

## FAQ

- **Official?** No. Independent project, not affiliated with TIDAL.
- **Lossless or Max?** **Log in** = 16-bit Lossless; **Log in with Max** = 24-bit Max. No Dolby Atmos.
- **Do plays count?** Yes (toggle in Settings). Music videos count in local stats only.

## Build from source

> [!NOTE]
> The commands below build the official version. This fork also needs a changed copy of egui in a folder named `egui-tidalfast` beside it, which is not published yet, so it does not build from this repository alone.

Requires [Rust](https://rustup.rs) (pinned in `rust-toolchain.toml`):

```sh
git clone https://github.com/CIoudGuy/tidalfast
cd tidalfast
cargo build --release
```

Linux needs ALSA, PulseAudio, xkbcommon, Wayland, and OpenGL dev packages ([Getting Started](docs/_guide/getting-started.md)). Demo mode: `cargo run --features demo -- --demo`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md), [translating](docs/_reference/translating.md), and [SECURITY.md](SECURITY.md).

## Credits

- This fork is based on [Tidalfast](https://github.com/CIoudGuy/tidalfast) by CIoudGuy (MIT).
- Based on [Spotifast](https://github.com/crmne/spotifast) (MIT), built on [fastframe](https://github.com/crmne/fastframe), [egui](https://github.com/emilk/egui), [winit](https://github.com/rust-windowing/winit), and [TidaLuna](https://github.com/Inrixia/TidaLuna).
- Fonts: [Hanken Grotesk](https://github.com/marcologous/hanken-grotesk), [Inter](https://github.com/rsms/inter), [Noto Emoji](https://github.com/googlefonts/noto-emoji) (OFL-1.1). Icons: [Lucide](https://lucide.dev) (ISC).
- Turkish translation by Barış Berke Çetin. Runtime OpenH264 by Cisco Systems, Inc. outside Windows. Crates: [THIRD-PARTY.md](THIRD-PARTY.md).

Tidalfast was developed with the help of AI coding tools.

## License

[MIT](LICENSE). TIDAL is a trademark of its owner; Tidalfast is not affiliated with or endorsed by TIDAL.
