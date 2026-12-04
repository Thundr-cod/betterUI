# betterUI: development notes

Planning, versioning and working notes for betterUI's development, for
contributors and for Claude. The user-facing overview is the
[README](../README.md).

## Building

Install Rust (https://rustup.rs) and the Visual Studio C++ Build Tools, then:

```
cargo build --release
```

The exe is `target\release\betterui.exe`. Every pull request must raise
`version` in `Cargo.toml` (see [Versions](#versions)).

## Roadmap

Each minor version finishes one area, and every feature on the way gets its
own tagged version (`v0.2.1`, `v0.2.2`, … toward `v0.3.0`). Toward `v0.2.0`
they are `v0.1.200`, `v0.1.300`, … because `v0.1.101` and `v0.1.102` were docs and CI changes (see
the numbering rules under [Versions](#versions)). Only the milestones
(`v0.2.0`, `v0.3.0`, …) are published as releases, and each ships only after
the [acceptance test](UAT.md) passes: the whole checklist plus a new
section for the area just finished.
Every piece is weighed on betterUI's own CPU and memory, its impact on the PC
it runs on, and security.

| Milestone | Area | Features |
| --- | --- | --- |
| v0.2.0 | **Settings** | [betterUI settings flyout](#new-features) · ~~GPU drawing for it~~ (measured, not needed) · [Separate size settings](#new-features) |
| v0.3.0 | **betterUI Start menu** | [Replace the Windows Start flyout](#new-features): pinned apps, all apps, power options, search, the Windows key |
| v0.4.0 | **Menus and flyouts** | [Dark right-click menus](#new-features) · [Hide volume and Bluetooth from the tray dropdown](#new-features) · [Adjustable flyout shadows](#new-features) · [Some tray icons are missing](#known-issues-from-real-pc-testing) |
| v0.5.0 | **Dock** | [Dock opacity setting](#new-features) · [Drag to rearrange dock icons](#new-features) |
| v0.6.0 | **Top bar** | [Start button on the top bar](#new-features) · [Show auto-hidden bar and dock over maximized windows](#new-features) |
| v0.7.0 | **Motion polish** | [Motion polish](#motion-polish) · [Animate dock icons in](#new-features) |
| v0.8.0 | **Themes** | [Themes](#new-features) · [Glass styles](#new-features) · [Square or rounded windows toggle](#new-features) |
| v0.9.0 | **Release prep** | Signing, through the Microsoft Store or as a signed download (still to choose) · the release candidate |
| v1.0.0 | **Public release** | No new features: fixes from the release candidate, a last full acceptance test (second monitor included), then the signed public release |

*Hide the dock while Start is open* is dropped: betterUI's own Start menu
places itself above the dock. The other [New features](#new-features) (now
playing, mic controls, dock app menus, pin sync, custom icons, magnification)
come after `v1.0.0`.

### Next: v0.2.0, settings

| Release | Feature | Performance | Security |
| --- | --- | --- | --- |
| v0.1.200 | **Settings flyout**, like the bar's other dropdowns and drawn in software. Opens from *Settings…* on the bar's right-click menu (under the bar) and the dock's (above the dock), or with `betterui.exe --settings` (which tells the copy already running to open it). Tabs: *Bar* (opacity, blur, visibility), *Dock* (show the dock, Start button, visibility), *Tray* (on or off), *General* (Start with Windows, open the log folder, version). Every change applies at once, with no Save button; the right-click menu items stay. It scrolls if a tab grows taller than the screen allows. Its switches, slider, choice buttons and scrolling are reused by the Start menu in v0.3. | About 5 MB more after it first opens (14.1 to 19.3 MB measured), kept like the other dropdowns: opening it again adds nothing. No CPU while closed. | Settings are saved only through the existing `config.ini` save (temp file, then rename), with values clamped as when the file is read. `--settings` sends the running copy a message that carries no data. |
| v0.1.300 | **GPU drawing for the settings flyout: measured, not needed, so it stays software.** This version ships only the user-facing README (dev notes moved here). See [Settings flyout drawing, measured](#settings-flyout-drawing-measured). | Nothing new. GPU would have cost about 52 MB and 9 threads for as long as betterUI runs. | Nothing new. |
| v0.1.400 | **Separate size settings**: dock icon size and bar height, on the settings flyout's *Dock* and *Bar* tabs and as `dock_icon_size` and `bar_height` in `config.ini`. The default still follows the display scale. | Dock icons are rebuilt once when the size changes; nothing ongoing. | Sizes are clamped to a sane range, so a hand-edited `config.ini` can't make a 0 px or screen-sized bar. |
| **v0.2.0** | **UAT, then release.** The full checklist, a new *Settings* section (every option works from the flyout, changes reach every monitor's bar, `--settings` with and without betterUI running, sizes at 100% and 150% scaling), and the open checks S-08 and D-20. Fixes ship as fix versions (e.g. `v0.1.401`) and are re-tested. | Idle CPU and memory compared with v0.1.1. | No network connections; no personal paths in the log. |

### Settings flyout drawing, measured

Measured 2026-12-03 for v0.1.300 (32-core PC, NVIDIA GPU, 100% scaling): the
settings flyout painted 400 times per tab, software against GPU, twice.

| | Software | GPU |
| --- | --- | --- |
| Per frame, 380×354 (*Bar* tab) | ~0.5 ms | ~0.5–0.7 ms CPU (frames wait for the screen refresh) |
| Per frame, 380×212 (*General* tab) | ~0.4 ms | ~0.4–0.5 ms CPU |
| First paint | under 1 ms | ~150–170 ms (loads the graphics driver) |
| Memory and threads | +3 MB, no new threads | +52 MB private and +9 threads |
| After the flyout closes | | Memory and threads stay: the driver stays loaded |

At this size software is as fast as the GPU, and the GPU would freeze the
first open for about 0.15 s and keep 52 MB for as long as betterUI runs. So
v0.1.300 is skipped. No tab scrolls at 100% scaling today (all fit within the
560 px limit); a frame scales with the flyout's area, so at 150% it is about
1 ms, still fine while scrolling. Revisit for the Start menu (v0.3), which is
larger.

## Versions

Every pull request raises the version in `Cargo.toml` (CI checks this), and
merging it tags that commit `v<version>`. From `v0.1.102` on, only milestones
(`x.y.0`: `v0.2.0`, `v0.3.0`, … `v1.0.0`) are published on the Releases page;
the exe for every version in between is in its GitHub Actions run, under the
*betterui* artifact. Releases before `v0.1.0` are pre-releases. `v0.1.0` is
the MVP, tested on a real PC. The next milestones are `v0.2.0` through
`v1.0.0` (see [Roadmap](#roadmap)).

Numbering rules (the last number must always count up):

- **Features** take the next version: `v0.0.5`.
- **Bug fixes** add two digits to the feature they fix: `v0.0.501`, `v0.0.502`, …
- **The next feature after any bug fix** moves to the next hundred: `v0.0.600`
  (its fixes are `v0.0.601`, …), because `v0.0.6` would count lower than `v0.0.502`.

| Version | Contents |
| --- | --- |
| v0.0.1 | Top bar, taskbar replacement, opacity/blur, audio flyout |
| v0.0.2 | Bluetooth dropdown + control center |
| v0.0.3 | Dock |
| v0.0.4 | Docs: future work plan |
| v0.0.5 | System tray dropdown (MVP feature-complete) |
| v0.1.0 | MVP: tested on a real PC (UAT), plus the pre-MVP audit fixes |
| v0.1.1 | Less CPU and memory: draws in software instead of on the GPU (about 60 MB less, no graphics driver threads), fewer taskbar/volume/network checks, efficiency mode; bar and dock slides keep pace with the screen refresh |
| v0.1.101 | *(tag only)* Docs: roadmap to v1.0 and the plan for v0.2.0 in the README; UAT checks S-08 and D-20 |
| v0.1.102 | *(tag only)* CI: only milestones (`x.y.0`) are published as releases; every other version is tagged |
| v0.1.200 | *(tag only)* Settings flyout: *Settings…* on the bar's and the dock's right-click menus or `betterui.exe --settings`; tabs Bar, Dock, Tray and General; every change applies at once |
| v0.1.201 | *(tag only)* App icon and logo: the icon in betterui.exe, the logo in the README, the settings footer and on betterUI's windows, and a GitHub link-preview image |
| v0.1.300 | *(tag only)* README made user-facing; roadmap, versions and future work moved to `docs/CLAUDE.md`. GPU drawing for the settings flyout measured and not needed |

v0.0.1 was never published on its own (its PR merged together with v0.0.2's), so v0.0.2 is the first release. Versions marked *(tag only)* have no release on the Releases page.

## Future work

### Known issues from real-PC testing

Found while testing on a real Windows 11 PC (v0.0.801 to v0.0.805) and not fixed yet.

| Issue | Notes |
| --- | --- |
| **Code signing** | The SignPath Foundation application was not approved, so builds stay unsigned and Smart App Control blocks them. Pick another way to sign the exe. |
| **Start opens touching the dock** | Windows places Start where its own (hidden) taskbar would be, so it opens against the dock (on older Windows 11 builds, partly over it). betterUI doesn't move it: the window hook that did cost CPU on every mouse move and didn't work on newer builds. betterUI's own Start menu (below) fixes this. |
| **Some tray icons are missing** | Icons of apps running with higher rights (e.g. NVIDIA's) don't appear in the tray dropdown, likely because they don't receive betterUI's request to re-send their icons. They are still in the Windows tray after quitting. |

Tested on real hardware and working: multiple monitors, brightness on DDC/CI
monitors, tray click forwarding, the dock divider and icon fixes (v0.0.803),
dock pin matching and Steam (v0.0.804), starting at sign-in (v0.0.805).

### New features

The [Roadmap](#roadmap) says which of these are planned for `v0.2.0` and
`v1.0.0`; the rest come after `v1.0.0`.

| Feature | Notes |
| --- | --- |
| **Dark right-click menus** | The flyouts already match the dock's colour, but right-clicking the bar or the dock opens a white Windows menu. Draw those menus dark too, so the whole shell matches. |
| **Hide volume and Bluetooth from the tray dropdown** | Explorer's own volume and Bluetooth icons duplicate betterUI's volume and Bluetooth buttons, so leave them out of the tray dropdown. |
| **Show auto-hidden bar and dock over maximized windows** | With auto-hide on (and "hide when a window covers it" off), touching the screen edge doesn't bring the bar or dock up over a maximized window. Pressing the Windows key works for now. |
| **Animate dock icons in** | A newly opened app's icon pops onto the dock. Slide or fade it in, the way the Windows taskbar animates new buttons up from the bottom. |
| **Separate size settings** | Set the size of dock icons and the height of the top bar independently, instead of both following Windows' display scale. |
| **App menus on the dock** | Right-clicking an app on the dock shows its own tasks and recent items, like the Windows taskbar's jump lists (e.g. Steam's Library, Friends and recently played games). |
| **Start button on the top bar** | A clickable Start button at the left end of the top bar too (the dock has one since v0.0.900). |
| **Drag to rearrange dock icons** | Drag a pinned icon along the dock to change its place; the new order is saved to `dock_pins.txt`. Today the order can only be changed by editing that file. |
| **Dock opacity setting** | A *Dock opacity* choice on the dock's right-click menu, like the bar's *Bar opacity* (20–100%). Today the dock follows the bar's opacity, at 40% or more. |
| **Sync pins with the Windows taskbar** | Apps pinned to the Windows taskbar show up pinned on the dock, and pinning or unpinning on the dock does the same on the Windows taskbar, so the two lists stay the same both ways. |
| **Custom app icons** | A section in betterUI's settings to upload your own icon for any app on the dock, replacing the one Windows provides. |
| **Themes** | Selectable colour, font and shape themes for the bar, flyouts and dock, beyond the current opacity and blur settings. |
| **Glass styles** | Choose how the bar, flyouts and dock are filled: frosted, Windows 11 Mica or Acrylic, or matte, alongside today's opacity and blur. Part of Themes. |
| **Dock magnification** | Optional, off by default: dock icons grow as the mouse passes over them, as on macOS. |
| **betterUI settings in Windows 11 Settings** | A betterUI page reachable from the Windows Settings app. Windows has no supported way for other apps to add their own page inside Settings, so this needs research first. Result: not possible for other apps; betterUI has its own settings flyout instead (v0.1.200). Once betterUI is on the Microsoft Store, look at the Store app's *Advanced options* page in Windows Settings. |
| **Replace the Windows Start flyout** | betterUI's own Start menu, drawn like the rest of the shell: pinned apps, all apps, search and power options. Opens from the dock's Start button and the Windows key. Because betterUI places it, it also stops Start opening on top of the dock on newer Windows 11 builds. Must come before the Microsoft Store release. |
| **Microsoft Store release** | *Comes after betterUI replaces the Windows Start flyout and has its own settings page.* Publish betterUI to the Microsoft Store as an MSIX package. Microsoft signs Store packages, which fixes the [code signing](#known-issues-from-real-pc-testing) problem and the Smart App Control block. Check first: starting at sign-in from a packaged app, and the redirected `%APPDATA%` packaged apps get. The Store does take taskbar replacements: Seelen UI is listed there. |
| **Now playing** | Show the current track (title, artist, album art) with play/pause/skip controls from any app that reports to Windows' media controls (Spotify, browsers, …), in the audio flyout or as a small bar item. Uses Windows' own media session API, so it stays local. |
| **One key to mute the mic** | A global hotkey that mutes or unmutes the default microphone in every app, with a muted-mic icon on the bar while it's off. |
| **Mic and camera in use** | A small indicator on the bar while any app is using the microphone or camera, with the app's name on hover. |
| **Square or rounded windows toggle** | A setting to choose square or rounded corners for betterUI's own flyouts and dock. |
| **Adjustable flyout shadows** | The shadows around the flyouts the bar's buttons open are barely visible at any bar opacity and look unfinished. Add a setting (right-click menu and `config.ini`) to make them more or less pronounced. |
| **Motion polish** | Small animations that make the bar, flyouts and dock feel smooth. See [Motion polish](#motion-polish) below. |

### Ideas to consider

Not planned yet. Each needs a decision before it moves to New features.

| Idea | Notes |
| --- | --- |
| **Synced lyrics** | Lyrics for the Now playing track. Needs an online lyrics service, which breaks the [privacy policy](../README.md#privacy-policy)'s "no network connections", so it would have to be opt-in with a clear note. |
| **Clipboard history and file shelf** | One utility for both: recent clipboard items, plus a place to drop files to pick up later. Windows already has Win+V for clipboard history, so it must offer more than that, and stored clipboard contents need care for privacy. |
| **Search from betterUI** | Open Windows Search or PowerToys Run from betterUI (a bar button or a shortcut) instead of building a search of our own. |
| **Virtual desktops** | Show the current desktop on the bar and switch between them. Windows' virtual desktop API is undocumented and changes between builds, so this may break with Windows updates. |
| **Calendar flyout** *(hard maybe)* | Clicking the bar's clock opens a month view. Could also open the notification center. |
| **Widgets** *(hard maybe)* | Desktop widgets such as a clock, calendar or notes. A large piece of work for a taskbar replacement. |

### Motion polish

The 20 animation rules below come from a popular checklist for good UI motion. Each one is mapped to where it would apply in betterUI.
They are planned for `v0.7.0` (see [Roadmap](#roadmap)). Today only the bar and dock slide in and out.

| # | Rule | Where it applies in betterUI |
| --- | --- | --- |
| 1 | Ease-out for entrances | Flyouts and the dock decelerate as they appear |
| 2 | Dropdowns at 150–250 ms | Audio, Bluetooth, control center and tray flyouts open in about 200 ms |
| 3 | Stagger list rows by 30 ms | Device lists, mixer rows, Bluetooth devices and tray icons appear one after another |
| 4 | Scale to 0.97 on press | Bar buttons, dock icons, tiles and rows shrink slightly while pressed |
| 5 | Stretch moving knobs 12% | Slider knobs and on/off switch knobs stretch while moving |
| 6 | Stagger as details settle | Secondary text (percentages, "Connected", tooltips) fades in just after the main content |
| 7 | Arcs for object movement | Larger moves, such as an app being pinned on the dock, travel along a gentle curve |
| 8 | Pulse to confirm success | Brief pulse when a device is switched, an app is pinned or a radio turns on |
| 9 | Ease-in-out for moves | Dock icons sliding to make room, flyouts resizing as content changes |
| 10 | Start popovers at 0.95 | Flyouts open from 95% scale and 0 opacity to full |
| 11 | Enter from the trigger | Each flyout grows out of the bar button that opened it |
| 12 | Exit to the trigger | ...and shrinks back into it when closed |
| 13 | No bounce on everyday UI | Bar, flyouts and dock stay calm; bounce only where it means something (e.g. app launch) |
| 14 | Don't tween while held | Sliders follow the mouse exactly while dragging; easing only after release |
| 15 | Make exits 20% shorter | Closing a flyout or hiding the dock is quicker than opening it |
| 16 | Overlap old & new states | Switching the audio Devices/Mixer tabs crossfades instead of cutting |
| 17 | Masks for reveals & colour | Tiles fill with the accent colour from the click point when switched on |
| 18 | Crossfade icons + blur | The speaker icon, Wi-Fi/Bluetooth icons and mute states blend between glyphs |
| 19 | Rubber band past bounds | Lists that scroll (long mixers, many tray icons) stretch slightly at the ends |
| 20 | Reuse the same element (shared layout) | A bar button and its flyout behave as one object that expands, rather than a new window popping up |

**Ground rules**
- Animations only run during a transition, so idle CPU stays near zero.
- Everything follows the Windows setting *Settings → Accessibility → Visual effects → Animation effects*. With it off, betterUI switches instantly.
- Rules 11, 12 and 20 need the flyouts to be drawn so they can grow out of the bar. That's the biggest piece of work here and should be designed first.

