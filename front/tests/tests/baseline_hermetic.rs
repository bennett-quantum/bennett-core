//! Observe the bitcode that bennett-cc actually uses for the declaration check.
//! See the baseline rules in docs/DESIGN.md, "The declaration check".
use bennett_front_tests::{clang, front, out_dir};
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WIDTHS: &str = "
int main(void) {
    struct __bennett_reg r = bq_alloc(1);
    (void)bq_width(r);
    (void)bq_width(r);
    return 7;
}
";
const CLAIM: &str = "__attribute__((const)) __UINT64_TYPE__ (bq_width)(struct __bennett_reg);\n";
const CALL_REFUSAL: &str =
    "a call of the device function @bq_width has attributes that let LLVM remove or move its calls";
const O2: &[&str] = &["-O2"];
const X86_64: &str = "--target=x86_64-unknown-linux-gnu";

// The shim invokes the same clang with its original name, so default clang config search still works.
// Only the baseline invocation is captured. Copy its output before bennett-cc removes the temporary.
const CAPTURE_CLANG: &str = r#"#!/bin/sh
set -eu
dir=${0%/*}
IFS= read -r clang < "$dir/real-clang"
baseline=
previous=
for arg do
    case "$arg" in */bq-baseline.c) baseline=yes;; esac
    if [ "$previous" = -o ]; then
        output=$arg
    fi
    previous=$arg
done
if [ -z "$baseline" ]; then
    exec "$clang" "$@"
fi
printf '%s\000' "$@" > "$dir/baseline.args"
env -0 > "$dir/baseline.env"
"$clang" "$@"
cp "$output" "$dir/baseline.bc"
"#;

struct Fixture {
    dir: PathBuf,
    path: OsString,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = out_dir().join(format!("hermetic_{name}_{}", std::process::id()));
        fs::create_dir_all(dir.join("tmp")).expect("create the fixture");
        let path = env::var_os("PATH").expect("test tools on PATH");
        let clang = clang();
        let clang = if clang.components().count() == 1 {
            clang
        } else {
            std::path::absolute(clang).expect("resolve the configured clang path")
        };
        fs::write(dir.join("real-clang"), format!("{}\n", clang.display())).expect("write the clang path");
        let shim = dir.join("capture-clang");
        fs::write(&shim, CAPTURE_CLANG).expect("write the clang shim");
        fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).expect("make the shim executable");
        Self { dir, path }
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.join(name);
        fs::create_dir_all(path.parent().expect("parent directory")).expect("create the fixture directory");
        fs::write(&path, text).expect("write the fixture input");
        path
    }

    fn units(&self) -> (PathBuf, PathBuf) {
        (self.file("clean.c", WIDTHS), self.file("claim.c", &format!("{CLAIM}{WIDTHS}")))
    }

    fn run(&self, source: &Path, args: &[&str], variables: &[(&str, &str)]) -> Run {
        for name in ["baseline.args", "baseline.env", "baseline.bc"] {
            let path = self.dir.join(name);
            if path.exists() {
                fs::remove_file(path).expect("remove the previous capture");
            }
        }
        let compiled = self.dir.join("unit.ll");
        let command = std::path::absolute(front().with_file_name("bennett-cc")).expect("find bennett-cc");
        let result = Command::new(command)
            .env_clear()
            .env("PATH", &self.path)
            .env("TMPDIR", self.dir.join("tmp"))
            .env("CLANG", self.dir.join("capture-clang"))
            .envs(variables.iter().copied())
            .current_dir(&self.dir)
            .args(args)
            .arg("-o")
            .arg(&compiled)
            .arg(source)
            .output()
            .expect("run bennett-cc");
        let why = format!("{source:?} {args:?}\n{}", String::from_utf8_lossy(&result.stderr));
        let capture = |name| fs::read(self.dir.join(name)).unwrap_or_else(|e| panic!("{why}\n{name}: {e}"));
        let baseline = capture("baseline.bc");
        assert!(baseline.starts_with(b"BC\xc0\xde"), "{why}\nexpected LLVM bitcode from clang");
        let argv = nul_strings(capture("baseline.args"));
        let environment: BTreeMap<_, _> = nul_strings(capture("baseline.env"))
            .into_iter()
            .filter_map(|entry| {
                let (key, value) = entry.split_once('=').expect("environment entry");
                // The shell running the shim can export these itself.
                (!matches!(key, "PWD" | "SHLVL" | "_")).then(|| (key.to_owned(), value.to_owned()))
            })
            .collect();
        let inherited = |key, default| {
            variables.iter().find(|(name, _)| *name == key).map_or(default, |(_, value)| *value).to_owned()
        };
        assert_eq!(
            environment,
            BTreeMap::from([
                ("CLANG_NO_DEFAULT_CONFIG".into(), "1".into()),
                ("PATH".into(), inherited("PATH", self.path.to_str().expect("UTF-8 PATH"))),
                ("TMPDIR".into(), inherited("TMPDIR", text(&self.dir.join("tmp")))),
            ]),
            "{why}\nbaseline environment",
        );
        let ir = compiled.exists().then(|| fs::read_to_string(compiled).expect("read the LLVM output"));
        Run { result, ir, argv, baseline, why }
    }
}

fn nul_strings(bytes: Vec<u8>) -> Vec<String> {
    let all = String::from_utf8(bytes).expect("UTF-8 capture");
    all.split_terminator('\0').map(str::to_owned).collect()
}

fn text(path: &Path) -> &str {
    path.to_str().expect("UTF-8 fixture path")
}

struct Run {
    result: Output,
    ir: Option<String>,
    argv: Vec<String>,
    baseline: Vec<u8>,
    why: String,
}

impl Run {
    fn baseline_options(&self, expected: &[&str]) {
        // Check the exact option boundary, including options clang might accept but which produce identical IR.
        assert!(self.argv.len() >= 13, "{}\nbaseline command: {:?}", self.why, self.argv);
        let (fixed, options) = self.argv.split_at(4);
        assert_eq!(&fixed[..3], ["--no-default-config", "-nostdinc", "-include"], "{}", self.why);
        assert!(fixed[3].ends_with("/bq-prefix.h"), "{}", self.why);
        let (options, compile) = options.split_at(options.len() - 9);
        assert_eq!(options, expected, "{}\nforwarded baseline options", self.why);
        assert_eq!(&compile[..6], ["-emit-llvm", "-c", "-Xclang", "-disable-llvm-passes", "-x", "c"], "{}", self.why);
        assert_eq!(Path::new(&compile[6]), Path::new(&fixed[3]).with_file_name("bq-baseline.c"), "{}", self.why);
        assert_eq!(compile[7], "-o", "{}", self.why);
    }

    fn same_baseline(&self, control: &Run) {
        let difference = self.baseline.iter().zip(&control.baseline).position(|(a, b)| a != b);
        assert!(
            difference.is_none() && self.baseline.len() == control.baseline.len(),
            "{}\nbaseline differs from {}\nfirst different byte: {difference:?}, lengths: {} and {}",
            self.why,
            control.why,
            self.baseline.len(),
            control.baseline.len()
        );
    }

    fn accepted(&self) -> &str {
        assert!(self.result.status.success(), "{}", self.why);
        let ir = self.ir.as_deref().expect("accepted unit has LLVM output");
        assert_eq!(
            ir.lines().filter(|line| line.contains("call ") && line.contains("@bq_width(")).count(),
            2,
            "{}\naccepted unit must retain both width calls",
            self.why
        );
        ir
    }

    fn refused(&self, diagnostic: &str) {
        assert_eq!(self.result.status.code(), Some(2), "{}", self.why);
        assert!(String::from_utf8_lossy(&self.result.stderr).contains(diagnostic), "{}", self.why);
        assert!(self.ir.is_none(), "{}\nrefused unit left output", self.why);
    }
}

#[test]
fn codegen_families_forward_closed_options() {
    let fixture = Fixture::new("codegen");
    let (clean, claim) = fixture.units();
    let families: &[&[&str]] = &[
        &["-Oz", "-fno-discard-value-names", "-fno-vectorize", "-fno-slp-vectorize"],
        &["-O0", "-Xclang", "-disable-O0-optnone"],
        &[X86_64, "-O2", "-march=x86-64-v2", "-mtune=generic", "-mno-red-zone"],
        &["--target=aarch64-unknown-linux-gnu", "-O2", "-mcpu=cortex-a53", "-mbranch-protection=standard"],
        &["-O2", "-ffp-model=strict", "-ffp-contract=off", "-fdenormal-fp-math=ieee"],
        &["-O2", "-ffreestanding", "-fno-builtin-memcpy", "-fexceptions", "-funwind-tables"],
        &["-O2", "-funsigned-char"],
        &["-O2", "-fPIC", "-fvisibility=hidden", "-fno-plt", "-ffunction-sections"],
        &[X86_64, "-O2", "-fstack-protector-strong", "-fno-omit-frame-pointer", "-pg"],
        &[X86_64, "-O2", "-fsanitize=kcfi"],
        &["-O2", "-g", "-gdwarf-4"],
    ];
    for flags in families {
        let good = fixture.run(&clean, flags, &[]);
        good.baseline_options(flags);
        good.accepted();
        let bad = fixture.run(&claim, flags, &[]);
        bad.baseline_options(flags);
        bad.same_baseline(&good);
        bad.refused(CALL_REFUSAL);
    }

    let i386 = "--target=i386-unknown-linux-gnu";
    let good = fixture.run(&clean, &["-target", "i386-unknown-linux-gnu", "-O2"], &[]);
    good.baseline_options(&[i386, "-O2"]);
    good.accepted();
    let bad = fixture.run(&claim, &[i386, "-O2"], &[]);
    bad.baseline_options(&[i386, "-O2"]);
    bad.same_baseline(&good);
    bad.refused(CALL_REFUSAL);

    for option in ["-freg-struct-return", "-mregparm=2"] {
        let abi = fixture.run(&clean, &[i386, "-O2", option], &[]);
        abi.same_baseline(&good);
        abi.baseline_options(&[i386, "-O2"]);
        abi.refused("the declaration of the primitive @bq_alloc is");
    }

    let ignorelist = fixture.file("sanitizer.txt", "fun:main\n");
    let option = format!("-fsanitize-ignorelist={}", text(&ignorelist));
    let kcfi = &[X86_64, "-O2", "-fsanitize=kcfi"];
    let good = fixture.run(&clean, kcfi, &[]);
    good.accepted();
    let bad = fixture.run(&claim, &[X86_64, "-O2", "-fsanitize=kcfi", &option], &[]);
    bad.same_baseline(&good);
    bad.baseline_options(kcfi);
    bad.refused(CALL_REFUSAL);
}

#[test]
fn unit_options_and_response_files_leave_the_baseline_unchanged() {
    let fixture = Fixture::new("options");
    let (clean, claim) = fixture.units();
    let control = fixture.run(&clean, O2, &[]);
    control.accepted();

    // The separate include path is spelled like an allowed optimization option.
    let extra =
        ["-O2", "-I", "-Oz", "-x", "c", "-std=c11", "-Werror", "-fshort-enums", "-mllvm", "-inline-threshold=0"];
    let conforming = fixture.run(&clean, &extra, &[]);
    conforming.baseline_options(O2);
    conforming.same_baseline(&control);
    conforming.accepted();
    let bad = fixture.run(&claim, &extra, &[]);
    bad.baseline_options(O2);
    bad.same_baseline(&control);
    bad.refused(CALL_REFUSAL);

    let define = fixture.file("define.c", &format!("#ifdef CLAIM_WIDTH\n{CLAIM}#endif\n{WIDTHS}"));
    let undefine = fixture.file("undefine.c", &format!("#ifndef KEEP_SAFE\n{CLAIM}#endif\n{WIDTHS}"));
    let response = fixture.file("claim.rsp", "-DCLAIM_WIDTH\n");
    let include = fixture.file("claim.h", CLAIM);
    let at = format!("@{}", text(&response));
    for (source, flags) in [
        (&define, vec!["-O2", "-D", "CLAIM_WIDTH"]),
        (&undefine, vec!["-O2", "-DKEEP_SAFE", "-U", "KEEP_SAFE"]),
        (&clean, vec!["-O2", "-include", text(&include)]),
        (&define, vec!["-O2", &at]),
    ] {
        let bad = fixture.run(source, &flags, &[]);
        bad.baseline_options(O2);
        bad.same_baseline(&control);
        bad.refused(CALL_REFUSAL);
    }
}

#[test]
fn explicit_and_default_configs_can_claim_only_in_the_unit() {
    let fixture = Fixture::new("config");
    let (clean, _) = fixture.units();
    let control = fixture.run(&clean, &["-O0"], &[]);
    control.accepted();

    // The separate value is also a valid optimization flag. It must stay with --config.
    let config = "-DCLAIM_WIDTH\n";
    fixture.file("-Oz", config);
    // Search both the execution directory and this isolated default config directory.
    let default = fixture.file("config/clang.cfg", config);
    let default_dir = format!("--config-user-dir={}", text(default.parent().expect("config directory")));
    let source = fixture.file("configured.c", &format!("#ifdef CLAIM_WIDTH\n{CLAIM}#endif\n{WIDTHS}"));
    let config_dir = format!("--config-user-dir={}", text(&fixture.dir));
    for flags in [vec!["-O0", &config_dir, "--config", "-Oz"], vec!["-O0", "--config=./-Oz"], vec!["-O0", &default_dir]]
    {
        let bad = fixture.run(&source, &flags, &[]);
        bad.baseline_options(&["-O0"]);
        bad.same_baseline(&control);
        bad.refused(CALL_REFUSAL);
    }
}

#[test]
fn quoted_bq_header_beside_source_can_claim_but_i_header_cannot() {
    let fixture = Fixture::new("shadow");
    fixture.file("local/bq.h", CLAIM);
    let searched = fixture.file("search/bq.h", CLAIM);
    let flags = ["-O2", "-I", text(searched.parent().expect("search directory"))];
    let plain = fixture.file("plain.c", &format!("#include \"bq.h\"\n{WIDTHS}"));
    let shadowed = fixture.file("local/unit.c", &format!("#include \"bq.h\"\n{WIDTHS}"));
    let control = fixture.run(&plain, O2, &[]);
    control.accepted();
    let good = fixture.run(&plain, &flags, &[]);
    good.baseline_options(O2);
    good.same_baseline(&control);
    good.accepted();
    let bad = fixture.run(&shadowed, &flags, &[]);
    bad.baseline_options(O2);
    bad.same_baseline(&good);
    bad.refused(CALL_REFUSAL);
}

#[test]
fn include_search_environment_changes_the_unit_only() {
    let fixture = Fixture::new("search_env");
    let header = fixture.file("headers/bennett_hermetic_claim.h", CLAIM);
    let includes = text(header.parent().expect("include directory"));
    let source = fixture.file(
        "unit.c",
        &format!(
            "#if __has_include(<bennett_hermetic_claim.h>)\n#include <bennett_hermetic_claim.h>\n#endif\n{WIDTHS}"
        ),
    );
    let control = fixture.run(&source, O2, &[]);
    control.accepted();
    for name in ["CPATH", "C_INCLUDE_PATH"] {
        let bad = fixture.run(&source, O2, &[(name, includes)]);
        bad.baseline_options(O2);
        bad.same_baseline(&control);
        bad.refused(CALL_REFUSAL);
    }
}

#[test]
fn the_same_unit_uses_identical_baseline_bytes_in_two_environments() {
    let fixture = Fixture::new("repeated");
    let source = fixture.file("timestamp.c", &format!("const char stamp[] = __DATE__ \" \" __TIME__;\n{WIDTHS}"));
    let claim_header = fixture.file("claim.h", CLAIM);
    let config = fixture.file("config/clang.cfg", "-Wno-unused-variable\n");
    let config_dir = text(config.parent().expect("config directory"));
    let rewrite = format!("#+-include +{}", text(&claim_header));
    let tmp = fixture.dir.join("second tmp");
    fs::create_dir_all(&tmp).expect("create second temporary directory");
    let path = env::join_paths([&tmp].into_iter().cloned().chain(env::split_paths(&fixture.path))).expect("PATH");
    let flags = ["-O2", "-g"];
    let first = fixture.run(&source, &flags, &[("SOURCE_DATE_EPOCH", "946684800"), ("LC_ALL", "C")]);
    let noisy = [
        ("SOURCE_DATE_EPOCH", "978307200"),
        ("TMPDIR", text(&tmp)),
        ("PATH", path.to_str().expect("UTF-8 PATH")),
        ("LANG", "C.UTF-8"),
        ("LC_ALL", "C.UTF-8"),
        ("LC_CTYPE", "C.UTF-8"),
        ("TZ", "UTC"),
        ("CCC_OVERRIDE_OPTIONS", &rewrite),
        ("CL", "-include claim.h"),
        ("_CL_", "-include claim.h"),
        ("CLANG_CONFIG_FILE", text(&config)),
        ("CLANG_CONFIG_FILE_USER_DIR", config_dir),
        ("CLANG_CONFIG_FILE_SYSTEM_DIR", config_dir),
    ];
    let second = fixture.run(&source, &flags, &noisy);
    first.baseline_options(&flags);
    second.baseline_options(&flags);
    assert!(first.accepted().contains("Jan  1 2000 00:00:00"), "{}", first.why);
    assert!(second.accepted().contains("Jan  1 2001 00:00:00"), "{}", second.why);
    second.same_baseline(&first);

    let bad = fixture.run(&source, &["-O2", "-g", "-include", text(&claim_header)], &noisy);
    bad.baseline_options(&flags);
    bad.same_baseline(&first);
    bad.refused(CALL_REFUSAL);
}

#[test]
#[ignore = "heavy: sweep optimization levels, targets, and host macro settings"]
fn target_and_optimization_baselines_are_reproducible() {
    let fixture = Fixture::new("target_sweep");
    let (clean, claim) = fixture.units();
    for triple in [
        "i386-unknown-linux-gnu",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "riscv64-unknown-linux-gnu",
        "sparc64-unknown-linux-gnu",
    ] {
        let target = format!("--target={triple}");
        for level in ["-O0", "-O1", "-O2", "-O3", "-Os", "-Oz"] {
            let flags = [target.as_str(), level];
            let good = fixture.run(&clean, &flags, &[]);
            good.baseline_options(&flags);
            good.accepted();
            let bad = fixture.run(&claim, &flags, &[("SOURCE_DATE_EPOCH", "0"), ("LANG", "C.UTF-8")]);
            bad.baseline_options(&flags);
            bad.same_baseline(&good);
            bad.refused(CALL_REFUSAL);
        }
    }
}
