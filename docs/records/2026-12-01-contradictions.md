# 2026-12-01 · Passages that disagree

Found while the documents were sorted on 2026-12-01 (`8b2b9ca2` to `3399d320`). The sort moved text without
deciding between passages, so each pair below still stands. None is settled. Each is to be settled by reading what
the code and its tests do; a pair that turns out to be a question about what Bennett should do goes to the
maintainer. Line numbers are those of the sorting commits and may have moved since: find the passage by its subject.

| Subject | One passage says | The other says |
|---|---|---|
| Header search order | A user's `-I` copy of `bq.h` is never selected (`docs/design/front.md:128–133`, `front/src/driver/Driver.cpp:267–269`). | A clang configuration file can put its `-I` folder before the driver's (`docs/DEBTS.md:63–65`). |
| Runtime reductions | A floating-point reduction in a runtime leaves an operation and is refused by name (`docs/design/front.md:76–80`, `front/src/lowering/Reductions.h:28–30`). | Four one-lane reductions leave no operation and compile (`docs/DEBTS.md:67–68`). |
| Measuring ceiling | All evaluated inputs must finish for the largest count to cover them (`docs/HANDLES.md:488–496`). | The build procedure stops doubling once each call has one finished input (`docs/HANDLES.md:515–523`, `docs/DEBTS.md:71–76`). |
| Block placement | `apply` chooses a free aligned base and fails if there is none (`docs/HANDLES.md:389–395`). | One fixed candidate, and fault 19 if one byte there holds qubits, with no search (`docs/HANDLES.md:1120`, row D12; `docs/design/device.md:240–244`). |
| Fault 24 | Inside an applied function, `bad_argument` comes only from a section 8 library stop (`docs/HANDLES.md:218–222`). | A direct call may also deliver that code inside an applied function (`docs/HANDLES.md:290–297`). |
| Private writes | Memory-writing calls are refused inside `apply` (`docs/design/runtime.md:47–51`). | Private writes are allowed and undone or discarded (`docs/design/device.md:184–196`, `docs/HANDLES.md:443–446`). |
| Coherence coverage | The coherent class may never shrink (`docs/design/model.md:164–166`, `docs/records/2026-12-01-decisions.md:87–88`). | Several covered shapes left with the marker interface and their handle-form comparison programs are owed (`docs/design/model.md:181–185`, `docs/records/2026-12-01-decisions.md:116–132`, question 8). |
| Known wrong results | None are known; the witnesses went with the old layer (`docs/records/2026-12-01-removal.md:133–136`). | A partial `sigjmp_buf` copy can choose the wrong continuation, with an ignored witness (`docs/DEBTS.md:91–93`, `rt/musl/tests/sigjmp_copy.rs:14–17`). |
| Register-form address operand | A derived argument form will name bits at an address (`docs/design/device.md:178–180`). | That addition was withdrawn (`docs/records/2026-12-01-decisions.md:108–110`, question 5). |
| Landing procedure | Checks run on the tip of a landed unit (`docs/records/2026-12-01-removal.md:150–151`). | Checks run on each small commit, which replaces landing by units (`docs/records/2026-12-01-decisions.md:46–52`, `CONTRIBUTING.md:7–8`). |
| Finite-state argument | Frames are bounded by the allocated memory alone (`docs/design/model.md:97–102`). | The bound is the longest call chain or the step budget, and it is missing for call frames with no slots (`docs/design/device.md:588–592`, `docs/DEBTS.md:101–103`). |
| `stackrestore` | An operand that is not a saved stack pointer faults (`docs/SYNTAX.md:34`). | An unsaved pointer in range works (`docs/APPLY-STEP.md:71–73`, `docs/DEBTS.md:101–103`). |
| Fault table for `fault NAME` | The table that instruction uses ends at code 19 (`docs/APPLY-STEP.md:92–110`). | The device's list has codes 20 to 24, including `bad_argument` (`docs/design/device.md:381–388`, `docs/SYNTAX.md:331–337`, `crates/ir/src/fault.rs:76–86`). |
