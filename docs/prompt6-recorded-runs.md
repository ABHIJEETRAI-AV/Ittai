# Prompt 6 recorded runs

Recorded on 2026-12-19 with debug binaries in `target/debug` on the project
machine (Ubuntu 26.04.1, GNOME on Wayland, 12 logical CPUs). Files used by
the runs are in `target/tmp/prompt6`. This document uses ASCII only; emoji
results are shown by Unicode code point instead of pictographs.

## Automated logic tests

`cargo test -p ittai-quick-logic -p ittai-monitor-logic`

- `ittai-quick-logic`: 15 passed, 0 failed. Covers HEX/RGB/HSL/OKLCH
  roundtrips and known OKLCH values, WCAG AA/AAA thresholds, palette storage
  with GPL and plain export, emoji dataset parse and size, name/keyword/
  category/symbol search, skin tone application, favorites and recents,
  Wi-Fi escape/unescape/build/parse, vCard contact and email formats,
  history redaction with and without the Wi-Fi password opt-in, PNG/SVG QR
  roundtrip through the rqrr scanner, and scanner rejection of bad images.
- `ittai-monitor-logic`: 8 passed, 0 failed. Covers /proc/stat CPU deltas and
  per-core percentages, /proc/meminfo memory and swap percentages,
  /proc/mounts parsing and statvfs disk usage, /proc/net/dev parsing,
  process stat line parsing, sort/filter, ownership checks (only own,
  non-init, non-self processes), the visible-and-focused refresh gate,
  byte/rate formatting and a live snapshot smoke test.

## Color Picker (headless)

`target/debug/ittai-tools-quick run color-picker --json --input='#3B82F6'`

- `hex`: `#3B82F6`
- `rgb`: `rgb(59, 130, 246)`
- `hsl`: `hsl(217.2, 91.2%, 59.8%)`
- `oklch`: `oklch(0.623 0.188 259.8)`

`... run color-picker --json --contrast='#3B82F6,#FFFFFF'`

- ratio `3.68:1`
- `aa_large = true`, `aa_normal = false`, `aaa_large = false`,
  `aaa_normal = false`

`... run color-picker --json --gpl='Demo:#FF0000,#00FF00'`

```
GIMP Palette
Name: Demo
Columns: 0
#
255   0   0
  0 255   0
```

`... run color-picker --json --plain='#FF0000,#00FF00'`

```
#FF0000
#00FF00
```

The sprite portal PickColor call was not available in the test session, so
the portal failure path leads to the CapabilityNotice; manual HEX entry and
the GTK color dialog do not depend on the portal. That UI path was not
viewed on a live desktop.

## Emoji and Symbol Picker (headless)

`... run emoji-picker --json --query=smile --limit=3`

- `dataset_bytes`: 96710, `dataset_count`: 2584
- first results: `smile` (Special characters, U+2323), `cat face with wry
  smile` (U+1F63C), `grinning face` (U+1F600)

`... run emoji-picker --json --query=arrow --category=Arrows --limit=2`

- `leftwards arrow` (U+2190), `upwards arrow` (U+2191)

Auto-paste support detection is covered by unit tests: X11 + `DISPLAY` +
`xdotool` is available; Wayland, missing `DISPLAY` and missing `xdotool`
return the honest unsupported message. `xdotool` is not installed on this
machine, so the X11 paste action itself was not run.

## QR Studio (headless)

Wi-Fi generation with special characters and the password opt-in off:

```
target/debug/ittai-tools-quick run qr-studio --json --kind=wifi \
  --ssid='Cafe\;Net "5G"\, guest: \\1' \
  --password='p\;w\,o\:r\\d"q' --security=WPA --hidden --ec=m --size=320 \
  --save-png=target/tmp/prompt6/wifi.png \
  --save-svg=target/tmp/prompt6/wifi.svg
```

- payload: `WIFI:T:WPA;S:Cafe\\\;Net \\"5G\\"\\\, guest\: \\\\1;P:p\\\;w\\\,o\:\\r\\\\d\"q;H:true;;`
- `ec`: M, `size`: 320, `png_bytes`: 1849, `svg_bytes`: 10628

Scanning the exported PNG with the scanner:

`... run qr-studio --json --scan=target/tmp/prompt6/wifi.png`

- `codes`: one entry, byte-for-byte equal to the generated payload above.
  The same roundtrip is asserted in
  `qr::tests::qr_png_svg_roundtrip_through_scanner`.

History redaction is asserted in
`qr::tests::history_never_stores_wifi_password_unless_enabled`: without the
opt-in the stored payload has an empty password field; with
`--save-wifi-password` the full payload is stored.

Webcam scanning is not bundled; the window shows a CapabilityNotice that
names PipeWire/GStreamer cost, plans an optional official plugin and says
screen-region scanning comes after Prompt 8. Image file and clipboard image
scanning use the same QR scanner logic. The clipboard image path could not be
exercised without a desktop clipboard in this session.

## System Monitor

`target/debug/ittai-monitor --json --sort=memory --filter=ittai`

- `cpu`: 12 per-core entries at 0% on the first sample
- `memory.total_kb`: 15524272
- `disks`: 2 mounted filesystems with usage
- `networks`: 14 interfaces from /proc/net/dev
- `processes`: 2 processes matched `ittai`
- `current_uid`: 1000, `sandboxed`: false
- hardware: 12th Gen Intel(R) Core(TM) i5-1235U, Ubuntu 26.04.1 LTS,
  kernel 7.0.0-43-generic, Dell Inc. Inspiron 15 3520

### Idle CPU measurement

`target/debug/ittai-monitor --idle-measure 10` runs the real refresh gate
with `visible = true`, `focused = false` for 10 seconds; the loop sleeps in
100 ms slices and performs no collection while the gate is closed.

```json
{"collections":0,"cpu_percent":0.0,"cpu_seconds":0.0,"cpu_ticks":0,"gate":{"focused":false,"visible":true},"mode":"idle","seconds":10.021365942,"tool":"system-monitor"}
```

Result: 0 CPU ticks during 10 s idle (below the 10 ms tick resolution) =
0.0% CPU, 0 collections. The gate is also unit tested for all four
visible/focused combinations. The window itself was not driven through a
real focus loss on a real desktop.

### Flatpak pid namespace behavior

Verified with a private pid namespace and the Flatpak marker:

```
FLATPAK_ID=io.test.Ittai bwrap --ro-bind / / --dev /dev --unshare-pid \
  --proc /proc target/debug/ittai-monitor --json
```

Inside the namespace `/proc` showed only 2 processes (`ittai-monitor` and
`bwrap`) and the snapshot reported `sandboxed: true`. The Processes page
checks this flag, hides the list and shows the CapabilityNotice instead of
the short list. A real Flatpak bundle was not built or run.

### Separate process launch check (Broadway headless display)

All four tools were started as separate processes with
`GDK_BACKEND=broadway`, `BROADWAY_DISPLAY=:7`, `GSK_RENDERER=cairo` against
`gtk4-broadwayd`:

- `ittai-tools-quick run color-picker` stayed alive for 4 s until killed by
  `timeout` (exit 124), no stderr output.
- `ittai-tools-quick run emoji-picker` stayed alive for 4 s (exit 124), no
  stderr output.
- `ittai-tools-quick run qr-studio` stayed alive for 4 s (exit 124), no
  stderr output.
- `ittai-monitor` stayed alive; over 6 s the debug process used 62 CPU ticks
  (0.62 s, about 10.3% CPU) under Broadway software rendering with the
  window active and the default 1 s refresh interval. This is an
  unoptimized debug build on a software display, not a release desktop
  measurement.

The tool index was regenerated with `cargo xtask index`: 15 tools, with
`color-picker`, `emoji-picker`, `qr-studio` launching through
`ittai-tools-quick run <id>` (pack tier) and `system-monitor` through its
own `ittai-monitor` binary (standalone tier).

## Not verified

- No live desktop visual review of the four windows was possible in this
  session (only Broadway start-up, no screenshot or interaction check).
- Portal PickColor, the GTK color dialog, clipboard operations, QR export
  dialogs and process-ending confirmation were compiled and unit-tested at
  the logic level, but not clicked through on a live desktop.
- Flatpak runtime pid namespace behavior was simulated with bwrap and the
  Flatpak marker, not tested in a real Flatpak build.
