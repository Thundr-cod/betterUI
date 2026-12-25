# betterUI: development notes

Planning, versioning and working notes for betterUI's development, for
contributors and for Claude. The user-facing overview is the
[README](../README.md); the acceptance test is [UAT.md](UAT.md).

## Building

Install Rust (https://rustup.rs) and the Visual Studio C++ Build Tools, then:

```
cargo build --release
```

The exe is `target\release\betterui.exe`.

## How work is done

- **One pull request, one version.** Every PR raises `version` in `Cargo.toml`
  (CI checks this) and uses the PR template, whose first line is
  `**Release:** v<version>`. See [Versions](#versions) for the numbering.
- **Each minor version finishes one area** (see [Roadmap](#roadmap)). Every
  feature on the way is its own version; the `x.y.0` adds no feature.
- **UAT before every milestone.** An `x.y.0` ships only after the
  [acceptance test](UAT.md) passes on its release candidate: the whole
  checklist plus a new section for the area just finished. Failures are fixed
  as fix versions and re-tested.
- **Weigh every piece on** betterUI's own CPU and memory (today about
  0.2–0.3% of one core idle and 13 MB committed), its impact on the PC it runs
  on, and security. Each planned feature lists all three.
- **Draw in software** unless measuring shows the GPU is needed (see
  [Drawing: software or GPU](#drawing-software-or-gpu)).
- **Privacy:** no network connections, no personal paths in `log.txt`
  (file names only). Anything online must be opt-in.

## Roadmap

| Milestone | Area | Features |
| --- | --- | --- |
| v0.2.0 | **Settings** | Settings flyout (done, v0.1.200) · ~~GPU drawing for it~~ (measured, not needed, v0.1.300) · Separate size settings (done, v0.1.400) |
| v0.3.0 | **betterUI Start menu** | [Replace the Windows Start flyout](#new-features): pinned apps, all apps, power options, search, the Windows key |
| v0.4.0 | **Menus and flyouts** | [Dark right-click menus](#new-features) · [Hide volume and Bluetooth from the tray dropdown](#new-features) · [Adjustable flyout shadows](#new-features) · [Some tray icons are missing](#known-issues) |
| v0.5.0 | **Dock** | [Dock opacity setting](#new-features) · [Drag to rearrange dock icons](#new-features) |
| v0.6.0 | **Top bar** | [Start button on the top bar](#new-features) · ~~Show auto-hidden bar and dock over maximized windows~~ (done, v0.1.401) · [Auto-hidden bar covers maximized windows](#known-issues) (research first) |
| v0.7.0 | **Motion polish** | [Motion polish](#motion-polish) · [Animate dock icons in](#new-features) |
| v0.8.0 | **Themes** | [Themes](#new-features) · [Glass styles](#new-features) · [Square or rounded corners](#new-features) |
| v0.9.0 | **Release prep** | Signing (see [Still open: how v1.0.0 is signed](#still-open-how-v100-is-signed)) · the release candidate |
| v1.0.0 | **Public release** | No new features: fixes from the release candidate, a last full acceptance test (second monitor included), then the signed public release |

**After v1.0.0**, one area per minor version, order to be decided: **Media and
mic** (now playing, one key to mute the mic, mic and camera in use) and **Dock
extras** (app menus, pin sync with the Windows taskbar, custom icons,
magnification).

**Dropped:** *Hide the dock while Start is open*. betterUI's own Start menu
(v0.3) places itself above the dock, so the stopgap isn't needed.

### Next: v0.2.0, settings

| Release | Feature | Performance | Security |
| --- | --- | --- | --- |
| v0.1.200 | **Settings flyout** *(done)*, like the bar's other dropdowns and drawn in software. Opens from *Settings…* on the bar's right-click menu (under the bar) and the dock's (above the dock), or with `betterui.exe --settings` (which tells the copy already running to open it). Tabs: *Bar* (opacity, blur, visibility), *Dock* (show the dock, Start button, visibility), *Tray* (on or off), *General* (Start with Windows, open the log folder, version). Every change applies at once, with no Save button; the right-click menu items stay. It scrolls if a tab grows taller than the screen allows. Its switches, slider, choice buttons and scrolling are reused by the Start menu in v0.3. | About 5 MB more after it first opens (14.1 to 19.3 MB measured), kept like the other dropdowns: opening it again adds nothing. No CPU while closed. | Settings are saved only through the existing `config.ini` save (temp file, then rename), with values clamped as when the file is read. `--settings` sends the running copy a message that carries no data. |
| v0.1.300 | **GPU drawing for the settings flyout** *(done: measured, not needed, so it stays software)*. This version also made the README user-facing and moved these notes here. See [Settings flyout drawing, measured](#settings-flyout-drawing-measured). | Nothing new. The GPU would have cost about 52 MB and 9 threads for as long as betterUI runs. | Nothing new. |
| v0.1.400 | **Separate size settings** *(done)*: a *Height* slider on the settings flyout's *Bar* tab (24–48 px, default 32) and an *Icon size* slider on its *Dock* tab (24–64 px, default 30), in steps of 2, and `bar_height` and `dock_icon_size` in `config.ini`. Both are logical pixels, so they still grow with the display scale; the bar's text and buttons and the whole dock scale with them. An open settings flyout moves with the bar or dock it opened from. | Changing a size redraws the bar and reloads the dock's icons at the new size, once per slider step; icons of the old size are dropped, so dragging the slider doesn't pile up memory. Nothing ongoing. | Sizes are clamped to a sane range, so a hand-edited `config.ini` can't make a 0 px or screen-sized bar. |
| **v0.2.0** | **UAT, then release.** The full checklist, a new *Settings* section (every option works from the flyout, changes reach every monitor's bar, `--settings` with and without betterUI running, sizes at 100% and 150% scaling), and the open checks S-08 and D-20. Fixes ship as fix versions (e.g. `v0.1.401`) and are re-tested. | Idle CPU and memory compared with v0.1.1. | No network connections; no personal paths in the log. |

### Later milestones

Features in planned order. Version numbers are given when a milestone starts,
since fixes in between shift them.

- **v0.3.0, Start menu:** pinned apps, all apps and power options (opens from
  the dock's Start button) · search · the Windows key opens it. Done means
  Start no longer opens against the dock.
- **v0.4.0, Menus and flyouts:** dark right-click menus · hide volume and
  Bluetooth from the tray dropdown · adjustable flyout shadows · missing tray
  icons (research and fix, or document).
- **v0.5.0, Dock:** dock opacity setting (on the settings flyout) · drag to
  rearrange dock icons.
- **v0.6.0, Top bar:** Start button on the top bar · make room for the
  auto-hidden bar (a [known issue](#known-issues): find what resets the work
  area first).
- **v0.7.0, Motion polish** (numbers are the rules in [Motion polish](#motion-polish)):
  1. Follow Windows' *Animation effects* setting; flyouts open and close with
     ease-out, from 95% scale, exits shorter (rules 1, 2, 10, 15).
  2. Press feedback and sliders (4, 5, 14).
  3. Lists and tabs: staggered rows, crossfading tabs, rubber-band ends (3, 6, 16, 19).
  4. State changes: crossfading icons, tiles filling from the click point, a
     confirming pulse (8, 17, 18).
  5. Dock motion: new icons animate in, icons slide to make room, pins travel
     on a curve (7, 9).
  6. Flyouts grow out of the bar button that opened them and shrink back (11, 12, 20).
- **v0.8.0, Themes:** colour, font and shape themes · glass styles (frosted,
  Mica, Acrylic or matte) · square or rounded corners.
- **v0.9.0, Release prep:** a Store test package *or* code signing in CI ·
  the MSIX build and Store listing *or* an opt-in "new version available"
  notice · UAT on the signed build: the release candidate.

### Still open: how v1.0.0 is signed

| | Microsoft Store | Signed download (GitHub) |
| --- | --- | --- |
| **betterUI's performance** | Same as the download. | Same as the Store. |
| **Impact on the PC** | Clean install and uninstall. | As today: a single exe. |
| **Security** | Microsoft signs the package and handles updates; no updater of our own. | A signing key kept safe in CI, every signing request approved by hand. A "new version" check is a network connection, so it must be opt-in or left out. |
| **Everything else** | Every release waits for Store review (Seelen UI reports 1–3 business days), so an urgent fix can't ship the same day. Packaging must keep start-at-sign-in, `%APPDATA%` (redirected for packaged apps) and the watchdog working: the test package checks that. | Signing costs money every year, and SmartScreen warns about a new signed app until it builds a reputation. Releases go out when you decide. |

The SignPath Foundation application was not approved. The Store accepts
taskbar replacements (Seelen UI, which hides the taskbar too, is listed). The
Store test package is cheap, so it can move earlier to get the answer sooner.

### Watch-outs per area

| Area | Build it this way | Avoid |
| --- | --- | --- |
| Start menu | A keyboard hook that only checks for the Windows key and returns at once. Search launches only apps from the list betterUI found. Measure software against GPU drawing (it's larger than the settings flyout). | Doing work inside the hook (every key press on the PC waits for it, and Windows removes slow hooks); passing typed text to a command line. Antivirus may still flag the hook, since keyloggers use the same API. |
| Menus and flyouts | Owner-drawn dark menus; let Windows (DWM) draw flyout shadows | The undocumented dark-mode switch in `uxtheme.dll` (can break with a Windows update); a blurred shadow drawn in software (adds to every frame) |
| Dock | Save `dock_pins.txt` to a temp file, then rename it | Writing in place: a crash mid-save loses the pins |
| Top bar | Reuse the 100 ms cursor check the bar and dock already run | A low-level mouse hook: runs for every mouse move on the PC, and antivirus tools watch for it |
| Motion polish | Animate only during a transition, so idle CPU stays near zero; switch instantly when *Animation effects* is off | Timers that keep running between animations; full-screen or large-window animation in software (about 18 ms per frame at full screen) |
| Themes | Glass through Windows (DWM: Mica, Acrylic), which costs betterUI nothing; check every value in a theme file | Blur drawn in software; downloading themes from the internet |

## Drawing: software or GPU

Everything draws in software (`D2D1_RENDER_TARGET_TYPE_SOFTWARE` in
`src/ui/render.rs`), so the graphics driver is never loaded. Bar and dock
slides are paced by `DwmFlush` (`src/shell/slide.rs`), which doesn't need the
GPU. Loading the GPU driver costs about 52–60 MB and 9–13 threads for as long
as betterUI runs: the memory doesn't come back when the render target is
dropped.

Whole-process CPU per frame of a typical scene (32-core PC, NVIDIA GPU, 2560×1440):

| Surface | GPU | Software |
| --- | --- | --- |
| Dock 320×56 | ~590 µs | ~130 µs |
| Bar 2560×32 | ~780 µs | ~130 µs |
| Flyout 360×420 | ~590 µs | ~1.1 ms |
| Start menu 640×720 (estimate) | ~0.9 ms | ~2.1 ms |
| Full screen 2560×1440 | ~1.8 ms | ~18 ms |

**Rule:** keep the bar, dock and flyouts on software. Measure each new surface
in both modes, and use the GPU only if it animates continuously (software cost
× refresh rate over ~2% of a core), is large and scrolls or animates often, or
draws its own blur. Blur that Windows draws (DWM, as the bar and dock use)
costs nothing. If the GPU is added, load one device once and share it, fall
back to software if it can't be made (Remote Desktop, a driver reset), and
measure the driver's load time (about 0.15 s on the PC above).

### Settings flyout drawing, measured

Measured 2026-12-03 for v0.1.300 (same PC, 100% scaling): the settings flyout
painted 400 times per tab, software against GPU, twice.

| | Software | GPU |
| --- | --- | --- |
| Per frame, 380×354 (*Bar* tab) | ~0.5 ms | ~0.5–0.7 ms CPU (frames wait for the screen refresh) |
| Per frame, 380×212 (*General* tab) | ~0.4 ms | ~0.4–0.5 ms CPU |
| First paint | under 1 ms | ~150–170 ms (loads the graphics driver) |
| Memory and threads | +3 MB, no new threads | +52 MB private and +9 threads |
| After the flyout closes | | Memory and threads stay: the driver stays loaded |

At this size software is as fast as the GPU, and the GPU would freeze the
first open for about 0.15 s and keep 52 MB for as long as betterUI runs, so
the settings flyout stays software. No tab scrolls at 100% scaling today (all
fit within the 560 px limit); a frame scales with the flyout's area, so at
150% it is about 1 ms, still fine while scrolling.

## Versions

Merging a PR tags that commit `v<version>`. From `v0.1.102` on, only
milestones (`x.y.0`) are published on the Releases page; the exe for every
version in between is in its GitHub Actions run, under the *betterui*
artifact. Releases before `v0.1.0` are pre-releases. `v0.1.0` is the MVP,
tested on a real PC.

Numbering rules (the last number must always count up):

- **Features** take the next version: `v0.0.5`.
- **Bug fixes** add two digits to the feature they fix: `v0.0.501`, `v0.0.502`, …
- **The next feature after any bug fix** moves to the next hundred: `v0.0.600`
  (its fixes are `v0.0.601`, …), because `v0.0.6` would count lower than `v0.0.502`.

Toward `v0.2.0` features are `v0.1.200`, `v0.1.300`, … because `v0.1.101` and
`v0.1.102` (docs and CI) came first.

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
| v0.1.300 | *(tag only)* README made user-facing; development notes moved to `docs/CLAUDE.md` and tidied. GPU drawing for the settings flyout measured and not needed |
| v0.1.400 | *(tag only)* Separate size settings: the bar's height and the dock's icon size, on the settings flyout's *Bar* and *Dock* tabs or as `bar_height` and `dock_icon_size` in `config.ini` |
| v0.1.401 | *(tag only)* Fixes: with the bar on *Always*, its strip is kept after switching visibility (Explorer accepts the strip but doesn't apply it while its taskbar is hidden, so betterUI sets the work area itself, checks it every second and gives it back when leaving *Always*); the auto-hidden bar and dock show over maximized windows (they were taken for fullscreen apps) |
| v0.1.402 | *(tag only)* Fixes from a code audit: the bar or dock no longer sticks half way if its right-click menu opens while it slides; a flyout too wide for its monitor no longer ends betterUI; the auto-hidden bar stays while the settings flyout is open; dock pins can be saved again once `dock_pins.txt` is readable; *Start with Windows* shows what Windows really has; apps started from the dock by their exe start in their own folder; `config.ini` values work in any case; `log.txt` keeps to file names; `schtasks.exe` is run by its full path; old icon sizes no longer stay in memory; the bar and dock keep running while their right-click menu is open; quick clicks on Wi-Fi or Bluetooth are carried out in order. CI: only the new *release* job, after a merge, can write to the repository |
| v0.1.403 | *(tag only)* Tidying, no change in behaviour: the flyouts share their tab strip (`ui/controls.rs`) and their rows and sliders (`flyouts/widgets.rs`, `Rows`), and no function is over 60 lines |
| v0.1.404 | *(tag only)* Fixes from a second audit: an app that has stopped responding, or one that is slow to open, no longer freezes the bar and dock; changing the volume leaves devices muted on their own muted; a dock with many apps shrinks to fit the screen; Store apps with several windows keep their place on the dock; the audio flyout scrolls when it is taller than the screen; the auto-hidden dock stays while its settings are open and follows the Windows accent colour; every list that could grow without end has a limit (things opening at once, tray icons, remembered names). CI: a release needs the smoke test to pass and is published with `gh` |

v0.0.1 was never published on its own (its PR merged together with v0.0.2's), so v0.0.2 is the first release. Versions marked *(tag only)* have no release on the Releases page.

## Future work

### Known issues

Found while testing on a real Windows 11 PC and not fixed yet. The README's
*Known issues* section is the short version for users.

| Issue | Notes | Fixed in |
| --- | --- | --- |
| **Code signing** | Builds are unsigned, so Smart App Control blocks them. | v0.9 ([how it's signed](#still-open-how-v100-is-signed)) |
| **Start opens touching the dock** | Windows places Start where its own (hidden) taskbar would be, so it opens against the dock (on older Windows 11 builds, partly over it). betterUI doesn't move it: the window hook that did cost about 1% of a core on every mouse move and didn't work on newer builds. | v0.3 (betterUI's own Start menu) |
| **Some tray icons are missing** | Icons of apps running with higher rights (e.g. NVIDIA's) don't appear in the tray dropdown, likely because they don't receive betterUI's request to re-send their icons. They are still in the Windows tray after quitting. | v0.4 |
| **Unreproduced: S-08 and D-20** | Seen once in an automated run, not by the owner: some taskbar pins missing from the dock on first run, and focus lost after a dock right-click menu. Checked again in the next UAT. | v0.2 UAT |
| **Auto-hidden bar covers maximized windows** | With the bar on *Auto-hide*, it slides in over the top of a maximized window instead of pushing it down. Five ways of reserving the strip while the bar is out were tried in v0.1.401 (setting the work area; registering as an app bar; not reporting the slide to Explorer; both; only once fully in): each time the work area was reset to the whole screen within about a second, and the window jumped up and down. Next step: log the work area to the millisecond against betterUI's 300 ms check that keeps the Windows taskbar hidden, the likeliest trigger. *Always* keeps its strip. | v0.6 (research first) |

Tested on real hardware and working: multiple monitors, brightness on DDC/CI
monitors, tray click forwarding, the dock divider and icon fixes (v0.0.803),
dock pin matching and Steam (v0.0.804), starting at sign-in (v0.0.805).

### New features

| Feature | Planned | Notes |
| --- | --- | --- |
| **Separate size settings** | Done (v0.1.400) | Set the size of dock icons and the height of the top bar independently, instead of both following Windows' display scale. |
| **Replace the Windows Start flyout** | v0.3 | betterUI's own Start menu, drawn like the rest of the shell: pinned apps, all apps, search and power options. Opens from the dock's Start button and the Windows key. Because betterUI places it, it also stops Start opening against the dock. |
| **Dark right-click menus** | v0.4 | The flyouts already match the dock's colour, but right-clicking the bar or the dock opens a white Windows menu. Draw those menus dark too, so the whole shell matches. |
| **Hide volume and Bluetooth from the tray dropdown** | v0.4 | Explorer's own volume and Bluetooth icons duplicate betterUI's volume and Bluetooth buttons, so leave them out of the tray dropdown. |
| **Adjustable flyout shadows** | v0.4 | The shadows around the flyouts are barely visible at any bar opacity and look unfinished. Add a setting (settings flyout and `config.ini`) to make them more or less pronounced. |
| **Dock opacity setting** | v0.5 | A *Dock opacity* slider on the settings flyout's *Dock* tab (and in `config.ini`), like *Bar opacity* (20–100%). Today the dock follows the bar's opacity, at 40% or more. |
| **Drag to rearrange dock icons** | v0.5 | Drag a pinned icon along the dock to change its place; the new order is saved to `dock_pins.txt`. Today the order can only be changed by editing that file. |
| **Start button on the top bar** | v0.6 | A clickable Start button at the left end of the top bar too (the dock has one since v0.0.900). |
| **Show auto-hidden bar and dock over maximized windows** | Done (v0.1.401) | With auto-hide on (and "hide when a window covers it" off), touching the screen edge doesn't bring the bar or dock up over a maximized window. Pressing the Windows key works for now. |
| **Motion polish** | v0.7 | Small animations that make the bar, flyouts and dock feel smooth. See [Motion polish](#motion-polish). |
| **Animate dock icons in** | v0.7 | A newly opened app's icon pops onto the dock. Slide or fade it in, the way the Windows taskbar animates new buttons up from the bottom. |
| **Themes** | v0.8 | Selectable colour, font and shape themes for the bar, flyouts and dock, beyond the current opacity and blur settings. |
| **Glass styles** | v0.8 | Choose how the bar, flyouts and dock are filled: frosted, Windows 11 Mica or Acrylic, or matte, alongside today's opacity and blur. Part of Themes. |
| **Square or rounded corners** | v0.8 | A setting to choose square or rounded corners for betterUI's own flyouts and dock. |
| **Microsoft Store release** | v0.9, if chosen | Publish betterUI to the Microsoft Store as an MSIX package, which Microsoft signs. One of the two signing routes (see [Still open](#still-open-how-v100-is-signed)). |
| **Now playing** | After v1.0 | Show the current track (title, artist, album art) with play/pause/skip controls from any app that reports to Windows' media controls (Spotify, browsers, …), in the audio flyout or as a small bar item. Uses Windows' own media session API, so it stays local. |
| **One key to mute the mic** | After v1.0 | A global hotkey that mutes or unmutes the default microphone in every app, with a muted-mic icon on the bar while it's off. |
| **Mic and camera in use** | After v1.0 | A small indicator on the bar while any app is using the microphone or camera, with the app's name on hover. |
| **App menus on the dock** | After v1.0 | Right-clicking an app on the dock shows its own tasks and recent items, like the Windows taskbar's jump lists (e.g. Steam's Library, Friends and recently played games). |
| **Sync pins with the Windows taskbar** | After v1.0 | Apps pinned to the Windows taskbar show up pinned on the dock, and pinning or unpinning on the dock does the same on the Windows taskbar, so the two lists stay the same both ways. |
| **Custom app icons** | After v1.0 | A section in betterUI's settings to choose your own icon for any app on the dock, replacing the one Windows provides. |
| **Dock magnification** | After v1.0 | Optional, off by default: dock icons grow as the mouse passes over them, as on macOS. |

**Settled:** *betterUI settings in Windows 11 Settings.* Windows has no
supported way for other apps to add a page inside Settings, so betterUI has
its own settings flyout instead (v0.1.200). Related-settings links are on
hold; once betterUI is on the Microsoft Store, look at the Store app's
*Advanced options* page in Windows Settings.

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

The 20 animation rules below come from a popular checklist for good UI motion,
each mapped to where it would apply in betterUI. Planned for `v0.7.0` (see
[Later milestones](#later-milestones)). Today only the bar and dock slide in and out.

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
