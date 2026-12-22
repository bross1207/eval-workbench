//! A person's verdicts on eval outputs, kept beside the runs.
//!
//! One append-only file per solution: `<runs folder>/labels/<solution>.jsonl`.
//! The format is in LABELS.md. A label is tied to the exact output it was
//! given for, so it carries over to any later run that produces the same
//! output and does not silently apply to a different one.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
    /// Looked at it and could not decide. Counts as reviewed, not as either grade.
    Unsure,
    /// Withdraws an earlier label.
    None,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
            Verdict::Unsure => "unsure",
            Verdict::None => "none",
        }
    }

    /// Some(true) for pass, Some(false) for fail, None when it is not a grade.
    pub fn grade(self) -> Option<bool> {
        match self {
            Verdict::Pass => Some(true),
            Verdict::Fail => Some(false),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub v: u32,
    /// When the verdict was given, RFC 3339 UTC.
    pub ts: String,
    pub solution: String,
    /// The eval set it was graded in. Informational.
    #[serde(default)]
    pub dataset: String,
    pub case: String,
    /// `output_hash` of the output that was graded.
    pub output_hash: String,
    /// The run it was graded in. Informational.
    #[serde(default)]
    pub run: String,
    pub verdict: Verdict,
    /// A short name for what was wrong or right. Reused, so labels group.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Identifies an output: 16 hex digits of 64-bit FNV-1a over the output's
/// text. The text of a JSON string is the string itself; of anything else,
/// its JSON with object keys sorted and no extra spaces.
pub fn output_hash(output: &Value) -> String {
    let text = match output {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(), // serde_json keeps object keys sorted
    };
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// The current time as RFC 3339 UTC with seconds, without a date library.
pub fn now() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    timestamp(seconds)
}

/// Seconds since 1970 as "2026-12-22T17:05:13Z" (civil-from-days, Howard Hinnant's algorithm).
pub fn timestamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

fn file_name(solution: &str) -> String {
    let safe: String = solution.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
    format!("{}.jsonl", if safe.is_empty() { "unnamed" } else { &safe })
}

/// Every label for the solutions seen so far, read once and kept up to date as labels are added.
pub struct LabelStore {
    folder: PathBuf,
    /// (solution, case, output_hash) -> the latest label for exactly that output.
    exact: HashMap<(String, String, String), Label>,
    /// Every line read, in file order, for history and reasons.
    all: Vec<Label>,
    /// The last write that failed, if any, so the UI can say so.
    pub write_error: Option<String>,
}

impl LabelStore {
    /// `runs_folder` is the Runboard runs folder; labels live in `labels/` inside it.
    pub fn open(runs_folder: &Path) -> LabelStore {
        let folder = runs_folder.join("labels");
        let mut store = LabelStore { folder: folder.clone(), exact: HashMap::new(), all: Vec::new(), write_error: None };
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
            .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect())
            .unwrap_or_default();
        files.sort();
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            for line in text.lines() {
                // A line that is not a label is skipped, never an error.
                if let Ok(label) = serde_json::from_str::<Label>(line) {
                    store.remember(label);
                }
            }
        }
        store
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn remember(&mut self, label: Label) {
        let key = (label.solution.clone(), label.case.clone(), label.output_hash.clone());
        if label.verdict == Verdict::None {
            self.exact.remove(&key);
        } else {
            self.exact.insert(key, label.clone());
        }
        self.all.push(label);
    }

    /// The label for exactly this output of this case, if it has one.
    pub fn get(&self, solution: &str, case: &str, output: &Value) -> Option<&Label> {
        self.exact.get(&(solution.to_string(), case.to_string(), output_hash(output)))
    }

    /// The most recent standing label this case got for a different output:
    /// what you thought of an earlier answer.
    pub fn earlier(&self, solution: &str, case: &str, output: &Value) -> Option<&Label> {
        let hash = output_hash(output);
        self.exact
            .values()
            .filter(|l| l.solution == solution && l.case == case && l.output_hash != hash)
            .max_by(|a, b| a.ts.cmp(&b.ts))
    }

    /// Records a verdict: appends one line to the solution's file. On a
    /// write failure the label still applies for this session and
    /// `write_error` says what went wrong.
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, solution: &str, dataset: &str, case: &str, run: &str, output: &Value, verdict: Verdict, reason: &str, note: &str) {
        let label = Label {
            v: 1,
            ts: now(),
            solution: solution.to_string(),
            dataset: dataset.to_string(),
            case: case.to_string(),
            output_hash: output_hash(output),
            run: run.to_string(),
            verdict,
            reason: reason.trim().chars().take(80).collect(),
            note: note.trim().to_string(),
        };
        self.write_error = self.append(&label).err();
        self.remember(label);
    }

    fn append(&self, label: &Label) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder).map_err(|e| format!("{}: {e}", self.folder.display()))?;
        let path = self.folder.join(file_name(&label.solution));
        let mut line = serde_json::to_string(label).map_err(|e| e.to_string())?;
        line.push('\n');
        // One write call per line, in append mode, as Runboard's own files are written.
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(line.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Reasons already used for a solution's labels with this verdict, most used first.
    pub fn reasons(&self, solution: &str, verdict: Verdict) -> Vec<String> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for label in self.exact.values().filter(|l| l.solution == solution && l.verdict == verdict && !l.reason.is_empty()) {
            *counts.entry(label.reason.as_str()).or_insert(0) += 1;
        }
        let mut out: Vec<(&str, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        out.into_iter().map(|(reason, _)| reason.to_string()).collect()
    }

    /// How many outputs currently carry a label, across all solutions.
    pub fn len(&self) -> usize {
        self.exact.len()
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("ew-labels-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn hash_is_stable_and_follows_the_text() {
        // FNV-1a 64 of "a" is af63dc4c8601ec8c: the published test vector.
        assert_eq!(output_hash(&json!("a")), "af63dc4c8601ec8c");
        assert_eq!(output_hash(&Value::Null), "cbf29ce484222325");
        assert_eq!(output_hash(&json!({"b": 1, "a": [true]})), output_hash(&json!({"a": [true], "b": 1})));
        assert_ne!(output_hash(&json!("450 N·m")), output_hash(&json!("465 N·m")));
    }

    #[test]
    fn timestamps_are_right_on_known_dates() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(timestamp(1_797_959_113), "2026-12-22T17:05:13Z");
    }

    #[test]
    fn a_label_sticks_to_the_output_it_was_given_for() {
        let runs = folder("stick");
        let mut store = LabelStore::open(&runs);
        let (first, second) = (json!("465 N·m [1]"), json!("450 N·m [1]"));
        store.set("docs", "golden", "torque", "run-1", &first, Verdict::Fail, "  wrong value ", "Quoted the withdrawn bulletin.");
        assert!(store.write_error.is_none(), "{:?}", store.write_error);

        assert_eq!(store.get("docs", "torque", &first).map(|l| (l.verdict, l.reason.as_str())), Some((Verdict::Fail, "wrong value")));
        assert!(store.get("docs", "torque", &second).is_none(), "a new answer is not graded yet");
        assert_eq!(store.earlier("docs", "torque", &second).map(|l| l.verdict), Some(Verdict::Fail));
        assert!(store.earlier("docs", "torque", &first).is_none());
        assert!(store.get("other", "torque", &first).is_none());

        // It is on disk, and a fresh reader sees the same thing.
        let reopened = LabelStore::open(&runs);
        assert_eq!(reopened.len(), 1);
        assert_eq!(reopened.get("docs", "torque", &first), store.get("docs", "torque", &first));
        let _ = std::fs::remove_dir_all(runs);
    }

    #[test]
    fn the_last_line_wins_and_none_withdraws() {
        let runs = folder("last");
        let mut store = LabelStore::open(&runs);
        let output = json!({"answer": "yes"});
        store.set("docs", "golden", "c", "r", &output, Verdict::Fail, "", "");
        store.set("docs", "golden", "c", "r", &output, Verdict::Pass, "", "");
        assert_eq!(store.get("docs", "c", &output).map(|l| l.verdict), Some(Verdict::Pass));
        store.set("docs", "golden", "c", "r", &output, Verdict::None, "", "");
        assert!(store.get("docs", "c", &output).is_none());
        let reopened = LabelStore::open(&runs);
        assert!(reopened.is_empty());
        let text = std::fs::read_to_string(runs.join("labels").join("docs.jsonl")).unwrap();
        assert_eq!(text.lines().count(), 3, "nothing is rewritten, only appended");
        let _ = std::fs::remove_dir_all(runs);
    }

    #[test]
    fn reasons_come_back_most_used_first_and_bad_lines_are_skipped() {
        let runs = folder("reasons");
        std::fs::create_dir_all(runs.join("labels")).unwrap();
        std::fs::write(runs.join("labels").join("docs.jsonl"), "garbage\n{\"v\":1}\n").unwrap();
        let mut store = LabelStore::open(&runs);
        assert!(store.is_empty());
        for (case, reason) in [("a", "wrong value"), ("b", "invented step"), ("c", "wrong value")] {
            store.set("docs", "golden", case, "r", &json!(case), Verdict::Fail, reason, "");
        }
        store.set("docs", "golden", "d", "r", &json!("d"), Verdict::Pass, "clear and cited", "");
        assert_eq!(store.reasons("docs", Verdict::Fail), vec!["wrong value", "invented step"]);
        assert_eq!(store.reasons("docs", Verdict::Pass), vec!["clear and cited"]);
        assert!(store.reasons("other", Verdict::Fail).is_empty());
        let _ = std::fs::remove_dir_all(runs);
    }

    #[test]
    fn an_unwritable_folder_is_reported_and_the_label_still_applies() {
        let blocker = folder("blocked");
        std::fs::write(&blocker, "a file where the runs folder should be").unwrap();
        let mut store = LabelStore::open(&blocker);
        store.set("docs", "golden", "c", "r", &json!("x"), Verdict::Pass, "", "");
        assert!(store.write_error.is_some());
        assert_eq!(store.get("docs", "c", &json!("x")).map(|l| l.verdict), Some(Verdict::Pass));
        let _ = std::fs::remove_file(blocker);
    }
}
