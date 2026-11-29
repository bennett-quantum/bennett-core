//! Run a test body under an address-space limit, in a child process of the test binary started by `prlimit`
//! unless the run is already under it.

use std::process::Command;

/// Byte length of the two block-apply images that test for eager expansion.
pub(crate) const WIDE_IMAGE_BYTES: u64 = 512 * 1024;

/// The bytes of just one wire number per input bit of the wide block. A child has its own
/// mappings too, so it cannot build even this table. A table of symbolic bits for the full image
/// or a hash set of the widest register's qubits would need still more.
pub(crate) const ADDRESS_SPACE: u64 = WIDE_IMAGE_BYTES * u8::BITS as u64 * size_of::<bennett_exec::Wire>() as u64;

/// The variable by which a parent names itself to the child it starts under the limit.
pub(crate) const PARENT: &str = "BENNETT_LIMIT_PARENT";

/// This process's soft address-space limit in bytes, `None` if unlimited, as the kernel reports it in
/// `/proc/self/limits`.
pub(crate) fn address_space_limit() -> Option<u64> {
    let limits = std::fs::read_to_string("/proc/self/limits").expect("the kernel's /proc/self/limits");
    let row = "Max address space";
    let line = limits.lines().find(|line| line.starts_with(row)).expect("an address-space row");
    match line[row.len()..].split_whitespace().next().expect("a soft limit") {
        "unlimited" => None,
        bytes => Some(bytes.parse().expect("a byte count")),
    }
}

/// Runs `body` under the address-space limit: here if this process is already under it, otherwise in a
/// child process of this binary started by `prlimit`. Nothing inherited from the environment lifts the
/// limit. Fails by name when `prlimit` cannot be started, rather than running without the limit, and when
/// the child it started is not under the limit.
pub(crate) fn under_address_limit(test: &str, body: fn()) {
    if address_space_limit().is_some_and(|limit| limit <= ADDRESS_SPACE) {
        return body();
    }
    let started_by_a_parent =
        std::env::var(PARENT).is_ok_and(|parent| parent == std::os::unix::process::parent_id().to_string());
    assert!(!started_by_a_parent, "{test}: prlimit started this child without the limit of {ADDRESS_SPACE} bytes");
    let exe = std::env::current_exe().expect("the test binary");
    let output = Command::new("prlimit")
        .args([format!("--as={ADDRESS_SPACE}"), "--core=0".into(), "--".into()])
        .arg(exe)
        .args(["--exact", test, "--test-threads", "1"])
        .env(PARENT, std::process::id().to_string())
        .output()
        .unwrap_or_else(|error| panic!("{test} needs prlimit (util-linux) for its memory limit: {error}"));
    assert!(
        output.status.success(),
        "{test} under {ADDRESS_SPACE} bytes: {:?}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
