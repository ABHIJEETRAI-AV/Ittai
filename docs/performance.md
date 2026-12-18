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
