//! Test cases collected from real runs: the files Runboard's "Add to eval
//! set" writes to `<runs folder>/datasets/<name>.jsonl` (SPEC.md section 10).
//! Read-only here; Runboard is where they are added.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Collected {
    /// The case id: the id of the run it came from.
    pub id: String,
    pub added: String,
    pub solution: String,
    pub source_run: String,
    pub input: Value,
    /// What a right answer is, in words.
    pub expected: Value,
    /// Phrases a right answer has to contain.
    pub must_include: Vec<String>,
    /// What the run actually answered.
    pub output: Value,
    pub rating: String,
    pub reason: String,
    pub note: String,
    /// The eval set it was added to (the file's name). Filled in on reading.
    #[serde(skip)]
    pub set: String,
}

/// Every collected case, grouped by set name. The last line for an id wins.
pub fn read(runs_folder: &Path) -> BTreeMap<String, Vec<Collected>> {
    let mut sets = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(runs_folder.join("datasets")) else { return sets };
    for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")) {
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut cases: Vec<Collected> = Vec::new();
        for line in text.lines() {
            let Ok(mut case) = serde_json::from_str::<Collected>(line) else { continue };
            if case.id.is_empty() {
                continue;
            }
            case.set = name.clone();
            match cases.iter_mut().find(|c| c.id == case.id) {
                Some(existing) => *existing = case,
                None => cases.push(case),
            }
        }
        if !cases.is_empty() {
            sets.insert(name, cases);
        }
    }
    sets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sets_and_lets_the_last_line_for_an_id_win() {
        let runs = std::env::temp_dir().join(format!("ew-collected-test-{}", std::process::id()));
        std::fs::create_dir_all(runs.join("datasets")).unwrap();
        let lines = [
            r#"{"id":"run-1","added":"2026-12-21T09:13:05.000Z","solution":"docs","source_run":"run-1","input":"What torque?","expected":"460","must_include":[],"output":"465 [1]","rating":"bad","reason":"wrong value"}"#,
            "not json",
            r#"{"id":"run-2","solution":"docs","input":"How hot?","must_include":["90"],"output":"NOT_IN_DOCUMENTS"}"#,
            r#"{"id":"run-1","added":"2026-12-21T09:20:00.000Z","solution":"docs","source_run":"run-1","input":"What torque?","expected":"450 N·m, from SB-2025-03","must_include":["450"],"output":"465 [1]","rating":"bad","reason":"wrong value"}"#,
        ];
        std::fs::write(runs.join("datasets").join("docs-feedback.jsonl"), lines.join("\n")).unwrap();
        std::fs::write(runs.join("datasets").join("empty.jsonl"), "").unwrap();

        let sets = read(&runs);
        assert_eq!(sets.keys().collect::<Vec<_>>(), vec!["docs-feedback"]);
        let cases = &sets["docs-feedback"];
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].must_include, vec!["450"]);
        assert_eq!(cases[0].expected, "450 N·m, from SB-2025-03");
        assert_eq!((cases[1].set.as_str(), cases[1].rating.as_str()), ("docs-feedback", ""));
        assert!(read(&runs.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(runs);
    }
}
