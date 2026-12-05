<p align="center">
  <img src="assets/betterui.svg" alt="betterUI logo: a U-shaped screen with a bar floating above it" width="112" height="112">
</p>

<h1 align="center">betterUI</h1>

<p align="center">A faster, lighter taskbar for your computer.</p>

A lightweight, native desktop shell for Windows 11: a top bar and a dock that
replace the Windows taskbar. Written in Rust against the Win32 API directly,
with no web view, so it starts instantly and uses about 15 MB of memory.

## What you get

- **Top bar** in place of the Windows taskbar, with a clock and a memory and
  network readout.
- **Audio flyout:** pick output and input devices, and set the volume of each app.
- **Control center:** Wi-Fi, Bluetooth, brightness and volume in one place,
  plus a Bluetooth device list.
- **Dock** with your pinned and open apps and a Start button. It can auto-hide,
  or hide when a window covers it.
- **System tray** in a dropdown on the bar.
- **Settings flyout** from the bar's or the dock's right-click menu.

## Getting it

Download `betterui.exe` from the newest release on the
[Releases page](https://github.com/Thundr-cod/betterUI/releases) and run it.
No installer and no other software needed. The exe isn't signed yet, so
Windows Smart App Control may block it (see the
[Code signing policy](#code-signing-policy)).

## Using it

- **Settings:** right-click the bar or the dock → *Settings…* (or run
  `betterui.exe --settings`). Tabs for the bar, the dock, the tray and general
  options; every change applies at once. Settings are saved in
  `%APPDATA%\betterUI\config.ini`.
- **Multiple monitors:** every monitor gets its own bar. Flyouts open on the
  monitor you clicked. The dock stays on the main monitor.
- **Quit:** right-click the bar → *Quit betterUI*. The Windows taskbar comes back.
- **Start with Windows:** turn it on in Settings (*General*) or from the bar's
  right-click menu. betterUI then starts the moment you sign in, before the
  Windows taskbar can show, through a task named *betterUI* in Task Scheduler
  (no admin rights needed). From a terminal:
  `betterui.exe --start-with-windows=on` (or `off`).
- **Bar visibility:** always show (keeps its strip at the top), auto-hide
  (appears when the mouse touches the top edge), or hide when a window covers
  it. In Settings (*Bar*) or the bar's right-click menu.
- **Look:** bar opacity and blur behind the bar, in Settings (*Bar*)
  or the bar's right-click menu. Flyouts and the dock follow the bar's opacity.
- **Sizes:** the bar's height and the dock's icon size, each on its own, in
  Settings (*Bar* and *Dock*). Both still grow with Windows' display scale.
- **Dock:** click an app to open or focus it (click again to minimize),
  middle-click for a new window, right-click to pin/unpin, close, or change
  when the dock hides. It starts with your taskbar pins; the list lives in
  `%APPDATA%\betterUI\dock_pins.txt`.
- **Start button:** the button at the left end of the dock opens Start;
  right-click it for the Win+X menu. Hide it in Settings (*Dock*).
- **System tray:** the arrow button on the bar opens your tray icons. Click
  an icon to open its app, right-click for its menu, hover to see its
  tooltip. Turn it off in Settings (*Tray*).
- **If the taskbar is ever stuck hidden** (for example betterUI was killed from
  Task Manager), run this in a terminal from the folder with the exe:

  ```
  betterui.exe --restore-taskbar
  ```

  This restores your original taskbar settings, including auto-hide.
- **Logs:** `%APPDATA%\betterUI\log.txt`, or *Open folder* in Settings
  (*General*).

## Known issues

- **Smart App Control blocks betterUI**, because the exe isn't signed yet.
- **Start opens right against the dock**, because Windows places it where its
  own hidden taskbar would be. betterUI's own Start menu will fix this.
- **The auto-hidden bar covers maximized windows**: with the bar on
  *Auto-hide*, it slides in over the top of a maximized window instead of
  making room. Set the bar to *Always* to keep its space free.

## Coming next

- **v0.2:** finished settings, with separate dock icon size and bar height
- **v0.3:** betterUI's own Start menu
- **v0.4:** dark right-click menus and tidier flyouts
- **v0.5:** dock opacity and drag to rearrange dock icons
- **v0.6:** a Start button on the top bar, and an auto-hidden bar that makes room for maximized windows
- **v0.7:** smoother animations
- **v0.8:** themes and glass styles
- **v1.0:** the signed public release

## Building from source

Install Rust (https://rustup.rs) and the Visual Studio C++ Build Tools, then
run `cargo build --release`. Development notes, the full roadmap and version
history are in [docs/CLAUDE.md](docs/CLAUDE.md).

## Code signing policy

*Status: builds are unsigned.* The application to the SignPath Foundation
open-source program was not approved; signing is planned for v1.0 (see
[Coming next](#coming-next)). Until then, Windows Smart App Control may
block `betterui.exe`.

When signing is added, only binaries built by this repository's GitHub Actions
workflow from the source code in this repository will be signed, and every
signing request will be approved by hand.

Team roles:

- **Committers and reviewers:** [Thundr-cod](https://github.com/Thundr-cod)
- **Approvers:** [Thundr-cod](https://github.com/Thundr-cod)

Changes from anyone outside the list above are reviewed before they are merged.

## Privacy policy

betterUI does not collect, store or send any personal data. It makes no
network connections of its own: the network readout on the bar only reads
your PC's local connection status. Settings and logs stay on your PC in
`%APPDATA%\betterUI\`.

## License

betterUI is free software, licensed under the
[GNU General Public License v3.0](LICENSE). Copyright (C) 2026 Thundr-cod.
