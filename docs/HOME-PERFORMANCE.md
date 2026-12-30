# Home motion and compositor cost

## What changed

On a horizontal taskbar, Home keeps its live glass at the final size. The foreground moves 10 logical pixels away from the taskbar over 112 ms as the panel fades in over 140 ms. Closing fades the panel in place over 112 ms. These are default durations. The existing motion speed setting scales them. A reversal resumes the current opacity without restarting the rise. Reduced motion skips the transition. Vertical taskbars retain their existing island transition.

The two border visuals now follow the panel bounds with a one-pixel guard for high contrast. The geometry and stroke insets are unchanged. This applies to all surfaces using the shared glass renderer. Wallpaper still uses the full overlay for alignment. The live backdrop, refraction paths, tint, grain, shadow and render resolution keep their existing settings. Only the optical layers survive a close. Home rebuilds its controls on each open.

## Design references

- [Microsoft's visual layer](https://learn.microsoft.com/en-us/windows/apps/develop/composition/visual-layer) supports animations independent of the app thread. Home starts a compositor animation without a per-frame Rust timer. [Composition brushes](https://learn.microsoft.com/en-us/windows/uwp/graphics/composition-brushes) sample behind a surface for backdrop effects. Holding those sample bounds still is a performance hypothesis to test on each GPU.
- [Wayland surface damage](https://wayland.freedesktop.org/docs/html/apa.html#protocol-spec-wl_surface-request-damage_buffer) describes changes in buffer coordinates. The design takeaway here is to keep the affected region small. Windows chooses its own damage tracking, so the smaller visual bounds alone cannot prove a GPU saving.
- [GNOME libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1-latest/class.Animation.html) skips animation for unmapped widgets and respects the desktop animation preference. Keep the same reduced-motion behavior in Home and avoid recurring work while hidden.

## Repeatable desktop check

1. Use the same display, refresh rate, scaling, wallpaper, power mode, Home content and foreground app. Wait for builds to finish. Keep the pointer still after revealing the taskbar.
2. Invoke Home through Windows UI Automation, wait 225 ms, verify its Settings control, press Escape and verify dismissal. Repeat for 10 seconds. Sample the 3D GPU engine counters for Smooth and Desktop Window Manager (DWM) separately at one-second intervals, nine samples per pass. DWM includes the whole desktop.
3. Run the same interaction separately for frame timing. Record [DXGI desktop update timestamps](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info) for dirty rectangles intersecting the panel interior. Use 140 ms after the first update for opening and 112 ms for closing. Skip transitions whose first update is over 110 ms late or whose observation window is incomplete. Count intervals over 25 ms and report coverage.
4. Check early reversals and stable taskbar positions. Check Stash and To do, then restore the initial tab. For visual review, compare light and dark desktops, high contrast, wallpaper alignment and disabled motion.

The target on a 60 Hz display is 16.67 ms per frame. These short windows estimate desktop region update cadence. They exclude first-response latency, can include other apps and can read slightly above 60 FPS. They cannot certify every displayed frame or isolate Home's contribution to DWM.

## Local measurements

Intel Iris Xe, 2880 × 1620 at 60 Hz, 200% scaling. Each row pairs a GPU run with a separate frame capture. Cycles count open/close pairs in the GPU run. Coverage counts sampled transitions in the capture.

| Build and pass | Cycles | Smooth 3D | DWM 3D | Coverage | Region FPS | p95 ms | p99 ms | Over 25 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| aa5f49b 1 | 17 | 0.74% | 27.38% | 24/26 | 60.08 | 19.36 | 22.17 | 1/170 |
| aa5f49b 2 | 17 | 0.65% | 26.36% | 23/24 | 59.26 | 21.27 | 27.20 | 2/161 |
| aa5f49b 3 | 17 | 0.81% | 26.72% | 22/24 | 56.87 | 23.20 | 34.29 | 7/149 |

Baseline pooled across 480 intervals was approximately 58.78 FPS, with 10 intervals over 25 ms. The three-run mean was 26.82% for DWM and 0.73% for Smooth.

The new build's automated test exercises 60 interrupted transitions in both directions, delayed hide cancellation, reduced motion and wallpaper sampling after resize. This tests compositor state independently of displayed frame timing. Windows denied access to the interactive desktop after baseline capture. The new build still needs live measurements before claiming lower DWM usage or sustained 60 FPS.

## Follow-up UX experiments

- Follow [KDE's layout guidance](https://develop.kde.org/hig/layout_and_nav/) by grouping the date and next appointment together and using spacing to separate media from notifications. Check the reading and tab order in both text directions.
- Keep the active tab and keyboard focus anchored when a notification arrives. Check with a screen reader during a burst of messages.
- Try revealing expanded media controls only on focus or pointer entry. Preserve a visible play button and reserve the same height so the tab row stays under the pointer.
- Test a lighter transition on battery by moving only the title and keeping the list stationary. Compare frame tails and energy use before changing the default. Keep the same glass material in both variants.
