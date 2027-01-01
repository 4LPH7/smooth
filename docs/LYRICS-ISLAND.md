# Pinned lyrics

Drag the lyric to the top of the screen and release to dock it. Hover over the island to see artwork, track details, playback controls and a seek bar for tracks with a known duration. Drag the lyric down to detach it. A short pull returns it to the dock.

## What guided the interaction

| Reference | Takeaway for Smooth |
| --- | --- |
| [Apple Live Activities](https://developer.apple.com/design/human-interface-guidelines/live-activities) and [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) | Keep the current line readable during expansion. The glass opens below it, leaving room for the controls. |
| [Notch for macOS](https://github.com/spitfiresb/notch) and [Boring Notch](https://github.com/TheBoredTeam/boring.notch) | Keep a visual connection between the compact view and playback controls. Smooth preserves the live bars and lyric while changing the space beneath them. |
| [Better Bar for Hyprland](https://github.com/pxllbt/better-bar) | Use a single audio source and avoid keeping a visualizer active during a pause. Smooth also respects power saving and reduced motion. |
| [Windows natural motion](https://learn.microsoft.com/en-us/windows/apps/develop/composition/natural-animations) and [Apple spring animations](https://developer.apple.com/videos/play/wwdc2023/10158/) | Allow motion to reverse in progress. Use a critically damped spring for the dock to settle without bouncing past the controls. |
| [W3C guidance on hover and focus](https://www.w3.org/WAI/WCAG21/Understanding/content-on-hover-or-focus.html) | Keep the player open as the pointer crosses into the controls or while a control has keyboard focus. Touch has its own timeout. |

## Checks when changing the layout

- Render `lyrics-docked` and `lyrics-expanded` with `smooth.exe --render`. Align their top centres. The lyric and bars should coincide, including for right-to-left text.
- Move the pointer between the lyric, Previous, Play, Next, Unpin and the seek bar. Cross an edge and return quickly. The 70 ms exit delay is a Smooth tuning choice. It should forgive small detours without delaying entry.
- Check a track without synced lyrics. Only the visualizer remains in the compact view. On hover the track information stays available. Unavailable skip actions stay dimmed.
- Check reduced motion, a paused track and a restart after docking. A notification should leave the lyric visible.
