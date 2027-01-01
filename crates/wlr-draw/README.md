# wlr-draw

[![CI](https://github.com/sjourdois/wlr-utils/actions/workflows/ci.yml/badge.svg)](https://github.com/sjourdois/wlr-utils/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/wlr-draw.svg)](https://crates.io/crates/wlr-draw)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Draw and annotate **live on screen** on wlroots and derivatives — a native, Wayland-first
take on [gromit-mpx](https://github.com/bk138/gromit-mpx). A transparent, always-on-top
overlay floats over every output, including monitors plugged in mid-session; toggle draw
mode to scribble freehand strokes, lines, rectangles, ellipses, arrows and text over
whatever is on screen, then toggle it off to go back to clicking through to your apps —
the annotations stay visible until you clear them.

<p align="center">
  <img src="https://raw.githubusercontent.com/sjourdois/wlr-utils/main/docs/assets/wlr-draw/annotate.gif"
       alt="wlr-draw annotating a screen with an arrow, a highlight box, a circled line and a text label" width="820">
</p>

Presenter **spotlight** — hold Shift to dim the screen except a flashlight that
follows the cursor, or drag a fixed one into place:

<p align="center">
  <img src="https://raw.githubusercontent.com/sjourdois/wlr-utils/main/docs/assets/wlr-draw/spotlight.gif"
       alt="wlr-draw presenter spotlight darkening the screen around a flashlight that follows the cursor" width="820">
</p>

Part of [wlr-utils](../../README.md); built on the shared `wlr-capture` engine (the
egui/EGL overlay toolkit). Each surface is a transparent vector layer the compositor
alpha-blends over the live screen — nothing is captured until you freeze the frame
(`Space`) or save (`w`).

<p align="center"><sub>📖 See every tool in action on the <a href="https://sjourdois.github.io/wlr-utils/">showcase</a>.</sub></p>

## Install

> **Want the whole suite?** Install the bundle instead — `cargo install wlr-utils` gets
> every tool (`wlr-chooser`, `wlr-switcher`, `wlr-overlayd`, `wlr-peek`, `wlr-shot`,
> `wlr-draw`) in one go. The single-tool install below is the lighter, à-la-carte option.

Building needs the Rust the [main README](../../README.md#from-source) names, and on
Debian/Ubuntu `build-essential pkg-config libwayland-dev libxkbcommon-dev` (Arch:
`base-devel wayland libxkbcommon`).

```sh
cargo install wlr-draw
```

Or build just this binary from the [wlr-utils](../../README.md) workspace:

```sh
cargo build --release -p wlr-draw
```

`--no-default-features` drops Fluent (English-only hints) **and** the tray.

## Requirements

**Works on** every compositor with `wlr-layer-shell`: sway, Hyprland, niri, labwc,
Wayfire, river, dwl, cosmic-comp, and KDE's KWin, where freeze-frame and save are missing
for want of a capture protocol. Not on GNOME. Details in
[COMPATIBILITY.md](../../COMPATIBILITY.md).

- **GL stack** — `libegl1` at runtime; the overlay renders through EGL/GLES. The
  eyedropper's loupe streams the output as dma-bufs (`gpu` feature, on by default,
  links `libgbm`) and reads only the pixels around the pointer off the GPU; `--no-gpu`
  (or `WLR_NO_GPU=1`) streams through shared memory instead, at a higher CPU cost.
  Freeze-frame and save always capture through shared memory.
- **Compositor** — one advertising `wlr-layer-shell` (sway, Hyprland, niri, …)
  for the always-on-top overlay, whose layer is named `wlr-draw` for
  [compositor rules](../../README.md#compositor-rules). Plain annotation needs only that,
  at any version.
- **Screen capture** (freeze-frame `Space`, save `w`, eyedropper `i`) — additionally needs
  `ext-image-copy-capture-v1` with the **output** source, i.e. **Sway ≥ 1.11 /
  wlroots ≥ 0.19**, or `wlr-screencopy`. Where neither is exposed, freeze, save and the
  eyedropper are hidden from the help/tray and plain annotation still works. Run
  `wlr-draw doctor` to check your own; see [COMPATIBILITY.md](../../COMPATIBILITY.md).
- **Stylus** (optional) — `tablet-v2` (`zwp_tablet_manager_v2`); without it the stylus
  isn't seen and everything else works.
- **Tray** (`tray` feature, on by default) — a StatusNotifierItem host on the session
  bus. `--no-default-features` drops the tray.

## Quick start

```sh
wlr-draw &            # start the daemon (to start it with your session, see below)
wlr-draw toggle       # draw over the screen; Esc, or toggle again, gives it back
```

**The only binding you need is `wlr-draw toggle`.** Once draw mode is on, the overlay holds
keyboard focus, so every other tool is a bare key shortcut while drawing (see the table
below) — no extra compositor binds required. And if you have the tray, **left-clicking its
icon toggles draw mode too**, so even that one binding is optional.

In sway, with two conveniences for driving the daemon from *outside* draw mode:

```
bindsym $mod+p       exec wlr-draw toggle
bindsym $mod+Shift+p exec wlr-draw clear
bindsym $mod+z       exec wlr-draw undo
```

## How it works

A wlroots layer-shell client **cannot grab a global hotkey**, so — like gromit-mpx —
`wlr-draw` runs as a daemon and further invocations drive it over a per-user control
socket — driven from a compositor key bind, the tray icon, or a script.

```sh
wlr-draw                 # start the daemon (the overlay; runs in the foreground)
wlr-draw toggle          # enter/leave draw mode (grab input ↔ click-through)
wlr-draw on | off        # force draw mode on/off
wlr-draw clear           # erase everything
wlr-draw undo | redo
wlr-draw visibility      # hide/show the annotations without discarding them
wlr-draw snap            # turn the pen's dwell-to-snap on/off
wlr-draw tool  <pen|rect|mask|arrow|text|eraser|move>   # mask = solid box to redact areas
wlr-draw color <name|#rgb|#rrggbb[aa]>   # red green blue yellow orange cyan magenta white black
wlr-draw width <px>
wlr-draw save [path]     # write the annotated screen to a PNG (Pictures dir by default)
wlr-draw reload          # re-read the configuration, keeping the drawing
wlr-draw quit            # stop the daemon
wlr-draw doctor          # what the compositor supports (needs no daemon)
wlr-draw migrate-config  # move the old keys.toml and theme.toml into config.toml
wlr-draw print-unit      # print the systemd --user unit
```

The protocol is plain text, one command per connection on the socket
(`$XDG_RUNTIME_DIR/wlr-draw.sock`), so you can also drive it from scripts:
`echo 'tool arrow' | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/wlr-draw.sock`.

In **draw mode** the overlay grabs the pointer and keyboard; in **click-through** mode
it sets an empty input region so clicks and keys go straight to the apps underneath.
**Caps Lock** toggles a pointer pass-through *while staying in draw mode* — the pointer
reaches the apps below; tap it again to draw. **Hold `Ctrl`** while dragging a shape to
**constrain** it: rectangle → square, ellipse → circle, line/arrow → nearest 45°.
**Hold `Shift`** with the pen, rectangle, mask or arrow for a **spotlight**: the screen dims everywhere except a bright zone —
a circle that follows the cursor while idle, or a rectangle/ellipse you drag to place
(see below). The **wheel** (or `i`/`k`) resizes the light; the **tilt/second wheel** (or
`j`/`l`) darkens or lightens it.

### Keyboard shortcuts (while drawing)

The overlay holds keyboard focus in draw mode, so bare keys are local shortcuts — they
don't clash with the compositor's `$mod+…` bindings, so you only need to bind one key
(toggle) in your compositor. Press **`h`** for an on-screen legend.

| Key | Action | In `[draw.keys]` |
| --- | --- | --- |
| `p` | pen | `pen` |
| `r` | rectangle | `rect` |
| `m` | mask (solid box) | `mask` |
| `a` | arrow | `arrow` |
| `t` | text | `text` |
| `e` | eraser | `eraser` |
| `s` | move tool (or right-drag) | `move` |
| `c` | colour palette (click a swatch) | `palette` |
| `i` | eyedropper: pick a colour off the screen | `pick` |
| `u` / `y` | undo / redo | `undo` / `redo` |
| `+` / `-` | width up / down | `width-inc` / `width-dec` |
| `Delete` | clear | `clear` |
| `v` | hide / show | `visibility` |
| `w` | save annotated screenshot | `save` |
| `Space` | freeze-frame on/off | `freeze` |
| `d` | dwell-to-snap on/off | `snap` |
| `h` | toggle the help legend | `help` |
| `Caps Lock` | pointer pass-through, staying in draw mode | `passthrough` |
| `Ctrl` (hold) | constrain shape / move axis | `constrain` |
| `Shift` (hold) | spotlight; wheel or `ijkl` size and dim it | `spotlight` |
| `Alt` (hold) | invert dwell-to-snap for one stroke | `snap-invert` |
| `Esc` / `Ctrl+[` | unfreeze / close popup / leave draw mode | fixed |
| `↑↓←→` | nudge the selection (`Shift`: 1px, `Ctrl`: big step) | fixed |

Shortcuts are by produced letter, so they follow your keyboard layout. While typing a
text label, keys go to the label (`Enter` commits, `Esc` cancels) instead. The status
chip shows the active tool, a **sample of the current stroke width** and its size, and
the colour — and it **pulses** a few times when you enter draw mode on an empty screen
(or jab repeatedly at one spot) to remind you you're drawing.

### Customising shortcuts

The shortcuts above are rebindable in the **`[draw.keys]`** section of
[`config.toml`](../../README.md#configuration), except the fixed ones listed below. Key
names are the same **XKB keysym names** sway's `bindsym` and Hyprland's `bind` use
(`a`, `space`, `plus`, `F5`…), matched case-insensitively. Each binding is a single name or a list;
missing entries keep their default, so a partial section is fine and none at all means
the defaults above.

```toml
[draw.keys]
undo = ["u", "button8"]   # the mouse's back button too
redo = ["y", "button9"]
passthrough = "alt"
```

**Mouse buttons** are named as in sway's `bindsym`: `button2` (the middle one),
`button8` and `button9` (the side ones, usually back and forward), or their evdev name
(`BTN_SIDE`, `BTN_EXTRA`, `BTN_FORWARD`…). The left and right buttons stay for drawing
and moving.

The four held controls — `passthrough` (click-through), `constrain`, `spotlight`,
`snap-invert` — take **a modifier** (`caps`, `ctrl`, `shift`, `alt`, `super`), **a
regular key**, a mouse button, or a list of them, any of which engages the control. This
is the fix for keyboards without a usable Caps Lock (e.g. HHKB): point `passthrough` at
`alt`, `super`, or any key (`alt` takes it from `snap-invert`, which you can then move
elsewhere). A modifier engages while held (Caps Lock latches); a regular key bound to
`passthrough` toggles, and a key or button bound to `constrain`/`spotlight`/`snap-invert`
engages while held. `passthrough` takes no mouse button: in click-through, the overlay
gets no clicks.

The `[draw]` section holds the two settings the `snap` binding acts on: `dwell` (whether
a pen stroke snaps on its own) and `dwell-ms` (how long it must hold still, 650 by
default). `dwell-ms = 0` is refused — the delay stays a delay, and `dwell = false` is
how snapping is switched off.

[`docs/config.toml`](../../docs/config.toml) lists every binding with its default. A
[reload](#stopping-restarting-logs) applies your changes without losing the drawing, and
names what it could not apply. An old `~/.config/wlr-draw/keys.toml` is still read when
there is no `config.toml`; `wlr-draw migrate-config` moves it in.

Fixed (not rebindable): `Esc` and its alias `Ctrl+[`, the arrow-key nudge, and the
spotlight's `i`/`j`/`k`/`l` and wheel. A bad key name or a misspelled entry is
reported, and that binding keeps its default. A key you bind is taken from the action
or held control that had it by default; two entries of your file on one key are
reported. The on-screen `h` legend and the tray's Shortcuts menu follow your bindings.

## Drawing

- **Pen** — freehand. **Eraser** — deletes whole strokes/shapes the cursor passes over.
- **Rect / Arrow** — press, drag to the far corner, release. The arrowhead is sized by
  the stroke width, not the arrow's length.
- **Mask** — a solid filled rectangle, for hiding/redacting an area (pick black, or any
  colour). Drag the box; the whole area is opaque.
- **Spotlight** ✨ — the inverse of a mask: dim everything *around* a shape to draw the
  eye to it (presenting, screencasts). **Hold `Shift`** and a flashlight follows the
  cursor; drag a rectangle (`r`/`m` tool) or pen-snap a circle while holding `Shift` to
  drop a fixed spotlight. They're ordinary elements (undo, erase by clicking the lit
  area), and several share **one veil** — overlapping lit zones merge with no seam and
  never darken each other. The **wheel**/`i`/`k` resize the light and the **tilt
  wheel**/`j`/`l` dim it (`+`/`-` stay stroke width); `Ctrl` squares/circles the dragged
  one. After dropping one, the cursor flashlight stays off until you release `Shift`.
- **Text** — pick the text tool, click to place a caret, type, `Enter` to commit
  (`Esc` cancels). Click again to start another label.
- **Move** — **right-drag** any element to move it without leaving the current tool, or
  press `s` for the move tool and **click an element to grab it** (a faint accent box
  marks the selection). Hold `Ctrl` while dragging to lock the move to one axis. In the
  move tool the **arrow keys** then nudge it — held to glide (key-repeat), `Shift` for
  1px-precise, `Ctrl` for a big step. Switching tools, undo/redo, clear or leaving draw
  mode deselects.
- **Save** — press `w` (or `wlr-draw save [path]`) to write the **annotated screen** (the
  output under the cursor) to a PNG in your Pictures directory. The capture is the
  composited output, so your strokes are baked in — works on a frozen frame too.
- **Freeze-frame** — press `Space` to **freeze the screen**: each output is captured and
  shown as a still backdrop so you can annotate (and spotlight) a frozen moment while
  everything keeps running underneath. `Space` again or `Esc` returns to live. Freeze a
  clean screen *before* drawing — existing strokes get baked into the capture.
- **Eyedropper** — press `i`, or the eyedropper button in the palette, to pick the stroke
  colour off the screen with the same loupe as `wlr-peek color`: the cursor turns into
  your cursor theme's eyedropper (a crosshair if the theme has none) and the status chip
  says how to pick. The loupe follows the live screen, annotations included: a video or
  an animation keeps moving in it, and a click takes the colour it shows. Click picks and keeps the current tool, `Esc` cancels (back to the
  palette if you came from it), `h` still shows the help. Picked colours gather in the
  palette's **Recent** row.
- **Text size follows the stroke width** — `+`/`-` size both the strokes and the next
  text label (each label keeps the size it was placed at).
- **Dwell-to-snap** ✨ — there are no separate line/ellipse tools: with the **pen**,
  sketch a rough circle (or a straight line) and *hold the cursor still for a moment
  without releasing the button*. The freehand blob snaps to a clean ellipse (a perfect
  circle when roughly round) or a straight line, which you then **resize live** by
  moving the mouse. Release to commit.
  - The delay is `dwell-ms` in `[draw]` (650 ms by default), and `dwell = false`
    starts with snapping off.
  - **`d`** (or `wlr-draw snap`) turns it on and off while drawing. Outside the
    spotlight, the status chip says `snap off` when a pen stroke would not snap.
  - **Hold `Alt`** to invert it for the stroke you are drawing: it suppresses the snap
    where it is on and arms it where it is off. Releasing `Alt` changes nothing
    lasting. Since a snapped ellipse is what a held `Shift` turns into an elliptical
    spotlight, `Alt`+`Shift` drops the ellipse where snapping is on — and is the way to
    get it back where snapping is off.

### Graphics tablet (stylus)

The stylus tip acts as the **left mouse button** — draw, drag shapes, pick from the colour
palette — and hovering moves the flashlight like the cursor. The **eraser end** switches
to the Eraser tool when it nears the tablet and restores your previous tool when you lift
it away (unless you picked another one meanwhile). Pressure, tilt and the barrel buttons
are ignored: to move an element, use the move tool (`s`) rather than a right-drag. No
setup needed; a compositor without tablet support just runs with the mouse.

## Running the daemon

### Starting it

**With the tray (the default build), there is nothing to install.** On its very first run
in a desktop session (one with a D-Bus session bus), the daemon registers itself to start
with your session, and comes up on its own from then on — picked up by any session that
runs XDG autostart entries, including the systemd xdg-autostart generator under uwsm.
**sway on its own runs none:** there, add `exec wlr-draw` to its config (below).

It does that by writing `~/.config/autostart/wlr-draw.desktop`. Worth knowing before it
happens: it is the one file `wlr-draw` puts in your configuration, and it only ever writes
it once (a sentinel under `$XDG_STATE_HOME` remembers). After that the file's presence is
the sole source of truth — the tray's **Start on login** checkbox writes or removes it,
and unchecking it sticks: a later manual launch will not recreate an entry you
deliberately dropped.

If you would rather say it yourself — or you build `--no-default-features`, which has no
tray and so no self-registration — start the daemon the way you start anything else with
your session. One line in your compositor's config:

- sway: `exec wlr-draw`
- Hyprland: `hl.on("hyprland.start", function () hl.exec_cmd("wlr-draw") end)` in
  `hyprland.lua` (0.55 and later), or `exec-once = wlr-draw` in `hyprland.conf`
- niri: `spawn-at-startup "wlr-draw"`

Or the provided systemd `--user` unit
([`contrib/wlr-draw.service`](contrib/wlr-draw.service)), which also restarts the daemon
if it ever dies. The AUR and `.deb` packages install it in `/usr/lib/systemd/user`; after
a `cargo install`, put it in place first:

```sh
mkdir -p ~/.config/systemd/user
wlr-draw print-unit > ~/.config/systemd/user/wlr-draw.service
```

Then:

```sh
systemctl --user enable --now wlr-draw.service
```

It is bound to `graphical-session.target`, so it comes up with the Wayland session and
goes down with it — this needs a session that populates that target, which uwsm does. The
unit finds `wlr-draw` through the user manager's `PATH` (`systemctl --user
show-environment`), which uwsm fills from your login environment. Elsewhere, import yours
(`systemctl --user import-environment PATH`) or write the full path in `ExecStart`.
**Use one mechanism, not several** — and if you pick one of these, untick **Start on
login** in the tray so the autostart entry does not race yours.

You will know soon enough either way: with no daemon listening, every command but
`doctor`, `migrate-config` and `print-unit` exits non-zero with `no wlr-draw daemon
listening on … ; start one with wlr-draw`.

### Stopping, restarting, logs

```sh
wlr-draw quit                                     # stop the daemon
wlr-draw reload                                   # re-read the configuration
journalctl --user -t wlr-draw -f                  # its output
systemctl --user restart 'app-wlr\x2ddraw@autostart.service'   # after a new build
```

`-t wlr-draw` finds the daemon's output whether systemd started it from the autostart
entry or from the unit; started from the compositor, its output goes wherever the
compositor's does. The restart line is only for the
default XDG-autostart launch: systemd names that unit after the desktop file and escapes
the dash as `\x2d`, so the quotes matter. Started from the systemd unit above instead,
it is plain `systemctl --user restart wlr-draw`.

A reload re-reads the configuration and keeps the drawing, the tool, the colour, the
width, and snapping as `d` left it unless you changed `dwell`. `wlr-draw reload` prints
what it could not apply. `kill -HUP` on the daemon does the same reload, and so does
`systemctl --user reload wlr-draw` with the systemd unit above; what they could not apply
goes to the daemon's log.

### Tray icon

With the `tray` feature (on by default) the daemon shows a StatusNotifierItem tray icon
(e.g. in waybar's `tray` module). Left-click toggles draw mode; the menu offers toggle /
clear / undo / quit, a **Shortcuts** submenu with the full key legend, and the **Start on
login** checkbox described above. `--no-default-features` drops it.

## Troubleshooting

- **`no wlr-draw daemon listening`** — start the daemon: `wlr-draw &` now, and with your
  session as [Starting it](#starting-it) says.
- **No daemon after logging in, on sway** — sway on its own runs no XDG autostart entry:
  add `exec wlr-draw` to its config.
- **No freeze-frame (`Space`), save (`w`) or eyedropper (`i`)** — the compositor exposes no capture
  protocol (KDE's KWin, for one): plain annotation still works, and `wlr-draw doctor`
  says what is there.
- **A binding does not take** — `wlr-draw reload` prints what it could not apply, with
  the file and the key.

## Uninstall

Remove the binary, then the autostart entry it registers on first run (and the systemd
unit if you installed one — paths honour `$XDG_CONFIG_HOME` / `$XDG_STATE_HOME`):

```sh
cargo uninstall wlr-draw      # if installed from crates.io
rm -f ~/.config/autostart/wlr-draw.desktop \
      ~/.local/state/wlr-draw/autostart-initialized
# optional systemd unit:
systemctl --user disable --now wlr-draw.service
rm -f ~/.config/systemd/user/wlr-draw.service   # only if you copied it there
```

## License

MIT OR Apache-2.0.
