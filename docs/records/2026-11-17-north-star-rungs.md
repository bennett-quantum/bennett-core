# 2026-11-16 and 17 · C North Star ladder measurements

## C North Star rungs 1–3 (measured 2026-11-16/17)

**Since 2026-11-17 the second implementation is gone**: the independently written reference interpreter
modelled `mark`, `rewind` and machine states in superposition and was removed with them, so rungs 1 and 2 are
checked on `bennett-exec` against native only; the "independent" figures below are the measurements of
2026-11-16/17. Debt: "Resumed on 2026-11-17".

`experiments/northstar-ladder/README.md`, `front/tests/tests/ladder.rs`: unchanged archived five Int8
functions and 258-line hashtable, provenance checked against pinned Git blobs. Rungs 1/3 measured at `5361c71`,
after the file-runtime rebase; rung 2 repeated on 2026-11-17 against production `bd2e384` with persistent
independent snapshots. **The C portion of all three rungs passes as worded.**

Scalar domain: 131,840 tuples per compiler input, no exclusions, native O2 and O0/UBSan agree. Across
clang O0/O2 and both production modes: 527,360 native comparisons, 263,680 exact resets, 9,320,952
forward steps, zero faults (118.233 s). The independently written reference interpreter added 263,680
native comparisons and reversals of its own runs, zero faults (1,278.459 s). These slow sweeps are
explicit experiments; two modes of one executor are not counted as two implementations.

The original table's basic/grow at n=0,1,7,64,1000 passes all 40 full i64 production comparisons, native
O2 versus O0/ASan/UBSan, 195 console bytes/status 0, and two exact full-memory resets. O0/O2:
804,215/803,622 steps, 15,994,967/16,000,182 journal bytes; both images 2,108,912 memory bytes.
The independent interpreter also completed all ten full native results from both inputs and reversed its
own runs byte-exactly, with production state/step comparisons at checkpoints, completion and reset.
Its isolated release process passes in 41.091 s under the unchanged 120 s / 1 GiB cap. Before the change,
a fresh profile attributed 68.76% of sampled CPU time to slot copying/iteration/clone, with a 1,024-record
history clone costing 9.301 ms versus 11.538 us for the current state. `rpds` persistent history, slots,
frames, tape and byte map plus standard `Rc` cold metadata close the gap; the sharing regression failed
on the old model. No executor disagreement was found. No input was sampled or removed.

Musl hello: 13 exact native bytes/status 0, three identical same-executor replays and four full resets
at each clang level. O0/O2: 3,379/2,917 steps, 68,371/58,357 journal bytes,
2,108,896/2,106,160 full reset memory bytes. No incorrect C result was observed. These fresh receipts
supersede the early pre-file-runtime numbers. The runner now accepts rung 2; future resource stops
remain UNMEASURED and nonzero.
Final repository checks after rebasing on `bd2e384`: cargo test 471 passed/20 ignored, full frontend
182 passed/26 ignored, clippy and formatting clean; workspace-library clippy, tree guards and exact
discovery of all five ignored acceptance stages also pass. The measured 118-second scalar sweep is explicit experiment work, keeping it out of
the ordinary frontend run without changing its domain or assertions.
