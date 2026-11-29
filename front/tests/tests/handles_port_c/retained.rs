use std::sync::OnceLock;

use super::*;

fn lowered() -> &'static [(&'static str, String, ValidModule)] {
    static MODULES: OnceLock<Vec<(&'static str, String, ValidModule)>> = OnceLock::new();
    MODULES.get_or_init(|| modules("retained", "base", &[]))
}

fn phase(bit: u64) -> C {
    if bit == 0 { C::new(1.0, 0.0) } else { C::i() }
}

#[test]
fn changing_the_target_and_using_a_control_have_distinct_recomputation_results() {
    for (level, _, module) in lowered() {
        for kind in 0..4 {
            for prep in 0..2 {
                assert_eq!(run(module, "recompute_pair", &[prep, kind, 0], 0).0, 0x0903);
                let q = prep ^ u64::from(kind >= 2);
                assert_eq!(run(module, "recompute_pair", &[prep, kind, 1], 0).0, q.into());
            }

            let args = [2, kind, 0];
            let (state, stats, _) = before_measurement(module, "recompute_pair", UNBOUNDED, &args, 0, 0);
            let widths = if kind == 3 { vec![1, 1, 1, FAULT_BITS, 8, 8] } else { vec![1, 1, FAULT_BITS, 8, 8] };
            let actual = rows(&state, &widths)
                .into_iter()
                .map(|(v, hidden, amplitude)| {
                    let n = v.len();
                    assert_eq!(&v[n - 4..], &[u64::from(kind != 0), 0, 3, 9]);
                    if kind == 3 {
                        assert_eq!(v[1], 0, "the unchanged source interferes to zero");
                    }
                    ([v[0], v[n - 2] | v[n - 1] << 8], hidden, amplitude)
                })
                .collect::<Vec<_>>();
            let mut expected = Vec::new();
            for old in 0..2 {
                for bit in 0..2 {
                    let before_h = old ^ u64::from(kind >= 2);
                    let sign = if (before_h & bit) ^ u64::from(kind == 1 && old == 1) == 0 { 1.0 } else { -1.0 };
                    let hidden = if kind >= 2 { old } else { 0 };
                    expected.push(([bit, 0x0903], hidden, C::new(sign / 2.0, 0.0)));
                }
            }
            assert_complex(&density(&actual), &density(&expected), &format!("{level}, kind {kind}"));
            let kept = match kind {
                2 => 16,
                3 => 8,
                _ => 0,
            };
            assert_eq!(stats.leftover_qubits, kept, "{level}, kind {kind}");
            assert_eq!(stats.nonzero_releases, u64::from(kept / 8), "{level}, kind {kind}");
        }
    }
}

#[test]
fn two_object_update_clears_only_recomputable_inputs() {
    let packed = |prep: u64| {
        if prep & 4 != 0 { 0x0d07 } else { (3 + 2 * (prep & 1)) | (9 + (prep & 2)) << 8 }
    };
    for (level, _, module) in lowered() {
        for changed in 0..2 {
            for prep in 0..8 {
                assert_eq!(run(module, "two_stage", &[prep, changed], 0).0, packed(prep).into(), "{level}");
            }
            let (state, stats, reports) = before_measurement(module, "two_stage", UNBOUNDED, &[8, changed], 0, 0);
            let actual = rows(&state, &[1, 1, 1, 8, 8, FAULT_BITS])
                .into_iter()
                .map(|(v, hidden, amplitude)| {
                    assert_eq!(v[5], 0);
                    ([v[0] | v[1] << 1 | v[2] << 2, v[3] | v[4] << 8], hidden, amplitude)
                })
                .collect::<Vec<_>>();
            let expected = (0..8)
                .map(|prep| {
                    let sign = if prep & 2 == 0 { 1.0 } else { -1.0 };
                    let amplitude = phase(prep & 1) * (sign * S / 2.0);
                    ([prep ^ changed, packed(prep)], prep & changed, amplitude)
                })
                .collect::<Vec<_>>();
            assert_complex(&density(&actual), &density(&expected), &format!("{level}, changed={changed}"));
            assert_eq!(stats.leftover_qubits, 8 * changed as u32);
            assert_eq!(reports.len(), 5 - changed as usize);
        }
    }
}

#[test]
fn memory_overwrites_keep_only_the_unrecoverable_old_byte() {
    for (level, _, module) in lowered() {
        for shape in 0..3 {
            let (state, stats, _) = before_measurement(module, "memory_overwrites", UNBOUNDED, &[shape], 0, 0);
            let widths = if shape == 2 { [1, 1, FAULT_BITS, 8] } else { [1, 1, 8, FAULT_BITS] };
            let actual = rows(&state, &widths)
                .into_iter()
                .map(|(v, _, amp)| {
                    let (byte, fault) = if shape == 2 { (v[3], v[2]) } else { (v[2], v[3]) };
                    assert_eq!(fault, 0);
                    (vec![v[0], v[1], byte], amp)
                })
                .collect();
            let mut expected = BTreeMap::new();
            for q in 0..2 {
                for r in 0..=u64::from(shape == 2) {
                    let byte = if r == 1 {
                        0xc3
                    } else if shape == 1 || q == 0 {
                        0x41
                    } else {
                        0xa2
                    };
                    expected.insert(vec![q, r, byte], phase(q) * if shape == 2 { 0.5 } else { S });
                }
            }
            assert_complex(&actual, &expected, &format!("{level}, shape={shape}"));
            let packed: Vec<_> = expected.keys().map(|v| u128::from(v[2] | v[0] << 8 | v[1] << 9)).collect();
            assert_values(module, "memory_overwrites", &[shape], 0..16, &packed);
            assert_eq!(stats.leftover_qubits, if shape == 2 { 8 } else { 0 });
        }
    }
}

#[test]
fn an_unchanged_source_clears_old_bytes_and_restores_interference() {
    for (level, _, module) in lowered() {
        let (state, stats, _) = before_measurement(module, "overwrite_source", UNBOUNDED, &[0], 0, 0);
        assert_complex(
            &pure(&state, &[1, 8, FAULT_BITS, 1]),
            &BTreeMap::from([(vec![0, 3, 0, 0], C::new(1.0, 0.0))]),
            level,
        );
        let (out, done) = run(module, "overwrite_source", &[0], 0);
        assert_eq!(out, 3);
        assert_eq!((stats.leftover_qubits, done.leftover_qubits, done.nonzero_releases), (0, 0, 0));
    }
}

#[test]
fn an_overwrite_after_a_gate_keeps_the_old_byte() {
    for (level, _, module) in lowered() {
        assert_values(module, "overwrite_source", &[1], 0..16, &[3, 0x103]);
        for seed in 0..16 {
            assert_eq!(run(module, "overwrite_source", &[1], seed).1.leftover_qubits, 8, "{level}");
        }
    }
}

#[test]
fn squaring_loop_preserves_the_old_value_and_exports_the_new_byte() {
    for (level, _, module) in lowered() {
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..16 {
            let (value, stats) = run(module, "square_loop", &[], seed);
            let (x, y) = (value & 0xff, value >> 8);
            let mut expected = 4_u8;
            let mut t = x;
            while t > 0 {
                expected = expected.wrapping_mul(expected).wrapping_add(t as u8);
                t >>= 1;
            }
            assert_eq!(y, u128::from(expected), "{level} x={x}");
            assert_eq!((stats.nonzero_releases, stats.leftover_qubits), (1, 8));
            seen.insert(x);
        }
        assert_eq!(seen, [0, 1, 2, 3].into());
    }
}
