# Design library perf (plan §12 Performance row)

Run: `bench.sh r1` (matrix) via `run.sh` (fixture under bun + `pocket-desktop --capture` in a headless cage, 1280×720, pixman).
Build: `cargo build --release -p pocket --features capture`. Raw output: `r1..r3/<case>/desktop.log`, totals in `matrix.txt`, medians in `summary.md`.

Temporary `[DEBUG-design]` timings (removed, not in this commit), 1206 designs, typing "variant 1" (9 keystrokes):
- `View::build` per keystroke/filter change: 0.29–0.41 ms (1206 cards in, 312 out)
- `Design::sync` on a catalog change (copy 1206 designs + counts + rebuild): 0.5–0.8 ms; unchanged: 0.02 ms
- `design_pump` (every daemon event): 0.06 ms idle, ≤0.8 ms when the catalog changed
- grid row closure for the visible rows (+ `want_pictures`): 0.04 ms, of which `want_pictures` 0.01 ms
