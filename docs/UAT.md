# betterUI user acceptance tests

The checklist every milestone (`x.y.0`) must pass before it ships, plus a new
section for the area that milestone finished. Test on a release exe, started
by double-clicking it.

**Last full run:** v0.1.0 (the MVP, build v0.0.918) passed 100%. S-08 and D-20
were added after it and are open for the next run. Sections added since then
(the settings flyout) are still to be written, for v0.2.0.

Mark each row **P** (pass), **F** (fail, note what happened) or **N/A** (hardware not present).
Files live in `%APPDATA%\betterUI\`: `config.ini`, `dock_pins.txt`, `log.txt`, `taskbar_state.txt` (only while the taskbar is hidden).

## Before you start

- Windows 11 PC. Note: Windows version, monitor count, scaling per monitor, Wi-Fi/Bluetooth present, any DDC/CI external monitor.
- Seelen UI (or any other taskbar replacement) is **not** running.
- Smart App Control may block the unsigned exe; allow it or turn SAC off for the test.
- Note your current Windows taskbar setting (auto-hide on/off) and pinned apps, so restore tests can be judged.
- Optional clean start: delete `%APPDATA%\betterUI\` to test first-run behaviour.

---

## 1. Start-up and quitting

| ID | Steps | Expected | Result |
|---|---|---|---|
| S-01 | Run `betterui.exe`. | Windows taskbar disappears on every monitor. A 32 px bar (at 100% scaling) appears across the top of every monitor and a dock at the bottom centre of the main monitor. | |
| S-02 | With betterUI running, maximize any window. | The window fills the screen below the bar (bar strip reserved) and down to the bottom edge (no empty strip where the taskbar was). | |
| S-03 | Run `betterui.exe` a second time. | Nothing new appears; still only one bar per monitor and one dock. | |
| S-04 | Right-click the bar → *Quit betterUI (restores taskbar)*. | Dock and bars disappear. Windows taskbar comes back within about 3 s, with your original auto-hide setting. `taskbar_state.txt` is gone. | |
| S-05 | Open the Start menu, then quit from the bar's menu while Start is still open (or right after). | Taskbar still comes back and stays visible after Start closes. | |
| S-06 | Quit, then immediately start betterUI again. | betterUI starts normally and hides the taskbar again. | |
| S-07 | First run only (no `%APPDATA%\betterUI\`). | Folder is created with `config.ini` defaults on first settings change, `dock_pins.txt` filled from your Windows taskbar pins, `log.txt` with a `betterUI <version> starting` line. | |
| S-08 | First run only, with pins on the Windows taskbar that have no shortcut file (e.g. Microsoft Store, Steam). | Every taskbar pin shows on the dock, these included. (Not reproduced by the owner; the 0.0.917 automated run found Microsoft Store, Steam and Claude missing.) | |

## 2. Recovery (taskbar must never stay lost)

| ID | Steps | Expected | Result |
|---|---|---|---|
| R-01 | Task Manager → find betterUI → *End task*. | Taskbar comes back within a few seconds (watchdog). `log.txt` says the watchdog restored it. | |
| R-02 | Taskbar auto-hide was **on** before betterUI: repeat R-01 and S-04. | Taskbar returns with auto-hide still on. | |
| R-03 | Leave the taskbar stuck hidden: in PowerShell run `Get-CimInstance Win32_Process -Filter "Name='betterui.exe'" | Select ProcessId, CommandLine`, end the process whose command line has `--watchdog=` first (`Stop-Process -Id <id>`), then the other one. Then run `betterui.exe --restore-taskbar` from a terminal. | Taskbar comes back with the original setting; betterUI does not start. | |
| R-04 | Restart Explorer (Task Manager → Windows Explorer → *Restart*). | Windows taskbar stays hidden. Bar stays at top; for 30 s after the restart maximized windows still stop below the bar. Tray icons reappear in the tray dropdown. | |
| R-05 | Sign out (or restart Windows) while betterUI runs, with *Start with Windows* off. | After signing back in, the normal Windows taskbar is there. | |

## 3. Start with Windows

| ID | Steps | Expected | Result |
|---|---|---|---|
| A-01 | Right-click the bar → *Start with Windows* (check it). | Task Scheduler has a task named **betterUI** for your user. Menu shows the item checked next time. | |
| A-02 | Sign out and back in (or reboot). | betterUI appears right at sign-in; the Windows taskbar shows briefly at most. Tray apps that start at sign-in show in betterUI's tray dropdown. | |
| A-03 | Uncheck *Start with Windows*, sign out and in. | betterUI does not start; the task is gone. | |
| A-04 | In a terminal: `betterui.exe --start-with-windows=on`, then `--start-with-windows=off`. | Task is created, then removed. betterUI itself does not start. | |
| A-05 | With the setting on, move the exe to another folder and delete the old copy; run the new copy. | Task now points to the new copy (log: "start with Windows now points to this copy of betterUI"). | |

## 4. Top bar

| ID | Steps | Expected | Result |
|---|---|---|---|
| B-01 | Look at the left side. | RAM pill: memory icon + `used / total GB` (e.g. `7.4 / 16 GB`), updating every ~2 s. Network pill: `Wi-Fi`, `Ethernet`, `Connected` (other adapters) or dim `Offline`. | |
| B-02 | Unplug Ethernet / turn Wi-Fi off / reconnect. | Network label changes within ~2 s. With both Wi-Fi and Ethernet, it shows `Ethernet`. | |
| B-03 | Look at the centre. | Date and time like `Sat Nov 21   4:09 PM`, in your Windows language and 12/24-hour setting, ticking over at the minute. | |
| B-04 | Change Windows time format to 24-hour (or the reverse). | Clock follows within a second. | |
| B-05 | Look at the right side (right to left). | Speaker, control center, Bluetooth, tray arrow buttons. | |
| B-06 | Scroll the mouse wheel over the speaker button. | Volume changes 2% per notch; speaker icon changes between mute/0/low/mid/high glyphs. | |
| B-07 | Mute from the keyboard or Windows. | Speaker icon shows muted within ~1 s. | |
| B-08 | Right-click the bar. | Menu: *Bar opacity* ▸ (100–20%), *Bar visibility* ▸, *Blur behind bar*, *Settings…*, *Start with Windows*, *Quit betterUI (restores taskbar)*. Current choices are checked. | |
| B-09 | *Bar opacity* → 20%, then 100%. | Bar background turns nearly clear, then solid, on every monitor. Setting survives a restart. | |
| B-10 | Toggle *Blur behind bar*. | Blur behind the bar turns off/on on every monitor; survives a restart. | |

### Bar visibility

| ID | Steps | Expected | Result |
|---|---|---|---|
| BV-01 | *Bar visibility* → *Always show*. | Bar always visible; maximized windows stop below it. | |
| BV-02 | → *Auto-hide (show at top edge)*. | Bar slides up out of view; maximized windows now use the top strip. Touch the top edge of a monitor → that monitor's bar slides down; move away → it slides up. | |
| BV-03 | → *Hide when a window covers it*. | Bar stays shown until a window overlaps the top strip, then slides away. Touching the top edge brings it back. | |
| BV-04 | In BV-02/03 mode, open a flyout from the bar. | Bar stays shown while the flyout is open. | |
| BV-05 | Switch back to *Always show*. | Bar slides back and reserves its strip again. | |

## 5. Flyouts (common behaviour)

| ID | Steps | Expected | Result |
|---|---|---|---|
| F-01 | Click any of the four bar buttons. | Dark, rounded, blurred flyout opens just under the button, right-aligned to it, kept on screen. | |
| F-02 | Click the same button again. | Flyout closes. | |
| F-03 | Open one flyout, then click another button. | First closes, second opens (only one at a time). | |
| F-04 | Press Esc / click the desktop or another window. | Flyout closes. | |
| F-05 | Multi-monitor: click a button on the second monitor's bar. | Flyout opens on that monitor at that monitor's scaling. | |
| F-06 | Set bar opacity to 20%. Open flyouts. | Flyouts never get more see-through than 70% (still readable). | |

## 6. Audio flyout (speaker button)

| ID | Steps | Expected | Result |
|---|---|---|---|
| AU-01 | Open it. | *Devices* and *Mixer* tabs; Devices selected. | |
| AU-02 | Devices tab. | *Output*: volume slider + list of active output devices (alphabetical), default one highlighted with a check. *Input*: mic slider + input devices. No devices → "No devices found". | |
| AU-03 | Drag the output slider; click on the track. | Volume follows; bar icon updates; dragging above 0 un-mutes. | |
| AU-04 | Click the speaker icon left of the slider. | Toggles mute: icon shows muted and the slider fill turns grey but keeps its level. Bar icon matches. | |
| AU-05 | Click a non-default output device. | It becomes the default (check moves; Windows Sound settings agree, for apps, media and calls). | |
| AU-06 | Same for an input device and the mic mute icon. | Default mic changes; mic mutes/unmutes. | |
| AU-07 | Mouse wheel over a slider or its icon. | 2% per notch. | |
| AU-08 | With two output devices (e.g. headset Game + Chat), move the master slider. | Default device goes to the value; the other changes by the same ratio. | |
| AU-09 | Mixer tab with nothing playing. | *Master* slider, then a row for every app that has an audio session, idle ones too (as in the Windows volume mixer), with *System sounds* last. "No apps are using audio" only shows when no app has one. | |
| AU-10 | Play audio in 2+ apps (browser, Spotify, Discord). | One row per app (alphabetical, *System sounds* last), with its own slider and mute icon that only affect that app. An app using several devices is one row. | |
| AU-11 | Change volume in Windows while the flyout is open. | Flyout catches up within ~1 s. | |
| AU-12 | Plug in / unplug a headset while open. | Device list grows/shrinks and the flyout resizes. | |

## 7. Control center

| ID | Steps | Expected | Result |
|---|---|---|---|
| CC-01 | Open it. | Tiles *Wi-Fi*, *Bluetooth*, *Settings*; states show `…` briefly then `On`/`Off`/`Unavailable`; *Settings* tile says `Open`. On tiles use the Windows accent colour. | |
| CC-02 | Click *Wi-Fi* tile. | Wi-Fi turns off/on (matches Windows quick settings). | |
| CC-03 | Click *Bluetooth* tile. | Bluetooth turns off/on. | |
| CC-04 | PC without Wi-Fi or Bluetooth: click that tile. | Tile reads `Unavailable`; clicking opens the matching Settings page. | |
| CC-05 | Click *Settings* tile. | Windows Settings opens; flyout closes. | |
| CC-06 | External DDC/CI monitor: open from the bar on that monitor. | *Brightness* slider appears and changes the monitor's brightness (drag and wheel). Laptop screen / no DDC/CI: no brightness slider. | |
| CC-07 | Two monitors with DDC/CI: open on each. | Each controls its own monitor's brightness. | |
| CC-08 | *Volume* slider and its icon. | Same as master volume and mute in the audio flyout. No output device → "No audio output device". | |

## 8. Bluetooth flyout

| ID | Steps | Expected | Result |
|---|---|---|---|
| BT-01 | Open it. | Title *Bluetooth* with an on/off switch; "Loading…" briefly. | |
| BT-02 | Toggle the switch. | Bluetooth turns off/on; off shows "Turn on Bluetooth to use your devices". | |
| BT-03 | With paired devices. | Up to 8 devices, each `Connected` (highlighted, accent icon) or `Not connected`. None → "No paired devices". No adapter → "Bluetooth isn't available on this PC". | |
| BT-04 | Connect/disconnect a device (e.g. turn headphones on). | Status updates within ~2 s while open. | |
| BT-05 | Click *Bluetooth settings*. | Settings → Bluetooth opens. | |

Note: device rows only show status; connecting is done in Settings.

## 9. System tray dropdown

| ID | Steps | Expected | Result |
|---|---|---|---|
| T-01 | Click the tray arrow. | Grid of tray icons, 5 per row. Hint line "Click: open · Right-click: menu". Empty → "No tray icons". | |
| T-02 | Hover an icon. | Its tooltip's first line shows along the bottom. | |
| T-03 | Click an icon (e.g. Steam, Discord, OneDrive). | Dropdown closes; the app opens its window as on the Windows taskbar. | |
| T-04 | Right-click an icon. | The app's own tray menu appears and works. | |
| T-05 | Start/quit a tray app while the dropdown is open. | Icon appears/disappears and the grid resizes. | |
| T-06 | Quit betterUI. | All tray icons are present in the restored Windows taskbar. | |
| T-07 | Set `tray_enabled = false` in `config.ini`, restart betterUI. | No tray arrow on the bar. | |

## 10. Dock

| ID | Steps | Expected | Result |
|---|---|---|---|
| D-01 | Look at the dock. | Start button (blue Windows logo), pinned apps, a divider line, then other running apps. | |
| D-02 | Click a pinned app that isn't running. | App starts. | |
| D-03 | Click a running app that isn't in front. | Its window comes to the front (restored if minimized). | |
| D-04 | Click the app that is in front (one window). | It minimizes. | |
| D-05 | App with several windows, in front: click it repeatedly. | Cycles through its windows. | |
| D-06 | Middle-click an app. | Opens a new window/instance. | |
| D-07 | Running indicators. | Small dim dot under running apps; wider accent-coloured bar under the app in front. | |
| D-08 | Hover icons. | Highlight under the hovered icon / Start button. | |
| D-09 | Open and close apps. | Unpinned apps keep the order they first appeared in (don't jump around when switching focus); dock resizes and stays centred. | |
| D-10 | Right-click a running unpinned app. | *New window*, *Pin to dock*, *Close window* (or *Close all windows*), then visibility options, *Show Start button* and *Settings…*. | |
| D-11 | *Pin to dock*. | App moves to the pinned group; `dock_pins.txt` gains a line; survives a restart. | |
| D-12 | Right-click a pinned app → *Unpin from dock*. | Removed from pins (stays as a running app if open). | |
| D-13 | *Close window* / *Close all windows*. | The app's windows are asked to close (unsaved-changes prompts still appear). | |
| D-14 | Pin a packaged Store app with its own exe (Notepad, Photos). | Pinned and shows the app's real icon (not a generic one); still works after the app updates. | |
| D-14b | Open a UWP app (Calculator, Settings) and right-click its dock icon. | Shows as its own running icon named by its window title; menu has *Close window* but no *New window* / *Pin to dock* (current behaviour). | |
| D-15 | Pin Steam; open the Steam window; launch a Steam game. | Steam's windows group under the Steam pin; the game shows as its own icon. | |
| D-16 | Pin Discord (or Slack). | Discord window groups under the pin; clicking the pin starts Discord. | |
| D-17 | An app with no icon. | Tile with the app's first letter. | |
| D-18 | Edit `dock_pins.txt` (reorder lines, add a `#` comment), restart. | Dock follows the new order; comment ignored. | |
| D-19 | Bar opacity 20%. | Dock is never more see-through than 40%. (Code check: the dock reads opacity and blur only at start, so restart betterUI before judging.) | |
| D-20 | Type in an app, right-click the dock (then the bar), close the menu with Esc or by choosing an item. | The app you were typing in still has focus; typing goes on there. (Not reproduced by the owner; seen once in the 0.0.917 automated run.) | |

### Dock visibility

| ID | Steps | Expected | Result |
|---|---|---|---|
| DV-01 | Right-click dock → *Hide dock when a window covers it* (default). | Dock shown; slides down when a window overlaps it (e.g. maximize); comes back when the mouse touches the bottom edge near the dock. Minimized windows don't count. | |
| DV-02 | → *Auto-hide dock*. | Hidden until the mouse touches the bottom edge near the dock; hides again after leaving. | |
| DV-03 | → *Always show dock*. | Always shown (over maximized windows). | |
| DV-04 | Restart betterUI. | Dock mode is remembered (auto-hide starts hidden). | |

### Start button

| ID | Steps | Expected | Result |
|---|---|---|---|
| ST-01 | Click the Start button. | Start menu opens. (It opens against the dock: known issue until v0.3.) | |
| ST-02 | Press the Windows key. | Same as ST-01. | |
| ST-03 | Right-click the Start button. | Win+X (power user) menu opens. | |
| ST-04 | Right-click dock → uncheck *Show Start button*. | Button disappears, dock shrinks; remembered after restart. Win key still works. | |
| ST-05 | Open Start's power menu / right-click a tile in Start. | Those small menus stay where Windows puts them (not dragged down). | |

## 11. Fullscreen

| ID | Steps | Expected | Result |
|---|---|---|---|
| FS-01 | Play a video fullscreen (F11 in a browser / YouTube fullscreen). | Bar on that monitor and the dock hide. Exiting fullscreen brings them back. | |
| FS-02 | Fullscreen game (borderless and exclusive). | Same; no bar/dock flicker over the game; no input stolen. | |
| FS-03 | Fullscreen on monitor 2 only. | Only monitor 2's bar hides (dock hides only if it's on that monitor). | |

## 12. Monitors and scaling

| ID | Steps | Expected | Result |
|---|---|---|---|
| M-01 | Two or more monitors. | One bar per monitor; dock only on the main monitor. | |
| M-02 | Plug in / unplug a monitor while running. | Within ~1 s bars are added/removed; nothing left floating. | |
| M-03 | Change the main monitor in Settings → Display. | Dock moves to the new main monitor. | |
| M-04 | Change scaling (100% → 150%) on one monitor. | That bar redraws at the new size with sharp text; flyouts opened there are scaled too. | |
| M-05 | Change resolution / rotate a monitor. | Bar spans the new width; dock re-centres. | |
| M-06 | Sleep and wake the PC; lock and unlock. | Bar, dock and clock correct afterwards; taskbar still hidden. | |

## 13. Settings file

| ID | Steps | Expected | Result |
|---|---|---|---|
| C-01 | Open `config.ini` after changing a menu setting. | Readable `key = value` lines with comments: `bar_opacity`, `bar_blur`, `dock_enabled`, `dock_mode`, `dock_start`, `bar_mode`, `tray_enabled`. | |
| C-02 | Hand-edit values (e.g. `bar_opacity = 45%`, `bar_mode = autohide`), restart betterUI. | Changes apply (hand edits need a restart). | |
| C-03 | Set `dock_enabled = false`, restart. | No dock. | |
| C-04 | Bad values (`bar_opacity = 250`, `dock_mode = banana`). | Opacity clamps to 100; unknown mode falls back to the default (`smart` for dock, `always` for bar). No crash. | |
| C-05 | Change settings on the monitor-2 bar's menu. | All bars pick up the change; the dock's own settings are kept (bar and dock don't overwrite each other). | |

## 14. Performance and privacy

| ID | Steps | Expected | Result |
|---|---|---|---|
| P-01 | Idle for 5 min, Task Manager → Details. | betterUI CPU ~0%; memory a few MB to low tens of MB. | |
| P-02 | Leave running for a day of normal use. | `log.txt` hourly `memory:` lines don't keep climbing. No `PANIC` lines. | |
| P-03 | Hover/click around the dock quickly with many apps open. | Dock feels instant. `log.txt` has few or no `dock slow:` lines. | |
| P-04 | Resource Monitor → Network, filter betterui.exe. | No network connections. | |
| P-05 | Read `log.txt`. | No user name or full personal paths in dock pin lines (file names only). | |

---

## Known issues (don't file as new)

Not fixed yet; planned in [CLAUDE.md](CLAUDE.md#known-issues):

- **Unsigned build**: Smart App Control may block it (v0.9).
- **Start opens against the dock** (v0.3).
- **Some tray icons are missing**: apps running with higher rights, e.g. NVIDIA's (v0.4).
- **Auto-hide over maximized windows**: with auto-hide on, touching the screen edge doesn't bring the bar or dock up over a maximized window; the Windows key works (v0.6).
- Explorer's own volume and Bluetooth icons appear in the tray dropdown (v0.4).
- Right-click menus are white Windows menus (v0.4).
- The clock isn't clickable (no calendar or notification center; an idea, not planned).
