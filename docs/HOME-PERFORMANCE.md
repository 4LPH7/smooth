# Home motion and compositor cost

## Progressive glass reveal

Home, Start, Quick Settings, Player and Settings open from the top down over 380 ms and close from the bottom up over about 296 ms at normal speed. A normalized critically damped curve drives the sweep. Reversing starts at the current position. The existing speed setting scales both durations. Reduced motion skips the effect. Solid backgrounds and unsupported effects fall back to a short fade. Alt+Tab, tooltips, folders and small menus keep their own transitions.

The taskbar and page stay in place. Windows Composition samples the foreground into a panel-sized surface. The live desktop backdrop stays in the window. Three overlapping Gaussian blur strips approximate the preview's continuous blur and refraction within the moving 42% band. Each strip samples the vertical projection at its center with a 38% displacement mix. The blur follows a cubic ramp with a 72 logical pixel scale.

At rest, Smooth removes the transition layers and clears the source visual. Repeated opens reuse one disconnected set of masks, brushes and geometry for the same panel shape, DPI and graphics device. A style change discards it. A failed source disconnect also discards the layers. Home rebuilds its controls on every opening.

For measurements use the full opening and closing intervals and test quick reversals separately.

## Previous motion and shared optimizations

On a horizontal taskbar, Home keeps its live glass at the final size. The foreground moves 10 logical pixels away from the taskbar over 112 ms as the panel fades in over 140 ms. Closing fades the panel in place over 112 ms. These are default durations. The existing motion speed setting scales them. A reversal resumes the current opacity without restarting the rise. Reduced motion skips the transition. Vertical taskbars retain their existing island transition.

Home releases its controls and input region at dismissal. For 350 ms after the closing fade, the transparent drawing window can keep its full height. A rapid reopen reuses that size. The existing timer for resizing the bar schedules a single check when the grace period ends. This avoids repeatedly resizing from 196 to 1620 physical pixels on the test desktop. A window picker may still see the larger transparent window briefly after dismissal.

The two border visuals now follow the panel bounds with a one-pixel guard for high contrast. The geometry and stroke insets are unchanged. This applies to all surfaces using the shared glass renderer. Wallpaper still uses the full overlay for alignment. The live backdrop, refraction paths, tint, grain, shadow and render resolution keep their existing settings. Only the optical layers survive a close. Home rebuilds its controls on each open.

## Design references

- [Microsoft's visual layer](https://learn.microsoft.com/en-us/windows/apps/develop/composition/visual-layer) supports animations independent of the app thread. Home starts a compositor animation without a per-frame Rust timer. [Composition brushes](https://learn.microsoft.com/en-us/windows/uwp/graphics/composition-brushes) sample behind a surface for backdrop effects. Holding those sample bounds still is a performance hypothesis to test on each GPU.
- [Wayland surface damage](https://wayland.freedesktop.org/docs/html/apa.html#protocol-spec-wl_surface-request-damage_buffer) describes changes in buffer coordinates. The design takeaway here is to keep the affected region small. Windows chooses its own damage tracking, so the smaller visual bounds alone cannot prove a GPU saving.
- [GNOME libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1-latest/class.Animation.html) skips animation for unmapped widgets and respects the desktop animation preference. Keep the same reduced-motion behavior in Home and avoid recurring work while hidden.

## Repeatable desktop check

1. Use the same display, refresh rate, scaling, wallpaper, power mode, Home content and foreground app. Wait for builds to finish. Keep the pointer still after revealing the taskbar.
2. Invoke Home through the clock in Windows UI Automation, wait 435 ms, verify its Settings control, press Escape, wait 355 ms and verify dismissal. Repeat for 10 seconds. Sample the 3D GPU engine counters for Smooth and Desktop Window Manager (DWM) separately at one-second intervals, nine samples per pass. DWM includes the whole desktop.
3. Run the same interaction separately for frame timing. Record [DXGI desktop update timestamps](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info) for dirty rectangles intersecting the panel interior. Use 380 ms after the first update for opening and 296 ms for closing at normal speed. Skip transitions whose first update is over 110 ms late or whose observation window is incomplete. Count intervals over 25 ms and report coverage.
4. Check early reversals and stable taskbar positions. Check Stash and To do, then restore the initial tab. For visual review, compare light and dark desktops, high contrast, wallpaper alignment and disabled motion.

The target on a 60 Hz display is 16.67 ms per frame. These short windows estimate desktop region update cadence. They exclude first-response latency, can include other apps and can read slightly above 60 FPS. They cannot certify every displayed frame or isolate Home's contribution to DWM.

## Local measurements

### Progressive reveal, 31 December 2026

Two 60 Hz desktop timing passes per build, followed separately by two GPU samples of 11 open/close cycles each. Each GPU pass collected nine one-second readings. Timing and GPU runs alternated. The blur strength, three sample strips, projection, panel resolution and spring timing stayed the same.

| Build | Transitions sampled | Region FPS | p95 / p99 (ms) | Intervals over 25 ms | Smooth 3D | DWM 3D |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Rebuild layers each time | 42/44 | 60.33 | 18.68 / 20.28 | 3/832 | 0.61% | 27.60% |
| Reuse disconnected layers | 43/44 | 60.53 | 18.31 / 20.05 | 0/854 | 0.65% | 28.48% |
| Additional moving clip | 43/46 | 59.64 | 19.23 / 32.24 | 12/835 | 0.63% | 26.16% |

We kept layer reuse for its steadier timing. The longest measured interval was 21.20 ms. These runs did not establish a GPU saving. The extra clip lowered the DWM average but produced more long update intervals and was removed. DWM activity depends on other windows, and the desktop can skip unchanged regions near the end of a sweep.

A separate check compared five vertical sections of the live Home panel with the settled frame. The top sharpened first on opening and cleared last on closing. Six interrupted closes at delays of 30–115 ms returned to the same panel bounds with all taskbar groups in place.

### Earlier motion

**Installed result, 30 December 2026.** With the resize delay, 98 open/close cycles across six GPU runs averaged 0.65% Smooth 3D. The separate frame captures covered 142 of 150 transitions. The pooled estimate was 59.73 FPS. The median interval was 16.51 ms, p95 was 20.21 ms and p99 was 29.78 ms. Intervals over 25 ms fell from 10/480 (2.08%) to 15/992 (1.51%). Occasional long frames remain.

The first three runs averaged 15.55% DWM with 4/505 long intervals. A second set starting with ChatGPT in front averaged 27.04% DWM with 11/487 long intervals. Its 58.87 FPS was close to the original baseline. Foreground content and desktop activity were not controlled across sets, so there is no demonstrated general reduction in DWM load. The median time from the automation request to the first region update across both sets was 19.98 ms, with a 34.55 ms p95. Other windows can contribute to that measure.

An additional check without the DWM synchronization probe measured 0.03% Smooth and 5.24% DWM at idle with the taskbar visible. During 16 more cycles it measured 0.68% Smooth and 26.63% DWM. This separate control is excluded from the six-run comparison.

Intel Iris Xe, 2880 × 1620 at 60 Hz, 200% scaling. Each row pairs a GPU run with a separate frame capture. Cycles count open/close pairs in the GPU run. Coverage counts sampled transitions in the capture.

| Build and pass | Cycles | Smooth 3D | DWM 3D | Coverage | Region FPS | p95 ms | p99 ms | Over 25 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| aa5f49b 1 | 17 | 0.74% | 27.38% | 24/26 | 60.08 | 19.36 | 22.17 | 1/170 |
| aa5f49b 2 | 17 | 0.65% | 26.36% | 23/24 | 59.26 | 21.27 | 27.20 | 2/161 |
| aa5f49b 3 | 17 | 0.81% | 26.72% | 22/24 | 56.87 | 23.20 | 34.29 | 7/149 |
| 04224a2 1 | 16 | 0.72% | 29.45% | 23/24 | 58.27 | 22.08 | 32.85 | 5/160 |
| 04224a2 2 | 16 | 0.79% | 28.92% | 23/24 | 58.10 | 22.58 | 30.33 | 4/157 |
| 04224a2 3 | 16 | 0.83% | 29.38% | 22/24 | 56.93 | 23.15 | 34.64 | 7/148 |
| Short fade 1 | 17 | 0.71% | 28.63% | 23/24 | 59.30 | 20.10 | 33.89 | 3/159 |
| Short fade 2 | 17 | 0.75% | 28.12% | 23/24 | 57.41 | 30.33 | 35.83 | 8/156 |
| Short fade 3 | 16 | 0.82% | 29.43% | 21/22 | 54.52 | 33.41 | 35.54 | 14/134 |
| Resize delay 1 | 15 | 0.73% | 14.00% | 24/24 | 60.29 | 18.61 | 29.31 | 2/167 |
| Resize delay 2 | 17 | 0.68% | 17.36% | 24/26 | 61.07 | 17.48 | 19.13 | 0/171 |
| Resize delay 3 | 17 | 0.61% | 15.28% | 24/26 | 60.35 | 18.42 | 33.08 | 2/167 |
| Resize delay 4 | 17 | 0.56% | 27.80% | 24/26 | 59.35 | 20.60 | 28.71 | 3/168 |
| Resize delay 5 | 16 | 0.64% | 27.10% | 23/24 | 58.96 | 21.57 | 31.27 | 3/159 |
| Resize delay 6 | 16 | 0.67% | 26.23% | 23/24 | 58.29 | 22.87 | 35.77 | 5/160 |

Baseline pooled across 480 intervals was approximately 58.78 FPS, with 10 intervals over 25 ms. The three-run mean was 26.82% for DWM and 0.73% for Smooth.

With the stationary backdrop and local borders alone, 04224a2 averaged 57.78 region FPS and 29.25% DWM. That run showed no improvement. It passed six live reopen checks at delays from 30 to 115 ms and six tab selections. The taskbar stayed in place. A separate run interrupted when the taskbar hid was discarded.

The short-fade experiment kept the visible part of the easing curve and ended at approximately 107 ms in and 85 ms out. Its three passes averaged 57.15 FPS with 25 of 449 intervals over 25 ms. We discarded it and restored the original timing. These earlier measurements use the same 140/112 ms observation windows.

The automated test exercises 60 interrupted transitions in both directions, delayed hide cancellation, reduced motion and wallpaper sampling after resize. This checks compositor state independently of displayed frame timing.

The previous build with the 350 ms resize delay passed 12 rapid reopen checks and 12 tab changes without moving Home or the taskbar. In three direct window checks, 240 ms after Escape, the transparent drawing window remained 1620 pixels tall while the input bounds had already returned to the 108-pixel taskbar. After settling, the drawing window returned to 196 pixels. Four narrow edge samples confirmed the rim remained visible. These samples do not establish pixel equivalence across desktops or themes.

## Follow-up UX experiments

- Follow [KDE's layout guidance](https://develop.kde.org/hig/layout_and_nav/) by grouping the date and next appointment together and using spacing to separate media from notifications. Check the reading and tab order in both text directions.
- Keep the active tab and keyboard focus anchored when a notification arrives. Check with a screen reader during a burst of messages.
- Try revealing expanded media controls only on focus or pointer entry. Preserve a visible play button and reserve the same height so the tab row stays under the pointer.
- Test a lighter transition on battery by moving only the title and keeping the list stationary. Compare frame tails and energy use before changing the default. Keep the same glass material in both variants.
