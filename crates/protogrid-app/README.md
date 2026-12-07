# Protogrid app

The sheet editor window. Mouse gestures are fixed; the keyboard shortcuts can be rebound.

## Settings

`<config dir>/protogrid/settings.toml`, where the config dir is `~/Library/Application Support` on
macOS, `$XDG_CONFIG_HOME` (or `~/.config`) on Linux and `%APPDATA%` on Windows. A missing file means
the defaults. Problems (bad TOML, unknown action, bad chord) show in the status bar and the
defaults stay.

```toml
[keymap]
rotate = "t"                  # one chord ...
undo = ["primary+z", "alt+u"]     # ... or a list; [] unbinds
```

A chord is `+`-separated modifiers and one key, in any case: `primary` (also `mod`; Cmd on macOS,
Ctrl elsewhere), `cmd` (Command on every platform), `ctrl` (Control on every platform), `shift`,
`alt`, then `escape`, `delete`
(or `backspace`), `space` or one character. An entry replaces all chords of that action. If two
actions end up on one chord, the one listed later in the file wins and the status bar reports it.
A lone Shift is ignored for chords without modifiers, so Shift-placing does not block `r`.

| Action | Default |
|---|---|
| `undo` | `primary+z` |
| `new` | `primary+n` |
| `open` | `primary+o` |
| `save` | `primary+s` |
| `save_as` | `primary+shift+s` |
| `redo` | `primary+shift+z` |
| `copy` | `primary+c` |
| `cut` | `primary+x` |
| `paste` | `primary+v` |
| `duplicate` | `primary+d` |
| `select_all` | `primary+a` |
| `delete` | `delete` |
| `rotate` | `r` |
| `pipette` | `q` |
| `cancel` | `escape` |
| `toggle_belts` | `b` |
| `toggle_pipes` | `i` |
| `toggle_power` | `p` |
| `toggle_warnings` | `w` |
| `toggle_simulate` | `v` |
| `sim_faster` | `shift+.` |
| `sim_slower` | `shift+,` |
| `comment` | `n` |
| `pair_underground` | `u` |
| `toggle_controls` | `k` |

Holding Space to pan and Cmd+K for search are not rebindable.

## Comments

The comment tool (`n`, or the palette button) opens a text field on the clicked tile, ringed in the accent colour
while it has focus. Enter, or a click elsewhere, saves it as one undo step; Esc drops it, and a blank text adds
nothing. Clicking a lone selected comment, or "Edit comment…" in its context menu, edits it; saving blank text removes
it. Drag a comment to move it, Delete removes it.

## Pairing underground units

With the pairing tool armed (`u`, or the palette button), drag from an underground inlet to an outlet, or from an
outlet back to its inlet. At the start of the drag every other underground unit is checked against the core: units it
would take are green, refused ones red, and the status bar names the rule that refuses the hovered unit (tier, lane
count, a unit already linked, the 300-tile reach). Release on a unit to issue the pairing; releasing elsewhere cancels.

## Belts and pipes

Left-drag from a port (within about a third of a tile of its edge) to draw a belt or pipe. The preview
is the shortest Manhattan route with the fewest bends, around facilities and same-layer conduits;
neutral while open, green over a port that accepts the link, red when it is refused. Release
on a port to connect (one undo step); Esc or releasing elsewhere cancels. Dragging from an input
port works too: the link is stored output to input.

## Export

**Export** in the top bar frames everything on the current sheet, fades the editor chrome out, and
saves a PNG. **Include statistics** adds a column with what the sheet needs and makes per minute,
each flow's total over an hour (the per-minute rate times 60), power draw, facility count and area.
The rates are steady-state estimates: belt fill and machine warm-up are not included. Esc during the
framed view cancels the export.

## MCP

While the app runs, it serves its live session to MCP agents on a free loopback port (bearer token
required) and writes the URL and token to `<data dir>/protogrid/instance.json` (mode 0600), the same
place `protogrid-mcp` documents. Agent edits appear in the open sheet on the next frame; with follow
mode on (`t`, or the agent indicator in the top bar), the camera moves to them. A running box, drag
or conduit gesture ends when an agent edit lands, since the ids it held may be gone. If the server
cannot start, the editor runs on its own and says why on stderr.
