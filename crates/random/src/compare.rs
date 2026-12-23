//! The `compare` command: the circuits two builds made for the same programs.

use std::collections::BTreeMap;
use std::path::Path;

/// Rows printed for each kind of change.
const SHOWN: usize = 10;

/// One circuit's line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    status: String,
    toffoli: u64,
    scratch: u64,
    text: String,
}

fn read(path: &Path) -> Result<(String, BTreeMap<String, Line>), String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn parse(text: &str) -> Result<(String, BTreeMap<String, Line>), String> {
    let (head, rows) = text.split_once('\n').ok_or("not a file of `bennett-random run`")?;
    if !head.starts_with("# bennett-random ") {
        return Err("not a file of `bennett-random run`".to_owned());
    }
    let (rows, end) = rows.trim_end().rsplit_once('\n').ok_or("no circuit in the file")?;
    if !end.starts_with("# end ") {
        return Err("the file is cut short".to_owned());
    }
    let head = format!("{head}\n{end}");
    let mut lines = BTreeMap::new();
    for row in rows.lines() {
        let fields: Vec<&str> = row.split('\t').collect();
        let [key, status, x, cnot, toffoli, scratch, last] = fields[..] else {
            return Err(format!("not a circuit's line: {row}"));
        };
        let number = |field: &str| field.parse::<u64>().map_err(|_| format!("not a count: {field}"));
        let line = Line {
            status: status.to_owned(),
            toffoli: number(toffoli)?,
            scratch: number(scratch)?,
            text: if status == "ok" {
                format!("X {x}, CNOT {cnot}, Toffoli {toffoli}, scratch {scratch}, {last}")
            } else {
                format!("{status}: {last}")
            },
        };
        lines.insert(key.to_owned(), line);
    }
    Ok((head, lines))
}

/// Compare two files. Gives whether every circuit the old build made is right in the new one.
pub fn compare(old: &Path, new: &Path) -> Result<bool, String> {
    let (old_head, old) = read(old)?;
    let (new_head, new) = read(new)?;
    if old_head != new_head {
        return Err(format!("the files describe different programs:\n{old_head}\n{new_head}"));
    }
    let (text, good) = report(&old, &new);
    print!("{text}");
    Ok(good)
}

const LOST: &str = "compiled before, refused now";
const FAILED: &str = "wrong or a panic now";
const DEARER: &str = "dearer in Toffolis";
const WIDER: &str = "same Toffolis, dearer in scratch";

fn kind(old: &Line, new: &Line) -> &'static str {
    match (old.status.as_str(), new.status.as_str()) {
        (_, "wrong" | "panic") => FAILED,
        ("ok", "refused") => LOST,
        ("refused", "ok") => "refused before, compiles now",
        ("ok", "ok") if new.toffoli > old.toffoli => DEARER,
        ("ok", "ok") if new.toffoli < old.toffoli && new.scratch > old.scratch => "fewer Toffolis, more scratch",
        ("ok", "ok") if new.toffoli < old.toffoli => "cheaper",
        ("ok", "ok") if new.scratch > old.scratch => WIDER,
        ("ok", "ok") if new.scratch < old.scratch => "same Toffolis, less scratch",
        ("ok", "ok") => "same",
        ("refused", _) => "refused by both",
        (..) => "wrong before",
    }
}

fn report(old: &BTreeMap<String, Line>, new: &BTreeMap<String, Line>) -> (String, bool) {
    let mut kinds: BTreeMap<&str, Vec<(&str, &Line, &Line)>> = BTreeMap::new();
    let mut missing = 0;
    let mut totals = [[0u64; 2]; 2];
    for (key, before) in old {
        let Some(after) = new.get(key) else {
            missing += 1;
            continue;
        };
        kinds.entry(kind(before, after)).or_default().push((key, before, after));
        if before.status == "ok" && after.status == "ok" {
            for (total, line) in totals.iter_mut().zip([before, after]) {
                total[0] += line.toffoli;
                total[1] += line.scratch;
            }
        }
    }
    let mut text = String::new();
    for (kind, rows) in &kinds {
        text += &format!("{:>8}  {kind}\n", rows.len());
    }
    let extra = new.keys().filter(|key| !old.contains_key(*key)).count();
    if missing + extra > 0 {
        text += &format!("{missing} rows only in the old file, {extra} only in the new: the step counts differ\n");
    }
    for (name, index) in [("Toffolis", 0), ("scratch", 1)] {
        let [before, after] = [totals[0][index], totals[1][index]];
        let change = 100.0 * (after as f64 - before as f64) / before.max(1) as f64;
        text += &format!("{name} of the circuits both make: {before} to {after} ({change:+.2}%)\n");
    }
    for kind in [FAILED, LOST, DEARER, WIDER] {
        let Some(rows) = kinds.get_mut(kind) else { continue };
        let growth = |old: u64, new: u64| (new + 1) as f64 / (old + 1) as f64;
        rows.sort_by(|a, b| {
            let worse = |(_, old, new): &(&str, &Line, &Line)| {
                (growth(old.toffoli, new.toffoli), growth(old.scratch, new.scratch))
            };
            worse(b).partial_cmp(&worse(a)).expect("finite")
        });
        text += &format!("\nworst of `{kind}` (seed.number.budget.mode):\n");
        for (key, before, after) in rows.iter().take(SHOWN) {
            text += &format!("  {key}\n    old  {}\n    new  {}\n", before.text, after.text);
        }
    }
    (text, !kinds.contains_key(LOST) && !kinds.contains_key(FAILED))
}

#[cfg(test)]
mod tests {
    use super::{parse, report};

    fn file(rows: &[(&str, u64, u64)]) -> String {
        let rows: String = rows
            .iter()
            .enumerate()
            .map(|(index, (status, toffoli, scratch))| {
                format!("1.{index}.9.Automatic\t{status}\t1\t2\t{toffoli}\t{scratch}\tdefinite control\n")
            })
            .collect();
        format!("# bennett-random seed 1 programs 0..9\n{rows}# end 00ff\n")
    }

    fn compared(old: &[(&str, u64, u64)], new: &[(&str, u64, u64)]) -> (String, bool) {
        let [old, new] = [old, new].map(|rows| parse(&file(rows)).expect("a file").1);
        report(&old, &new)
    }

    #[test]
    fn each_kind_of_change_is_counted() {
        let (text, good) = compared(
            &[("ok", 5, 5), ("ok", 5, 5), ("ok", 5, 5), ("ok", 5, 5), ("refused", 0, 0)],
            &[("ok", 5, 5), ("ok", 4, 5), ("ok", 9, 1), ("ok", 5, 6), ("ok", 7, 7)],
        );
        assert!(good, "{text}");
        for kind in ["same", "cheaper", "dearer in Toffolis", "same Toffolis, dearer in scratch"] {
            assert!(text.contains(&format!("       1  {kind}\n")), "{kind}\n{text}");
        }
        assert!(text.contains("       1  refused before, compiles now\n"), "{text}");
        assert!(text.contains("20 to 23 (+15.00%)"), "{text}");
        assert!(text.contains("  1.2.9.Automatic\n    old  X 1, CNOT 2, Toffoli 5"), "{text}");
    }

    #[test]
    fn a_circuit_lost_or_wrong_fails_the_comparison() {
        for status in ["refused", "wrong", "panic"] {
            let (text, good) = compared(&[("ok", 5, 5)], &[(status, 0, 0)]);
            assert!(!good, "{text}");
        }
        assert!(compared(&[("refused", 0, 0)], &[("refused", 0, 0)]).1);
    }

    #[test]
    fn a_file_cut_short_is_not_compared() {
        let whole = file(&[("ok", 5, 5), ("ok", 5, 5)]);
        let cut = &whole[..whole.find("# end").expect("an end")];
        assert!(parse(&whole).is_ok());
        assert!(parse(cut).is_err());
    }
}
