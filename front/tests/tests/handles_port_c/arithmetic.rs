use std::sync::OnceLock;

use bennett_front_tests::{c_dir, corpus_names, native_results};
use bennett_ir::Fault;

use super::*;

fn lowered() -> &'static [(&'static str, String, ValidModule)] {
    static MODULES: OnceLock<Vec<(&'static str, String, ValidModule)>> = OnceLock::new();
    MODULES.get_or_init(|| modules("arithmetic", "base", &[]))
}

fn report_budget(reports: &[ApplyReport]) -> u64 {
    assert_eq!(reports.len(), 2, "decision computed and cleared");
    assert_eq!(reports[0].callee, reports[1].callee);
    let budget = reports[0].largest.expect("decision completed");
    for report in reports {
        assert_eq!(report.largest, Some(budget));
        assert_eq!(report.at_budget, 0);
    }
    budget
}

#[test]
fn ordinary_gate_position_does_not_spend_private_steps() {
    for (level, _, module) in lowered() {
        let (_, _, reports) = before_measurement(module, "gate_sites", UNBOUNDED, &[1, 1, 0, 1, 0], 0, 0);
        let budget = report_budget(&reports);
        for site in 0..=64 {
            let args = [site + 1, 1, site, 1, 0];
            let (state, stats, reports) = before_measurement(module, "gate_sites", budget, &args, 0, 0);
            assert_eq!(report_budget(&reports), budget, "{level}, site {site}");
            assert_eq!(stats.nonzero_releases, 0);
            assert_complex(
                &pure(&state, &[1, 1, FAULT_BITS]),
                &BTreeMap::from([(vec![0, 0, 0], C::new(S, 0.0)), (vec![1, 1, 0], C::new(S, 0.0))]),
                level,
            );
            assert!(matches!(run_at(module, "gate_sites", budget, &args, 0).0, 0 | 0x101));
        }
    }
}

#[test]
fn nested_split_guards_and_late_gates_preserve_complex_state_at_the_measured_budget() {
    for (level, _, module) in lowered() {
        let (_, _, reports) = before_measurement(module, "gate_sites", UNBOUNDED, &[0, 0, 0, 1, 1], 0, 0);
        let budget = report_budget(&reports);
        let (_, _, short) = before_measurement(module, "gate_sites", budget - 1, &[0, 0, 0, 1, 1], 0, 0);
        assert!(
            short.iter().any(|report| report.at_budget > 0),
            "{level}: one fewer private step must be insufficient"
        );
        for [n, m, site, enable] in
            [[0, 0, 0, 1], [0, 3, 0, 1], [200, 0, 199, 1], [200, 3, 199, 1], [200, 3, 199, 0], [200, 3, 200, 1]]
        {
            let args = [n, m, site, enable, 1];
            let (state, stats, reports) = before_measurement(module, "gate_sites", budget, &args, 0, 0);
            if enable == 0 {
                assert!(reports.is_empty());
            } else {
                assert_eq!(report_budget(&reports), budget);
            }
            assert_eq!(stats.nonzero_releases, 0);
            let mut expected = BTreeMap::new();
            for x in 0..4 {
                let amplitude = if x < 2 { C::new(0.5, 0.0) } else { C::new(0.0, 0.5) };
                let mut y = [amplitude, C::default()];
                if x == 2 && enable != 0 {
                    for i in 0..n {
                        for j in 0..m {
                            if i == site && j == 1 {
                                y = [(y[0] + y[1]) * S, (y[0] - y[1]) * S * C::i()];
                            } else if (i ^ j) & 1 != 0 {
                                y[1] = -y[1];
                            }
                        }
                    }
                }
                for (bit, value) in y.into_iter().enumerate() {
                    expected.insert(vec![x, bit as u64, 0], value);
                }
            }
            assert_complex(&pure(&state, &[2, 1, FAULT_BITS]), &expected, &format!("{level}, {args:?}"));
            run_at(module, "gate_sites", budget, &args, 0);
        }
    }
}

#[test]
fn one_apply_exports_the_xor_accumulator_and_known_overwrite() {
    for (level, _, module) in lowered() {
        let mut expected = BTreeMap::new();
        for x in 0..4 {
            for start in 0..2 {
                let (mut a, mut b, mut t) = (start, 5, x);
                while t != 0 {
                    let delta = 19 * t + 1;
                    a ^= delta;
                    b = (3 * b + delta) & 255;
                    t >>= 1;
                }
                expected.insert(vec![x, a, b, 0], C::new(0.5 * S, 0.0));
            }
        }
        let (state, _, reports) = before_measurement(module, "mixed", UNBOUNDED, &[], 0, 0);
        assert_eq!(reports.len(), 1);
        assert_complex(&pure(&state, &[2, 8, 8, FAULT_BITS]), &expected, level);
    }
}

#[test]
fn wide_apply_exports_overwrites_and_preserves_the_high_bits_and_phases() {
    for (level, _, module) in lowered() {
        for i in [0, 61, 62, 63, 255] {
            let mut expected = BTreeMap::new();
            for q in 0..4 {
                let (mut a, mut c, mut d) = (0x3020_3040_5060_7080u64, 0xabcdu16, 0x66u8);
                let mut t = q;
                while t != 0 {
                    a ^= (1 << ((i + t) & 63)) | t;
                    c = c.wrapping_mul(3).wrapping_add((t ^ i) as u16);
                    d = d.wrapping_mul(5) ^ t as u8;
                    t >>= 1;
                }
                let amplitude = if q < 2 { C::new(0.5, 0.0) } else { C::new(0.0, 0.5) };
                expected.insert(vec![q, a, c.into(), d.into(), 0], amplitude);
            }
            let (_, _, measured) = before_measurement(module, "wide", UNBOUNDED, &[i], 0, 0);
            let budget = measured[0].largest.expect("wide apply completed");
            let (state, _, exact) = before_measurement(module, "wide", budget, &[i], 0, 0);
            assert_eq!(exact.len(), 1, "the C loop produces all three outputs in one apply");
            assert_eq!(exact[0].at_budget, 0);
            assert_complex(&pure(&state, &[2, 64, 16, 8, FAULT_BITS]), &expected, &format!("{level} i={i}"));
        }
    }
}

#[test]
fn moving_arithmetic_across_apply_preserves_thesis_results_and_state() {
    for (level, _, module) in lowered() {
        for kind in 0..5 {
            for seed in 0..64 {
                let (a, sa) = run(module, "thesis_pair", &[kind, 0], seed);
                let (b, sb) = run(module, "thesis_pair", &[kind, 1], seed);
                assert_eq!(
                    (a, sa.nonzero_releases, sa.nonzero_release_weight),
                    (b, sb.nonzero_releases, sb.nonzero_release_weight)
                );
                match kind {
                    0 | 1 => assert_eq!(a, 0),
                    2 | 3 => assert_eq!(a, 1),
                    _ => {
                        assert!(a <= 1);
                        assert_eq!(sa.nonzero_releases, 1);
                        assert!((sa.nonzero_release_weight - 0.5).abs() <= TOLERANCE);
                    }
                }
            }
        }
        for inside in 0..2 {
            let (state, _, _) = before_measurement(module, "thesis_pair", UNBOUNDED, &[2, inside], 0, 0);
            assert_complex(
                &pure(&state, &[1, 32, FAULT_BITS]),
                &BTreeMap::from([(vec![0, 0, 0], C::new(S, 0.0)), (vec![1, 10, 0], C::new(S, 0.0))]),
                level,
            );
        }
        for param in [0, 1, 7, 200, 255] {
            for seed in 0..64 {
                let (a, sa) = run(module, "coarse", &[param, 0], seed);
                let (b, sb) = run(module, "coarse", &[param, 1], seed);
                assert_eq!(a, b, "{level}, param={param}, seed={seed}");
                assert_eq!((sa.nonzero_releases, sb.nonzero_releases), (0, 0));
                let (out, key, bit) = (a & 0xffff_ffff, a >> 32 & 0xff, a >> 40 & 0xff);
                let (first, copy, early) = (a >> 48 & 1, a >> 50 & 1, a >> 56);
                let k = u128::from(param ^ 0x5a);
                let p = u128::from(param);
                let want = if bit == 1 { p + k } else { first * 5 + p };
                assert_eq!((out, key, copy, early), (want ^ first, k, bit, (p * 3 + 1) & 0xff));
            }
            for seed in 0..2 {
                let checkpoint = |inside| before_measurement(module, "coarse", UNBOUNDED, &[param, inside], seed, 3);
                let (a, _, outside) = checkpoint(0);
                let (b, _, inside) = checkpoint(1);
                assert_eq!((outside.len(), inside.len()), (1, 1));
                assert_ne!(outside[0].callee, inside[0].callee, "ordinary arithmetic moves into the apply");
                let widths = [1, 1, 8, 1, 32, FAULT_BITS];
                let a = pure(&a, &widths);
                let first = a.first_key_value().expect("both coherent inputs").0[0];
                let k = param ^ 0x5a;
                let expected = BTreeMap::from([
                    (vec![first, 0, k, 0, (first * 5 + param) ^ first, 0], C::new(S, 0.0)),
                    (vec![first, 1, k, 1, (param + k) ^ first, 0], C::new(S, 0.0)),
                ]);
                assert_complex(&a, &expected, &format!("{level}, coarse({param}), outside"));
                assert_complex(&pure(&b, &widths), &expected, &format!("{level}, coarse({param}), inside"));
            }
        }
    }
}

#[test]
fn current_volatile_handle_controls_cancel_before_and_after_the_flip() {
    for (level, _, module) in lowered() {
        let (state, _, _) = before_measurement(module, "current_control", UNBOUNDED, &[], 0, 0);
        assert_complex(
            &pure(&state, &[1, 1, FAULT_BITS]),
            &BTreeMap::from([(vec![0, 0, 0], C::new(S, 0.0)), (vec![1, 0, 0], C::new(S, 0.0))]),
            level,
        );
        assert_values(module, "current_control", &[], 0..8, &[0]);
    }
}

#[test]
fn applied_return_address_is_nonnull_for_both_inputs() {
    for (level, text, module) in lowered() {
        assert!(text.contains(" = retaddr 0"), "{level}");
        let (_, _, reports) = before_measurement(module, "retaddr", UNBOUNDED, &[], 0, 0);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].inputs, 2);
        assert_values(module, "retaddr", &[], 0..16, &[1, 18]);
    }
}

#[test]
fn moving_key_arithmetic_across_apply_preserves_corpus_amplitudes_and_fault_weights() {
    const INPUTS: u64 = 1 << u8::BITS;
    let include = format!("-I{}", c_dir().display());
    let modules = modules("corpus", "key", &[&include]);
    for name in corpus_names() {
        let entry = format!("port_{name}");
        let faulting = |x| x == 0 && name.ends_with("divide");
        let inputs: Vec<_> = (0..INPUTS).filter(|&x| !faulting(x)).collect();
        let native: BTreeMap<_, _> = inputs.iter().copied().zip(native_results(&name, &inputs)).collect();
        for (level, _, module) in &modules {
            for key in [0, 5] {
                let mask = (key * 37 + 11) % INPUTS;
                let fault = Fault::DivideByZero.code();
                let expected: State = (0..INPUTS)
                    .map(|q| {
                        let x = q ^ mask;
                        let (y, code) = if faulting(x) { (0, fault) } else { (native[&x], 0) };
                        (vec![q, y, code], C::new(1.0 / (INPUTS as f64).sqrt(), 0.0))
                    })
                    .collect();
                for inside in 0..2 {
                    let args = [key, inside];
                    let (state, stats, reports) = before_measurement(module, &entry, UNBOUNDED, &args, 0, 0);
                    assert_eq!(reports.len(), 1);
                    assert_eq!((reports[0].inputs, reports[0].at_budget), (INPUTS, 0));
                    let actual = pure(&state, &[8, 32, FAULT_BITS]);
                    let weight: f64 = actual.iter().filter(|(v, _)| v[2] != 0).map(|(_, amp)| amp.norm_sqr()).sum();
                    let want = f64::from(faulting(0)) / INPUTS as f64;
                    assert!((weight - want).abs() <= TOLERANCE);
                    assert!((stats.region_fault_weight - want).abs() <= TOLERANCE);
                    assert_eq!(stats.region_faults, u64::from(faulting(0)));
                    assert_complex(&actual, &expected, &format!("{level}, {name}, {args:?}"));
                }
            }
        }
    }
}
