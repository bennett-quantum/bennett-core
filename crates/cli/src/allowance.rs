//! The memory the simulation behind `--device qasm` and `--device count --count-outcomes simulated` may
//! use for its basis configurations when no `--memory-allowance` or `--max-configurations` is given: the
//! least of what the system states for this process. Each source is read where the system has it (Linux's
//! `/proc` and the cgroup v2 file system) and left out where it does not; with none, the simulation has no
//! limit of its own, as `--device simulator` has none.

use std::fs;
use std::path::Path;

/// The least of the process's address-space limit, the memory limits of its control group and of every
/// group above it, and the host's memory.
pub(crate) fn host_allowance() -> Option<u64> {
    let limits = fs::read_to_string("/proc/self/limits").ok();
    let cgroup = fs::read_to_string("/proc/self/cgroup").ok();
    let meminfo = fs::read_to_string("/proc/meminfo").ok();
    let groups = cgroup.as_deref().and_then(group_path).map(|path| group_limits(Path::new("/sys/fs/cgroup"), &path));
    [limits.as_deref().and_then(address_space), groups.flatten(), meminfo.as_deref().and_then(memory_total)]
        .into_iter()
        .flatten()
        .min()
}

/// The soft address-space limit in `/proc/self/limits` (proc(5), "Max address space", in bytes), if one is
/// set.
fn address_space(limits: &str) -> Option<u64> {
    let row = limits.lines().find_map(|line| line.strip_prefix("Max address space"))?;
    row.split_whitespace().next()?.parse().ok()
}

/// The path of the process's cgroup v2 group in `/proc/self/cgroup` (cgroups(7): the line `0::PATH`).
fn group_path(cgroup: &str) -> Option<String> {
    cgroup.lines().find_map(|line| line.strip_prefix("0::")).map(str::to_owned)
}

/// The least `memory.max` (cgroups(7), the memory controller: bytes, or `max` for none) of the group at
/// `path` under `root` and of every group above it.
fn group_limits(root: &Path, path: &str) -> Option<u64> {
    let mut directory = root.to_path_buf();
    let mut least = memory_max(&directory);
    for part in path.split('/').filter(|part| !part.is_empty()) {
        directory.push(part);
        least = least.into_iter().chain(memory_max(&directory)).min();
    }
    least
}

fn memory_max(directory: &Path) -> Option<u64> {
    fs::read_to_string(directory.join("memory.max")).ok()?.trim().parse().ok()
}

/// The host's memory in `/proc/meminfo` (proc(5), `MemTotal`, in kibibytes, which the file writes `kB`).
fn memory_total(meminfo: &str) -> Option<u64> {
    let row = meminfo.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
    let mut fields = row.split_whitespace();
    let kibibytes: u64 = fields.next()?.parse().ok()?;
    (fields.next() == Some("kB")).then(|| kibibytes.checked_mul(KIBIBYTE)).flatten()
}

/// The bytes of a kibibyte, the unit `/proc/meminfo` writes `kB` (proc(5)).
const KIBIBYTE: u64 = 1 << 10;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_space_limit_is_read_when_set() {
        let unset = "Limit                     Soft Limit           Hard Limit           Units     \n\
                     Max stack size            8388608              unlimited            bytes     \n\
                     Max address space         unlimited            unlimited            bytes     \n";
        assert_eq!(address_space(unset), None);
        let set = unset.replace("Max address space         unlimited", "Max address space         201326592");
        assert_eq!(address_space(&set), Some(201_326_592));
    }

    #[test]
    fn the_group_path_is_the_cgroup_v2_line() {
        assert_eq!(group_path("0::/user.slice/run.scope\n").as_deref(), Some("/user.slice/run.scope"));
        assert_eq!(group_path("12:memory:/old\n"), None);
    }

    #[test]
    fn the_least_memory_max_of_a_group_and_its_parents_is_taken() {
        let root = tempfile::tempdir().expect("a directory");
        let leaf = root.path().join("a/b");
        fs::create_dir_all(&leaf).expect("groups");
        fs::write(root.path().join("a/memory.max"), "4096\n").expect("parent");
        fs::write(leaf.join("memory.max"), "max\n").expect("leaf");
        assert_eq!(group_limits(root.path(), "/a/b"), Some(4096));
        fs::write(leaf.join("memory.max"), "1024\n").expect("leaf");
        assert_eq!(group_limits(root.path(), "/a/b"), Some(1024));
        assert_eq!(group_limits(root.path(), "/"), None);
    }

    #[test]
    fn the_host_memory_is_read_in_kibibytes() {
        assert_eq!(memory_total("MemTotal:       31989944 kB\nMemFree: 1 kB\n"), Some(31_989_944 * 1024));
        assert_eq!(memory_total("MemTotal:       31989944 MB\n"), None);
    }
}
