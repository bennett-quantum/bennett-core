//! The `reduce` command: shrink a failing program line by line while the same circuit still fails.
//!
//! Every candidate is loaded before it is tried, so the validator decides which shorter texts are programs.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use bennett_emit::ApplyMode;
use bennett_ir::ValidModule;

use crate::check::{Status, budgets, check};

/// Shrink a program one of whose circuits is wrong, or worse than the build `against` makes, and print it.
pub fn reduce(text: &str, number: u64, against: Option<&Path>) -> Result<bool, String> {
    let module = bennett_ir::load(text).map_err(|error| error.to_string())?;
    for budget in budgets(&module, number)? {
        for row in check(&module, budget)?.rows {
            let mut keep = |module: &ValidModule| bad(module, budget, row.mode, against);
            if keep(&module) {
                print!("; budget {budget}, mode {:?}\n{}", row.mode, shrink(text, &mut keep));
                return Ok(true);
            }
        }
    }
    Err("no circuit of this program is wrong or worse than the other build's".to_owned())
}

/// Whether the circuit is wrong; with another build, whether it has more Toffolis than that build's or is refused
/// only here.
fn bad(module: &ValidModule, budget: u64, mode: ApplyMode, against: Option<&Path>) -> bool {
    let Ok(checked) = check(module, budget) else { return false };
    let Some(row) = checked.rows.into_iter().find(|row| row.mode == mode) else { return false };
    let Some(other) = against else { return matches!(row.status, Status::Wrong(..) | Status::Panicked(_)) };
    let Some(before) = other_toffolis(other, module, budget, mode) else { return false };
    match row.status {
        Status::Right(counts, _) => counts.gates[2] > before,
        Status::Refused(_) => true,
        Status::Wrong(..) | Status::Panicked(_) => false,
    }
}

/// The Toffolis of the other build's circuit, if it makes a right one.
fn other_toffolis(tool: &Path, module: &ValidModule, budget: u64, mode: ApplyMode) -> Option<u64> {
    let mut child = Command::new(tool)
        .args(["check", "-", "--budget", &budget.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(bennett_ir::write(module).as_bytes()).ok()?;
    let out = String::from_utf8(child.wait_with_output().ok()?.stdout).ok()?;
    let line = out.lines().find_map(|line| line.strip_prefix(&format!("{budget}.{mode:?}\tok\t")))?;
    line.split('\t').nth(2)?.parse().ok()
}

/// A shorter text for which `keep` still holds. `text` itself must satisfy it.
pub fn shrink(text: &str, keep: &mut dyn FnMut(&ValidModule) -> bool) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut holds = |lines: &[String]| {
        let text = lines.join("\n") + "\n";
        bennett_ir::load(&text).is_ok_and(|module| keep(&module))
    };
    loop {
        let before = lines.clone();
        // Drop runs of lines, long ones first.
        let mut run = lines.len() / 2;
        while run > 0 {
            let mut at = 0;
            while at + run <= lines.len() {
                let mut fewer = lines.clone();
                fewer.drain(at..at + run);
                if holds(&fewer) { lines = fewer } else { at += run }
            }
            run /= 2;
        }
        for at in 0..lines.len() {
            for simpler in simpler(&lines[at]) {
                if simpler == lines[at] {
                    continue;
                }
                let old = std::mem::replace(&mut lines[at], simpler);
                if holds(&lines) {
                    break;
                }
                lines[at] = old;
            }
        }
        lines = renamed(lines, &mut holds);
        if lines == before {
            return lines.join("\n") + "\n";
        }
    }
}

/// Replacements for one line, simplest first.
fn simpler(line: &str) -> Vec<String> {
    let code = line.trim();
    let mut all = Vec::new();
    if let Some(rest) = code.strip_prefix("br %")
        && let Some((_, targets)) = rest.split_once(", ")
        && let Some((yes, no)) = split_targets(targets)
    {
        all.extend([format!("    br {yes}"), format!("    br {no}")]);
    }
    if let Some((name, right)) = code.split_once(" = ")
        && name.starts_with('%')
        && let Some(width) = right.split(' ').find(|word| word.starts_with('i') && word[1..].parse::<u32>().is_ok())
        && !["load", "call_indirect"].iter().any(|operation| right.starts_with(operation) && right.len() < 8)
    {
        let result = match right.split(' ').next() {
            Some("icmp") => "i1",
            Some("zext" | "sext" | "trunc") => right.rsplit(' ').next().unwrap_or(width),
            _ => width,
        };
        if !right.starts_with("or ") {
            all.extend([0, 1].map(|value| format!("    {name} = or {result} {value}, 0")));
        }
    }
    // One operand at a time becomes a literal.
    for (at, _) in line.match_indices('%') {
        let end = line[at + 1..].find([' ', ',', ')', '(', '[', ']']).map_or(line.len(), |end| at + 1 + end);
        all.extend(["0", "1"].map(|literal| format!("{}{literal}{}", &line[..at], &line[end..])));
    }
    all
}

/// `yes(..), no(..)` at the comma between the targets.
fn split_targets(targets: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (at, letter) in targets.char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => return Some((&targets[..at], targets[at + 1..].trim())),
            _ => {}
        }
    }
    None
}

/// Replace uses of a cast or copy by an earlier value where the program still fails.
fn renamed(lines: Vec<String>, holds: &mut dyn FnMut(&[String]) -> bool) -> Vec<String> {
    for at in 0..lines.len() {
        let line = lines[at].trim().to_owned();
        let Some((name, right)) = line.split_once(" = ") else { continue };
        let Some(source) = right.split([' ', ',']).find(|word| word.starts_with('%')) else { continue };
        let fewer: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != at)
            .map(|(_, line)| {
                let mut out = String::new();
                let mut rest = line.as_str();
                while let Some(found) = rest.find(name) {
                    let end = found + name.len();
                    let whole = !rest[end..].starts_with(|next: char| next.is_ascii_alphanumeric());
                    out += &rest[..found];
                    out += if whole { source } else { name };
                    rest = &rest[end..];
                }
                out + rest
            })
            .collect();
        if holds(&fewer) {
            return fewer;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use bennett_ir::ValidModule;

    use super::shrink;

    #[test]
    fn shrinking_keeps_what_was_asked_and_little_else() {
        let program = "memory 64\nfunc @g(i8 %a) -> i8 {\nentry:\n    %b = add i8 %a, 1\n    ret %b\n}\n\
                       func @main(i8 %x) -> i8 {\nentry:\n    %y = call @g(%x)\n    %z = mul i8 %y, %x\n    \
                       %c = icmp eq i8 %z, 3\n    br %c, one, two\none:\n    ret %z\ntwo:\n    ret %y\n}\n";
        let multiplies = |text: &str| text.contains("= mul");
        let small = shrink(program, &mut |module: &ValidModule| multiplies(&bennett_ir::write(module)));
        assert!(multiplies(&small), "{small}");
        assert!(!small.contains("@g") && !small.contains("icmp") && !small.contains("two"), "{small}");
        assert!(bennett_ir::load(&small).is_ok());
    }
}
