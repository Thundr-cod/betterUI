# Drawing: software vs GPU

Decided 2026-12-03. Revisit when one of the features below is built.

## Today

- Everything draws in software (`D2D1_RENDER_TARGET_TYPE_SOFTWARE` in
  `src/ui/render.rs`). The GPU driver is never loaded.
- Bar and dock slides are paced by `DwmFlush` (`src/shell/slide.rs`), so
  frames line up with the screen refresh. This doesn't need the GPU.

## Measured (32-core PC, NVIDIA GPU, 2560×1440)

Whole-process CPU per frame of a typical scene:

| Surface | GPU | Software |
| --- | --- | --- |
| Dock 320×56 | ~590 µs | ~130 µs |
| Bar 2560×32 | ~780 µs | ~130 µs |
| Flyout 360×420 | ~590 µs | ~1.1 ms |
| Start menu 640×720 | ~0.9 ms | ~2.1 ms |
| Settings window 1000×700 | ~1.2 ms | ~4.2 ms |
| Full screen 2560×1440 | ~1.8 ms | ~18 ms |

Loading the GPU driver costs ~60 MB committed memory and 13 threads for as
long as it stays loaded. Load time hasn't been measured yet.

## Rule

Keep the bar and dock on software. For each new feature, measure its paint
in both modes and switch it to the GPU only if one of these holds:

- It animates continuously (a visualizer, a looping effect): software cost
  × refresh rate over ~2% of a core.
- It's large and scrolls or animates often (Start menu, settings window).
- It draws its own blur (Direct2D blur is slow in software). Blur that
  Windows draws (DWM backdrop, as the bar and dock use now) costs betterUI
  nothing and doesn't count.

| Feature | Expected pick | Why |
| --- | --- | --- |
| Settings window | Likely GPU while open | ~4 ms/frame in software while scrolling |
| Start menu | Likely GPU | ~2 ms/frame, and opening must be instant |
| Self-drawn blur | GPU | Slow in software |
| Visualizer | GPU | Runs every frame for as long as audio plays |
| Dynamic-island style bar/dock (short grow/shrink) | Software | Cost only during short animations |

## How the GPU would be added

Load one Direct3D/Direct2D device once and keep it, shared by every window
that opts in (`Gfx::new` takes a GPU/software choice; the bar and dock pass
software). Measure the driver's load time first: if it's noticeable, load it
when betterUI starts rather than when the Start menu first opens.
