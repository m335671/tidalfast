---
title: Native Mods
description: What a native mod is, where it goes, and what its manifest and shaders can do.
nav_order: 14
---

A native mod changes how Tidalfast looks. It is a folder holding a `mod.json`:
[styles](#styles) for the app's parts, written as in CSS, and, for those who want
them, shaders drawn by the graphics card. A mod holds
no program: it cannot read files, use the network or reach your sign-in. It is
not a [TidaLuna plugin](luna-plugins.md), and neither needs the other. Only one of
the two runs at a time: while a mod is on, TidaLuna is greyed out and stopped, and
it comes back as it was once no mod is.

There are two ways to add one in **Settings > Mods**:

- **From a link.** Paste the `https://` link to its `mod.json` and choose
  **Install**. The link of the file or its folder on GitHub works too. **Update**
  gets it again from the same link, and **Remove** deletes it with its settings.
- **By hand.** Choose **Open folder**, put the mod's folder there, then choose
  **Reload**. This is the way to write a mod: edit, reload, look. Tidalfast
  never replaces or deletes a folder you put there.

Mods are off until you turn them on. A shader runs on
your graphics card, and a badly written one can slow or freeze the display, so
use mods you trust.

The repository has two small mods to start from: `examples/mods/glass`, with
styles alone, and `examples/mods/drift`, with a shader. Point `$schema` at
`examples/mods/mod.schema.json` and your editor completes and checks `mod.json`.

## mod.json

| Field | |
| --- | --- |
| `api` | `1` |
| `name` | Shown in Settings |
| `version`, `author`, `license`, `credits`, `description`, `homepage` | Optional, shown in Settings |
| `settings` | Optional, up to 64, see below |
| `styles` | Optional: looks for the app's parts, see below |
| `buttons` | Optional: buttons that turn styles on and off, see below |
| `vars` | Optional: CSS variables, such as TIDAL's design tokens: `{ "--wave-color-solid-accent-fill": "#ff8800" }` |
| `backdrop` | Optional: `shader`, a file in the mod's folder; `transition`, the seconds from one song's cover to the next (0 to 15, 0.65 when left out), or the `key` of the setting that holds them; `shade`, whether Tidalfast darkens the backdrop behind the text (`true` when left out); `everywhere`, whether it also lies behind every page (`false` when left out); `pauses`, whether its time stops with the song (`true` when left out). These two can also be the `key` of a `switch` that says |
| `cover` | Optional: `shader` and `transition`, as for `backdrop` |
| `lyrics` | Optional: a look for the now-playing view's lyrics, see below. No shader |

To publish a mod, put its folder anywhere that serves files over HTTPS. The
folder's name is the mod's name on disk: letters, digits, `-`, `_` and dots.
Only `mod.json` and the files it names are downloaded.

A `key` is up to 32 lowercase letters, digits and single underscores, starts
with a letter, and is not one of the names below. A file is at most 256 KB.

## Settings

Each has a `key`, a `label`, an optional `description` and a `type`:

| `type` | |
| --- | --- |
| `slider` (when left out) | A number from `min` to `max`, starting at `default` |
| `switch` | 0 or 1. `default` is `true` or `false` (`false` when left out) |
| `choice` | The place of the one chosen in `options`, from 0. `default` is such a place |
| `color` | A colour, picked or typed. `default` is `#rrggbb` (black when left out), and `options` a list of such colours offered first |

## Styles

`styles` is a list of looks for parts of the app. No shader is needed:

```json
{
  "part": ["footer-player", "card-cover:*"],
  "when": ["round", "!@light"],
  "style": { "border-radius": "{corner}px" }
}
```

| Field | |
| --- | --- |
| `part` | One part's name or a list. A `*` stands for any words up to the next `:`, so `card-cover:*` is every card's cover but not what lies in it |
| `when` | Optional, a condition or a list that must all hold: the `key` of a setting that is on (a colour is, unless black), `key=2` for one at that value, or a state below. `!` in front means not |
| `style` | CSS properties and their values, as text. `{key}` is that setting's value. A colour's is its red, green and blue, for `rgb({key})` or `rgba({key}, 50%)` |
| `before`, `after` | The same for the boxes under and over what the part holds |

To find a part's name, turn on **Settings > Mods > Show the names of parts** and
point at it. The smallest part comes first, then those that hold it. The names
are those TidaLuna themes reach through TIDAL's own classes.

Some to start with: `sidebar`, `main`, `main-header`, `footer-player`, `cover`,
`play-pause`, `progress-bar`, `progress-indicator`, `scrubber-bar`,
`current-time`, `duration`, `queue-panel`, `now-playing-header`,
`now-playing-artwork`, `card-cover:*`, `thumb:*`, `lib-row:*`.

The states are `@playing`, `@now-playing` (the view is open), `@light` (the light
look), and the quality this computer plays: `@quality-low`, `@quality-high`,
`@quality-lossless`, `@quality-max`. `@hover:` and a part's name, such as
`@hover:footer-player`, is the pointer being over that part. A `transition` is
written as in CSS: `opacity 0.4s ease-in-out`. It moves colours and `opacity`, and
the `height` of `scrubber-bar`.

Later styles win over earlier ones. Several
mods can style the app at once. A property Tidalfast does not know is refused with its name; one it
knows may still do nothing on a part that has no use for it. Pictures
(`url()`) and `animation` are not supported.

## Buttons

`buttons` adds buttons to the now-playing view, to the left of its close button.
A button does nothing but turn itself on and off, and it is off when Tidalfast
starts. A `when` names its `key` as it does a switch:

```json
"buttons": [{ "key": "calm", "label": "Hide the bar", "icon": "eye-off", "on_label": "Show the bar", "on_icon": "eye" }],
"styles": [{ "part": "footer-player", "when": ["calm", "!@hover:footer-player"], "style": { "opacity": "0" } }]
```

| Field | |
| --- | --- |
| `key` | Its name, as for a setting, and not one of theirs |
| `label`, `icon` | Its tooltip, and the name of one of Tidalfast's icons, such as `eye`, `eye-off`, `sparkles` or `expand` |
| `on_label`, `on_icon` | Optional, the same while it is on |
| `when` | Optional, when to show it |

## Backdrop

The backdrop replaces the background of the now-playing view. One mod at a
time draws the backdrop, the cover or the lyrics. Tidalfast's own shading for the text stays on top unless `shade` is
`false`: then the mod keeps the backdrop dark enough for white text.

The shader is a GLSL fragment shader without `#version`, written for both GLSL
3.30 and ES 3.00. It has a `main` that sets `o_color`. These are declared for it:

| Name | |
| --- | --- |
| `u_cover`, `u_previous` | The playing song's cover and the one before, already blurred |
| `u_mix` | 0 to 1 over a change of cover, at a steady pace |
| `u_time` | Seconds of play. Slows to a stop on pause unless `pauses` is `false`, and stands still with reduced motion |
| `u_size` | The view's size in pixels |
| `u_<key>` | Each setting: a `float`, or a `vec3` from 0 to 1 for a colour |
| `mod_uv()` | This pixel in the view, `0,0` at the top left and `1,1` at the bottom right |

With `everywhere`, the same backdrop also lies behind the pages, the sidebar and
the title bar, which let it show, while a song is loaded. It runs on from one to
the other. This is for Tidalfast's dark look only: the light look keeps its own
colours. The whole window is then drawn up to 30 times a
second while a song plays, which costs more than a still page. With `pauses` off
it goes on while the song is paused.

## Lyrics

`lyrics` changes the words in the now-playing view. The lyrics panel and compact
mode keep their own look. Each value is a number or the `key` of the setting
that holds it, and each can be left out:

| Field | |
| --- | --- |
| `size` | The words' size, in percent of Tidalfast's own, 50 to 200 (100 when left out) |
| `glow` | How strongly the line being sung glows, 0 to 100 (0 when left out) |
| `shift` | How far that line moves in from the edge, in points, 0 to 64 (0 when left out) |
| `blur` | How blurred the furthest lines are, in percent of the letters' size, 0 to 20 (0 when left out). Nearer lines are blurred less, and none while you scroll by hand |
| `unsung_opacity` | How opaque the other lines are, in percent, 10 to 100 (55 when left out) |
| `unsung_size` | How large they are beside it, in percent, 50 to 100 (90 when left out) |
| `lead` | How many milliseconds before its time a line comes, -2000 to 2000 (0 when left out). A line takes about 500 to light up |
| `cascade` | `true` to move to the next line one line after another (`false` when left out). This one is not a setting's `key` |
| `dots` | Three dots that fill up while the band plays alone for seven seconds or more: before the first line, and in place of the note at a line without words. `true`, `false` (when left out) or the `key` of a `switch` |

All but `size` are for lyrics with timing.

## Cover

The cover hook draws the change from one song's cover to the next, in the
now-playing view, where it leans with the cover under the pointer, and in the
player bar. It runs only
during the change: Tidalfast draws its own cover before and after, so `u_mix` 0
should look like the old cover and 1 like the new one. It does not run with
reduced motion.

The names are the backdrop's, except:

| Name | |
| --- | --- |
| `u_cover`, `u_previous` | The two covers, sharp |
| `mod_cover(uv)`, `mod_previous(uv)` | Their colour at `uv` in the cover's box. Use these: a cover that is not square is cropped to it |
| `u_time` | Seconds since the change began |
| `u_size` | The cover's size in pixels, not leaning. Its corners are rounded for you |
| `u_seed` | 0 to 1, always the same for one cover, to vary the effect by song |

## When a shader fails

A shader that does not compile is left out, Tidalfast draws that part as usual,
and Settings shows the driver's message.
