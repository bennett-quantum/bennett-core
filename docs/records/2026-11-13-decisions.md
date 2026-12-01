# 2026-11-13 · Maintainer decisions

## Decisions the maintainer took on 2026-11-13

- **North Star iteration 8**: 26 passages reviewed, 13 kept, 10 reworded, 3 struck ([`docs/history/NorthStar.md`](../history/NorthStar.md)).
- **Coverage must end at 100%.** No refusals in the end unless physics forbids it, and then the reason is stated.
  A "not handled yet" is a debt.
- **What is promised about coherence** ([the model note](../design/model.md#what-is-promised-about-coherence)): classical results are exact; coherence is
  guaranteed for a documented class of updates and for anything un-run; elsewhere it is unspecified and the
  toolchain warns; un-running after something changed what the region read or wrote is a warning, not a refusal.
- **The next extension**: a journalled machine with `mark` and `rewind`. Built from 2026-11-15, removed on
  2026-11-17 ("Resumed on 2026-11-17"); gates that take addresses stay.
- **Channels** (partial trace, measurement by effects, noise) belong to the finished Bennett, and nothing built
  now may make channels impossible to add. Since 2026-11-17 `qfree` is the partial trace.
- **Floating point is a low concern** (superseded on 2026-11-15, below). **The refused C library calls are a
  concern** and come first.
