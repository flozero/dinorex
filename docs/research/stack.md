# Technical base

Checked on 2026-12-28 (Rust 1.100, Zig 0.17.1, Hyprland 0.57.2, sway 1.12). The proof is in `stack/`.

**Decision: vendor the fork's patched GPUI 0.3.14, take the terminal from crates.io (`ghostty-vt` 0.9.0), and build for Wayland only.**

![proof](stack/shot-1.png)

`shot-1.png` and `shot-2.png` come from a headless sway: borderless window, rounded panes, a spring in two states, a ghostty grid (colors, ligatures, wide text, emoji, box drawing, Nerd Font icons) and a second window through layer-shell.

## 1. What to take from where

From `flozero/herdr-app`, branch `florentg/editor-lsp-api`, commit `b1e0c7888e7d584e59e4ab3dd1f89c0e7cfc4367`. All Apache-2.0. Sizes are without examples, benches and test assets.

| Folder | Size | Why |
| --- | --- | --- |
| `vendor/gpui-pre` | 3.7 MB | 13 patches: exact terminal cells (`with_cell_positions`, `font_table`), bounded image cache, window capture |
| `vendor/gpui-pre-linux` | 0.7 MB | 8 patches: dead keys, dark first frame, tiling size, first `wl_seat` |
| `vendor/gpui-pre-wgpu` | 0.4 MB | 5 patches: COLRv1 emoji, terminal metrics, window capture |
| `vendor/gpui-kit/crates/base` + its workspace `Cargo.toml` | 6 MB | Unstyled inputs, resizable panels, dock, popovers, virtual list, scrollbars |

- Keep `vendor/PATCHES.md`: it lists every patch and how to replay it on a newer GPUI.
- From crates.io: `gpui-pre-platform` and the other `gpui-pre-*` crates, pinned to `=0.3.14`; `ghostty-vt` pinned to `=0.9.0`.
- Not needed: the apple, macos and windows crates, `gpui-fps`, quickjs. `zed-xim` and `xim-ctext` are X11 only.
- crates.io already has GPUI 0.3.16 and `gpui-kit` 1.2.0. Moving up means replaying the patches.

### Terminal binding: `ghostty-vt`, not `ghostty-sys`

| | `crates/ghostty-sys` (fork) | `ghostty-vt` 0.9.0 |
| --- | --- | --- |
| What it is | Raw bindgen output; the safe layer is the app's `src/vt.rs` (3,331 lines) | Safe Rust API |
| Ghostty | Submodule at `291fd05` (14 Oct, 1.3.2-dev), before the 1.0 library | Release `vt-1.0.1` |
| Zig | 0.16 | 0.17 |
| Dirty rows | Yes | Yes, plus stable row ids and overscan for smooth scrolling |
| Kitty graphics | Yes, but the app computes placement geometry | Yes, `ImageIterator` gives ready-to-draw placements |
| Snapshot decoding | In the C API | Yes, tested on a Rex 1.1.0-preview.4 snapshot |
| Selection, search, hyperlinks | In the C API | Yes, tested |
| License | Apache-2.0, Ghostty MIT | Apache-2.0, Ghostty MIT |

`src/vt.rs` and `src/terminal.rs` in the fork are still worth reading for selection gestures, cell metrics and image painting.

Snapshot risk: Ghostty calls format 1 "work-in-progress" and may break it. Its code changed between `vt-1.0.1` and `vt-1.1.0` with the version number still at 1. Keep a snapshot test and run it on every Rex update.

## 2. The proof

```sh
# the demo has moved to the root of the repo
mise exec -- cargo run                 # STACK_LAYER=1 adds the drop-down window
mise exec -- cargo test -p dinorex-term
```

Five tests pass: dirty rows only, snapshot round trip, a real Rex snapshot (needs `GHOSTSNP_FILE=<file>`, otherwise it does nothing), search + selection + hyperlink, kitty placement.

The grid is a proof only: it rebuilds the terminal at every paint, and images are read but not drawn.

## 3. GPUI on Wayland

"Seen" = visible in the screenshots. "Code" = read in the source, not run. Paths are under `vendor/`.

| Need | State | Evidence |
| --- | --- | --- |
| Transparency | Yes, code | `WindowBackgroundAppearance::Transparent`, `gpui-pre/src/platform.rs` |
| Blur behind the window | Yes, code; not seen, sway has no blur | `ext-background-effect` in `gpui-pre-linux/src/linux/wayland/window.rs`; the Hyprland binary contains the protocol name |
| Blur inside the window (palette over panes) | **No** | No backdrop blur in `gpui-pre/src` or `gpui-pre-wgpu/src` |
| Rounded window corners | Yes, seen, drawn by the app | `set_client_corner_radii` also shapes the blur |
| Clip children to rounded corners | **No**, clips are rectangles | `ContentMask` in `gpui-pre/src/window.rs` has only `bounds` |
| Resize edges | Yes, code; the app does the hit test | `start_window_resize(edge)`, `set_client_inset` |
| Several windows | Yes, seen | `cx.open_window`; also `Floating`, `Dialog`, `AnchoredPopup` |
| Layer-shell | Yes, seen | `WindowKind::LayerShell` |
| Global shortcuts | **No** in GPUI | Use the GlobalShortcuts portal (`ashpd`) or a Hyprland bind that calls our binary |
| IME | Yes, code | `zwp_text_input_v3` in `wayland/client.rs`; the terminal must implement an input handler |
| Drag into the app | Files only, code | `FileDropEvent`, `text/uri-list` |
| Drag out of the app | Files only, no drag icon, code | `start_external_drag` in `wayland/client.rs` |
| Ligatures, font fallback | Yes, seen | `FontFeatures`, `FontFallbacks` |
| Springs | Yes, seen | `with_spring` keeps velocity when the target changes, `gpui-pre/src/spring.rs` |
| Scale or rotate a whole element | **No**, SVG only | `with_transformation` exists only in `elements/svg.rs` |

### Gaps that threaten the polish

1. **No rounded clipping.** Terminal content or images that touch a pane corner stick out. Padding hides it; a full-bleed image needs a renderer patch.
2. **No blur inside the window.** The palette must be near-opaque, or be its own blurred window.
3. **No scale animation on elements.** Mac-like zoom of panes and popovers must become size, position and opacity animations, or a renderer patch.

Not checked: blur on Hyprland, fractional scaling, IME, drag and drop, real mouse resize, frame rate.

## 4. Build times and layout

Ryzen 5 7600X, 4 jobs, `nice -n 19`.

| Build | Time |
| --- | --- |
| Debug, cold, dependencies already downloaded | 4 min 15 s |
| Debug, after touching the app | about 1 s |
| First `cargo test` (builds libghostty-vt again) | 2 min |
| Release, cold | 3 min 20 s, 42 MB binary |

The debug target directory was 2.3 GB. Do not put it in `/tmp`: it filled the quota there.

| Crate | Owns |
| --- | --- |
| `rex-client` | Control and data sockets, reconnect, protocol types. No UI |
| `term` | One thread per terminal, ghostty state, dirty rows, search, selection, key and mouse encoding. No GPUI |
| `term-view` | GPUI element for the grid: shaping cache by row id, cursor, images, IME |
| `ui` | Theme, icons, motion presets, styled widgets over `gpui-base` |
| `app` | Windows, sidebar, tabs, splits, palette, settings, keymap, blocks, drop-down, shortcuts |
| `vendor/` | Patched GPUI, outside the workspace members |
