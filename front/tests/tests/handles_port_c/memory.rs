use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use bennett_front_tests::{native_build, root};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use super::*;

#[allow(dead_code, reason = "shared native fallback oracle has additional entry points")]
#[path = "../fallback_support/native.rs"]
mod native;

fn lowered() -> &'static [(&'static str, String, ValidModule)] {
    static MODULES: OnceLock<Vec<(&'static str, String, ValidModule)>> = OnceLock::new();
    MODULES.get_or_init(|| modules("memory", "base", &[]))
}

fn native_memory() -> &'static Path {
    static NATIVE: OnceLock<PathBuf> = OnceLock::new();
    NATIVE.get_or_init(|| {
        let include = format!("-I{}", root().join("front/include").display());
        native_build(
            &source("memory"),
            "port_c_native_memory",
            &["-O0", "-DPORT_C_NATIVE", &include, "-ffunction-sections", "-Wl,--gc-sections"],
        )
    })
}

fn native_value(args: &[u64]) -> u128 {
    output(Command::new(native_memory()).args(args.iter().map(u64::to_string))).trim().parse().expect("native result")
}

#[test]
fn pointer_pairs_write_the_same_or_disjoint_bytes() {
    for (level, _, module) in lowered() {
        for kind in 0..3 {
            for prep in 0..4 {
                for which in 0..=u64::from(kind == 0) {
                    let want = native_value(&[0, prep, which, kind]);
                    assert_eq!(run(module, "pointer_pairs", &[prep, which, kind], 0).0, want, "{level}");
                }
            }
        }
    }
}

#[test]
fn a_disjoint_global_read_runs_through_two_callees() {
    for (level, _, module) in lowered() {
        for prep in 0..2 {
            assert_eq!(run(module, "two_callees", &[prep], 0).0, native_value(&[1, prep, 0, 0]), "{level}");
        }
    }
}

#[test]
fn straight_store_then_two_object_update_preserves_the_last_write() {
    let want = native_value(&[3, 1, 1, 0]);
    for (level, _, module) in lowered() {
        assert_eq!(run(module, "straight_then_later", &[3, 0], 0).0 & 0xffff, want, "{level}");
    }
}

#[test]
fn a_callee_measures_the_live_handle() {
    for (level, _, module) in lowered() {
        assert_eq!(run(module, "live_in_callee", &[0], 0).0, native_value(&[2, 1, 0, 0]), "{level}");
    }
}

#[test]
fn a_saved_restrict_pointer_reads_its_private_byte() {
    for (level, _, module) in lowered() {
        assert_eq!(run(module, "live_in_callee", &[1], 0).0, native_value(&[2, 1, 0, 1]), "{level}");
    }
}

#[test]
fn seeded_short_loops_match_native() {
    const SEED: u64 = 0x4206_b58a_eba4_927d;
    const SAMPLES: u64 = 9;
    let mut random = ChaCha8Rng::seed_from_u64(SEED);
    for sample in 0..SAMPLES {
        let count = 1 + sample % 3;
        let (mut packed, mut bias) = (0, 0);
        for object in 0..count {
            packed |= u64::from(random.random::<u8>()) << (8 * object);
            bias |= u64::from(random.random::<u8>()) << (8 * object);
        }
        let factor = u64::from(random.random::<u8>()) | 1;
        let initial = u64::from(random.random::<u32>());
        for prep in 0..8 {
            let args = [prep, count, initial, factor, bias, packed];
            let want = native_value(&args);
            for (level, _, module) in lowered() {
                assert_eq!(
                    run(module, "seeded_loop", &args, 0).0,
                    want,
                    "{level}: seed {SEED:#x}, sample {sample}, input {prep}"
                );
            }
        }
    }
}

#[test]
fn global_and_pointer_memops_export_the_native_span_and_preserve_phase() {
    for (level, _, module) in lowered() {
        for pointer in 0..2 {
            let native = [0, 1].map(|prep| {
                let want = native_value(&[4, prep, pointer, 0]);
                let (actual, stats) = run(module, "memops", &[prep, pointer], 0);
                assert_eq!(actual, want, "{level}, prep {prep}, pointer {pointer}");
                assert_eq!(stats.nonzero_releases, prep);
                want
            });
            let (state, _, reports) = before_measurement(module, "memops", UNBOUNDED, &[2, pointer], 0, 0);
            assert_eq!(reports.len(), 1);
            assert_eq!(reports[0].inputs, 2);
            assert!(
                state.classical.frames.iter().all(|frame| frame.func != reports[0].callee),
                "the writer has returned before measurement"
            );
            assert_complex(
                &pure(&state, &[1, 40, FAULT_BITS]),
                &BTreeMap::from([
                    (vec![0, (native[0] >> 8) as u64 & ((1 << 40) - 1), 0], C::new(S, 0.0)),
                    (vec![1, (native[1] >> 8) as u64 & ((1 << 40) - 1), 0], C::new(0.0, S)),
                ]),
                level,
            );
        }
    }
}

#[test]
fn ordinary_reads_beside_a_handle_give_both_packed_outcomes() {
    for (_, _, module) in lowered() {
        assert_values(module, "disjoint_read", &[0], 0..8, &[0x0102, 0x0502]);
    }
}

#[test]
fn a_partially_measured_span_can_be_read_as_an_ordinary_byte() {
    for (_, _, module) in lowered() {
        assert_values(module, "partial_span", &[0], 0..8, &[1, 5]);
    }
}

#[test]
fn two_pointer_arguments_write_the_same_definite_byte() {
    for (level, _, module) in lowered() {
        for (kind, want) in [(0, 0x0307), (1, 0x0705), (2, 0x0705)] {
            assert_eq!(run(module, "same_byte", &[kind], 0).0, want, "{level}: kind {kind}");
        }
    }
}

#[test]
fn measuring_a_slice_preserves_the_other_slice_until_measured() {
    for (level, _, module) in lowered() {
        assert_values(module, "partial_span", &[1], 0..8, &[0x0403, 0x4a33]);
        for seed in 0..8 {
            let (state, _, _) = before_measurement(module, "partial_span", UNBOUNDED, &[1], seed, 1);
            let value = run(module, "partial_span", &[1], seed).0 as u64;
            let q = u64::from(value == 0x4a33);
            let actual = pure(&state, &[1, 16, FAULT_BITS]);
            assert_eq!(actual.keys().collect::<Vec<_>>(), [&vec![q, value, 0]], "{level}, seed {seed}");
        }
    }
}

#[test]
fn measuring_one_addressed_byte_leaves_the_other_held() {
    // Addressed quantum memory is a device-language form. Keep byte promotion
    // and demotion under test alongside the corresponding slice program.
    let module = bennett_ir::load(
        r#"
memory 32
data 8 = i8 1, i8 2, i8 3, i8 4, i8 5, i8 6, i8 7
func @main() -> i16 {
entry:
 %q = qalloc 1
 h %q[0]
 x [10:4] ctrl %q[0]
 x [10:5] ctrl %q[0]
 x [11:1] ctrl %q[0]
 x [11:2] ctrl %q[0]
 x [11:3] ctrl %q[0]
 x [11:6] ctrl %q[0]
 %lo = measure i8 [10]
 %hi = measure i8 [11]
 %l = zext i8 %lo to i16
 %h = zext i8 %hi to i16
 %s = shl i16 %h, 8
 %result = or i16 %l, %s
 ret %result
}
"#,
    )
    .expect("device fixture");
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..8 {
        let mut executor = Executor::new(&module, entry(&module, "main"), &[], options(seed)).expect("device fixture");
        loop {
            let state = executor.snapshot();
            let frame = state.classical.frames.last().expect("live frame");
            if matches!(
                module.function(frame.func).block(frame.block).insts.get(frame.inst),
                Some(Inst::Measure { .. })
            ) {
                assert_eq!(state.quantum.cells.iter().map(|&(at, _)| at).collect::<Vec<_>>(), [10, 11]);
                assert_eq!(executor.step(), None);
                break;
            }
            assert_eq!(executor.step(), None);
        }
        let state = executor.snapshot();
        assert_eq!(state.quantum.cells.iter().map(|&(at, _)| at).collect::<Vec<_>>(), [11]);
        let lo = state.classical.memory[10];
        let hi = match lo {
            3 => 4,
            51 => 74,
            _ => panic!("unexpected low byte {lo}"),
        };
        let want = u128::from(lo) | u128::from(hi) << 8;
        assert_eq!(executor.run(), Outcome::Returned(Some(want)));
        let state = executor.snapshot();
        assert!(state.quantum.cells.is_empty());
        assert_eq!(state.classical.memory[8..15], [1, 2, lo, hi, 5, 6, 7]);
        seen.insert(want);
    }
    assert_eq!(seen, [0x0403, 0x4a33].into());
}

#[test]
fn an_ordinary_selector_can_measure_or_return() {
    for (level, _, module) in lowered() {
        assert_eq!(run(module, "selector", &[0], 0).0, 17, "{level}");
        assert_values(module, "selector", &[1], 0..8, &[6, 10]);
    }
}

#[test]
fn a_measured_local_leaves_no_held_bytes_or_result_handle_at_return() {
    for (level, _, module) in lowered() {
        assert_values(module, "measured_local", &[], 0..8, &[0x05_05_03, 0x07_07_03]);
        let (before, _, reports) = before_measurement(module, "measured_local", UNBOUNDED, &[], 0, 0);
        assert_eq!(reports.len(), 1);
        assert_eq!(before.classical.handles.1.iter().map(|h| h.2).collect::<Vec<_>>(), [1, 8, FAULT_BITS]);
        let (after_value, _, _) = before_measurement(module, "measured_local", UNBOUNDED, &[], 0, 1);
        assert_eq!(after_value.classical.handles.1.iter().map(|h| h.2).collect::<Vec<_>>(), [FAULT_BITS]);
        let (_, stats) = run(module, "measured_local", &[], 0);
        assert_eq!(
            (stats.memory_qubit_bytes, stats.live_qubits, stats.leftover_qubits, stats.nonzero_releases),
            (0, 0, 0, 0),
            "{level}"
        );
    }
}

#[test]
fn one_apply_exports_every_changed_bit_of_two_objects() {
    for (level, _, module) in lowered() {
        for (prep, want) in [(0, 0x03_0303), (1, 0x07_4501)] {
            assert_eq!(run(module, "two_objects", &[prep], 0).0, want, "{level}");
            let (_, _, reports) = before_measurement(module, "two_objects", UNBOUNDED, &[prep], 0, 0);
            assert_eq!(reports.len(), 1);
        }
    }
}

#[test]
fn a_pointer_reads_the_disjoint_ordinary_byte() {
    for (level, _, module) in lowered() {
        assert_eq!(run(module, "disjoint_read", &[1], 0).0, 0x0509, "{level}");
    }
}

#[test]
fn the_fallback_memory_bodies_match_native_images_and_weights() {
    let include = format!("-I{}", root().join("front/include").display());
    let exe = native_build(
        &source("fallback"),
        "port_c_native_fallback",
        &["-O0", "-DPORT_C_NATIVE", &include, "-ffunction-sections", "-Wl,--gc-sections"],
    );
    let lowered = modules("fallback", "base", &[]);
    for (shape, name) in ["store", "memset", "nested"].into_iter().enumerate() {
        let native = native::Native {
            images: (0..8)
                .map(|prep| {
                    let text = output(Command::new(&exe).args([prep.to_string(), shape.to_string()]));
                    let bytes: Vec<u8> =
                        text.split_whitespace().map(|b| b.parse().expect("native image byte")).collect();
                    native::Image { bits: prep, memory: bytes.try_into().expect("whole native image") }
                })
                .collect(),
        };
        for (level, text, module) in &lowered {
            let address = text
                .lines()
                .skip_while(|line| line.trim() != "; @image")
                .nth(1)
                .expect("image data")
                .split_whitespace()
                .nth(1)
                .expect("image address")
                .parse::<usize>()
                .expect("address");
            for prep in 0..=9 {
                let (state, _, reports) =
                    before_measurement(module, "fallback", UNBOUNDED, &[prep, shape as u64], 0, 0);
                assert_eq!(reports.len(), 1);
                assert_eq!(
                    &state.classical.memory[address..address + native::INITIAL_IMAGE.len()],
                    &native::INITIAL_IMAGE
                );
                let mut probabilities = BTreeMap::<u128, f64>::new();
                for (values, amplitude) in pure(&state, &[1, 1, 1, 64, 32, FAULT_BITS]) {
                    let [q, r, y, lo, hi, 0] = values.as_slice() else { panic!("unexpected values {values:?}") };
                    let packed = u128::from(q | r << 1 | y << 2) | u128::from(*lo) << 3 | u128::from(*hi) << 67;
                    *probabilities.entry(packed).or_default() += amplitude.norm_sqr();
                }
                let expected = native.measured(&native::prepared(prep as usize));
                assert_eq!(
                    probabilities.keys().collect::<Vec<_>>(),
                    expected.keys().collect::<Vec<_>>(),
                    "{name} {level}"
                );
                for (key, p) in probabilities {
                    assert!((p - expected[&key]).abs() <= TOLERANCE, "{name} {level} prep {prep}: {key:#x}");
                }
                if prep < 8 {
                    let (actual, stats) = run(module, "fallback", &[prep, shape as u64], 0);
                    assert_eq!(actual, native.images[prep as usize].measured());
                    assert_eq!(stats.nonzero_releases, 0);
                }
            }
        }
    }
}

#[test]
fn later_applied_updates_use_the_earlier_stores() {
    for (level, _, module) in lowered() {
        for shape in 0..3 {
            let expected = (0..4)
                .map(|prep| {
                    let (q, r) = (prep & 1, prep >> 1);
                    let bytes = match shape {
                        0 if r == 1 => 7 | 9 << 8,
                        0 => (3 + 2 * q) | 13 << 8,
                        1 => q + 1 + 4 * r,
                        _ => q | (if r == 1 { 2 } else { q + 5 }) << 8,
                    };
                    u128::from(bytes | q << 16 | r << 17)
                })
                .collect::<Vec<_>>();
            for seed in 0..64 {
                assert_eq!(run(module, "straight_then_later", &[4, shape], seed).1.nonzero_releases, 0, "{level}");
            }
            assert_values(module, "straight_then_later", &[4, shape], 0..64, &expected);
        }
    }
}

#[test]
fn callees_measure_disjoint_and_previously_measured_slices() {
    for (_, _, module) in lowered() {
        assert_values(module, "measure_other", &[], 0..32, &[0x00_01_01_06, 0x01_05_05_06]);
    }
}
