# Performance notes

## Search benchmark

Measured on 2026-12-18 with the `search_bench` example in `ittai-core`.

### Machine

| Item | Value |
|---|---|
| OS | Ubuntu 26.04.1 LTS, Linux 7.0.0-43-generic x86_64 |
| CPU | 12th Gen Intel(R) Core(TM) i5-1235U, 12 logical CPUs (10 cores, 2 threads per core) |
| Memory | 14 GiB total, about 6 GiB available at run time |
| Rust | rustc 1.100.1, cargo 1.100.1 |

### Build profile

Release profile from `Cargo.toml`: `lto = "thin"`, `codegen-units = 1`,
`panic = "abort"`, `strip = true`, default `opt-level = 3`.

### Method

Command:

```
cargo run --release -p ittai-core --example search_bench
```

- The example builds synthetic `ToolSpec` entries at 500 and 5,000 tools. Each
  tool has an id, name, short description, category and three keywords derived
  from a verb and noun list.
- Usage data is given to every seventh tool with `use_count = 3` and
  `last_used_at = 1_700_000_000`, evaluated at the same timestamp.
- Six queries run 200 times each (1,200 searches per size): `merge`, `pdf`,
  `image compress`, `convert`, `mrege` (typo) and `zzzz` (no match, exercises
  the typo fallback path over every entry).
- Every query runs once as a warm-up before timing. Timing is single-threaded
  with `std::time::Instant` around the full loop. It includes result vectors,
  ranking sort and allocations. SQLite and the UI are not included.

### Results

```
 500 tools: 1200 searches in 1126.8 ms, 0.939 ms/search, 939.0 us/search, hits 39200
5000 tools: 1200 searches in 10843.8 ms, 9.037 ms/search, 9036.5 us/search, hits 359200
```

| Tools | Searches | Total | Per search | Total hits |
|---|---|---|---|---|
| 500 | 1,200 | 1,126.8 ms | 0.939 ms (939.0 us) | 39,200 |
| 5,000 | 1,200 | 10,843.8 ms | 9.037 ms (9,036.5 us) | 359,200 |

The earlier run recorded in `PROJECT_HANDOFF/DECISIONS.md` D-019 measured
0.938 ms/search at 500 tools and 8.675 ms/search at 5,000 tools. Run-to-run
variation on this laptop is about 4 percent at 5,000 entries. The slow query in
both runs is `zzzz`, which runs the edit-distance fallback on every tool.

## Performance budget and measurement rules

`perf-budget.toml` holds fields for host idle PSS, launcher toggle latency,
tool cold start, binary sizes and install size. All values start unset (empty
string). `cargo xtask perf` prints `not measured` for every unset field and
never invents numbers.

- Memory is measured as PSS from `/proc/<pid>/smaps_rollup`, never RSS alone.
- Latency is measured with a monotonic clock over repeated real runs, with
  the machine state noted.
- Fill a budget value only after a real measurement and record the method.

## Pack and standalone binary size

See `PROJECT_HANDOFF/DECISIONS.md` D-023 for the release size measurement
(pack `ittai-tools-core` 505,744 bytes versus a temporary standalone About
binary 447,376 bytes).

## Prompt 3: host, launcher and renderer measurements

Measured on 2026-12-18 on the same machine (Ubuntu 26.04.1, Linux
7.0.0-43-generic x86_64, 12th Gen Intel Core i5-1235U, 14 GiB RAM, rustc/cargo
1.100.1). Build: release profile (`lto = "thin"`, `codegen-units = 1`,
`panic = "abort"`, `strip = true`) from the Prompt 3 worktree.

### Method

- Display: Xvfb `:99` at 1600x1000x24, no compositor or window manager. An
  `xmessage` window sat behind the launcher at +850+80. There is no hardware
  GPU acceleration in this environment (Mesa llvmpipe; DRI3 warnings appear in
  stderr, which do not affect the software Cairo or GL paths).
- Bus and state: a fresh private session bus per run via `dbus-run-session`,
  isolated `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`,
  `XDG_DATA_DIRS` with a temporary host D-Bus service file. Environment:
  `ITTAI_LOG=info`, `NO_AT_BRIDGE=1`, `GTK_USE_PORTAL=0`, and the listed
  `GSK_RENDERER`; no other desktop applications were running except Xvfb and
  `xmessage`.
- Host start: `ittai toggle` triggered D-Bus activation. The first toggle
  includes host and portal startup; later toggles use the running host.
- Mode: `[launcher] mode = "spawned"` or `"resident"` in `settings.toml`.
- Latency: the CLI passes a `CLOCK_MONOTONIC` timestamp in microseconds to the
  host. The launcher logs `launcher latency_us=<n>` when its input holds
  keyboard focus (`focused=true`, `active=true`). Each run did 10 show/hide
  cycles; the table shows the first call and the tenth call. Values are single
  measured runs, not medians, and include fixed 0.12 s / 0.15 s waits between
  cycles.
- Memory: PSS in MiB from `/proc/<pid>/smaps_rollup` (the `Pss:` line), read
  0.6 s after the first show for visible memory and 0.6 s after the first hide
  for host idle memory. `visible_total` is host PSS for resident mode, and
  host PSS plus launcher PSS for spawned mode. Host PSS can move slightly
  between samples (the spawned host showed 11.73 MiB idle and 9.56 MiB during
  the visible sample); the observed values are reported without smoothing.
- Renderer: `GSK_RENDERER` was set to `cairo`, `ngl` or `vulkan`. GTK 4.22
  prints `The new GL renderer has been renamed to gl` for `ngl`. With `vulkan`
  GTK prints `Failed to realize renderer 'GskVulkanRenderer' for surface
  'GdkX11Toplevel': FIXME: Queue family does not support surface`; those runs
  are recorded as failed renderer realization with GTK fallback, and the extra
  first-call delay is real.

### Results

| Mode | `GSK_RENDERER` | Host idle PSS (MiB) | Host visible PSS (MiB) | Launcher visible PSS (MiB) | Total visible PSS (MiB) | First toggle (ms) | Tenth toggle (ms) | Focused input (first / tenth) |
|---|---|---:|---:|---:|---:|---:|---:|---|
| spawned | cairo | 11.73 | 9.56 | 73.59 | 83.15 | 311.1 | 177.7 | true / true |
| spawned | ngl (renamed to gl) | 11.40 | 9.30 | 176.91 | 186.21 | 340.7 | 193.8 | true / true |
| spawned | vulkan (failed, fallback) | 11.60 | 9.43 | 185.86 | 195.29 | 2053.4 | 187.5 | true / true |
| resident | cairo | 77.45 | 77.38 | 0 (in host) | 77.38 | 277.9 | 22.2 | true / true |
| resident | ngl (renamed to gl) | 182.56 | 182.50 | 0 (in host) | 182.50 | 1893.1 | 32.4 | true / true |
| resident | vulkan (failed, fallback) | 189.82 | 189.76 | 0 (in host) | 189.76 | 1904.8 | 30.5 | true / true |

All runs logged `focused=true active=true` for the first and tenth shows.
Output was checked against the app log under each run's
`state/ittai/ittai.log` and each run's stderr.

### Default choice

**Default launcher mode: `spawned` (already the compiled default).**

Reasons from the numbers:

- Idle host PSS is 11.73 MiB in spawned mode versus 77.45 MiB resident
  (about 6.6 times lower) with the clean `cairo` renderer. The background
  host should cost almost nothing when the launcher is not open.
- Visible total PSS is close: 83.15 MiB spawned versus 77.38 MiB resident
  (about 7.5 percent higher spawned). The spawned launcher exits on dismiss,
  so the 73.59 MiB launcher PSS is released.
- Toggle latency is higher in spawned mode: 177.7 ms at the tenth call versus
  22.2 ms resident, and 311.1 ms versus 277.9 ms at the first call. The
  spawned steady-state latency stays below 200 ms on this software-rendered
  test machine, and the first call includes host activation and portal
  startup.
- `resident` remains available in Settings > General for users who prefer
  the lower repeat-toggle latency and accept a roughly 77 MiB idle host.

The renderer is left at the GTK default; it is not forced in product code.
For this test environment, `cairo` is the only clean renderer: `ngl` warns
about its new name and uses about 100 MiB more visible memory, and `vulkan`
fails to realize on the Xvfb surface and adds about two seconds to the first
show. On a real GPU desktop, the default GL renderer may perform differently;
that was not measured here.

### Release binary sizes (same build)

| Binary | Bytes |
|---|---:|
| `ittai-dashboard` | 2,629,776 |
| `ittai-tools-core` | 747,440 |
| `ittai-host` | 2,688,912 |
| `ittai-launcher` | 1,074,928 |
| `ittai` (CLI) | 936,944 |

`perf-budget.toml` records the default spawned host idle PSS (11.73 MiB),
the tenth-call spawned toggle latency (177.7 ms), and the two budgeted binary
sizes. Tool cold start and total install size were not measured in this
prompt and stay empty; `cargo xtask perf` prints `not measured` for them.

## Prompt 4: essentials pack size and tool start

Measured on 2026-12-19 on the machine above (Ubuntu 26.04.1, Linux
7.0.0-43-generic x86_64, 12th Gen Intel Core i5-1235U, 14 GiB RAM, rustc/cargo
1.100.1). Release profile: `lto = "thin"`, `codegen-units = 1`,
`panic = "abort"`, `strip = true`, default `opt-level = 3`.

### Pack binary size

The six essentials tools ship as one multicall pack binary. After
`cargo build --release -p ittai-tools-essentials`:

| Binary | Bytes |
|---|---:|
| `ittai-tools-essentials` (calculator, quick-notes, text-toolbox, unit-converter, world-clock, pomodoro) | 2,340,888 |

The binary includes GTK 4 and libadwaita UI code for all six tools, the
GUI-free logic crate (`rusqlite` with bundled SQLite and FTS5, `pulldown-cmark`,
`jiff`), and the shared `ittai-ui` helpers. It is one shared mapping no matter
which tool launches.

### Cold start per tool

Method: Xvfb is not installed on this machine, so each tool ran against a
headless GTK Broadway display (`gtk4-broadwayd :5`,
`GDK_BACKEND=broadway`, `BROADWAY_DISPLAY=:5`, `GSK_RENDERER=cairo`). A Python
driver started the release binary with `run <tool>`, polled
`/proc/net/unix` every 2 ms for the tool's connected client socket on the
Broadway display, and stopped the clock with `time.monotonic()`. The first
run of each tool was a warm-up and is not listed. The timer is spawn to the
GTK display backend connecting, which happens before the first frame is
drawn: it is a lower bound for window ready, not the full window-ready time.
The machine stayed idle; no other tool was running. Broadway renders offscreen
and was not viewed on a physical screen.

| Tool | Runs | Median spawn to display connect (ms) | Min (ms) | Max (ms) |
|---|---:|---:|---:|---:|
| calculator | 5 | 27.7 | 23.9 | 28.4 |
| quick-notes | 5 | 26.9 | 21.5 | 30.2 |
| text-toolbox | 5 | 28.0 | 22.2 | 29.2 |
| unit-converter | 5 | 24.1 | 20.7 | 27.4 |
| world-clock | 5 | 30.8 | 24.3 | 32.3 |
| pomodoro | 5 | 26.3 | 20.2 | 29.9 |

`perf-budget.toml` records the pack binary size and leaves
`tool_cold_start_ms` empty because the full spawn-to-window-ready value was
not measured. Visual review of the six tool windows and clicking through
them was not done in this environment; `cargo xtask check` and the headless
`--json` modes were checked.

### World Clock time zone source

Measured with a temporary release probe (same profile): jiff with system
zoneinfo was 679,832 bytes; the same probe with `tzdb-bundle-always` (embedded
database) was 905,280 bytes. The system database adds no bytes to the pack
and is the choice recorded in D-035.
