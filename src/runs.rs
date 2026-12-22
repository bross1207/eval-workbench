//! Reads Runboard run files (`~/.runboard/runs/*.jsonl`, format in
//! `~/dev/runboard/SPEC.md`) and keeps what evals need: each run's
//! identity, its eval cases, and any rating a person gave it.
//!
//! Steps, logs and metrics are skipped without being parsed; they are most
//! of a file and none of what this app shows.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// One test case's result in one eval run (an `eval.case` event).
#[derive(Clone, Debug, Default)]
pub struct EvalCase {
    pub case: String,
    pub passed: bool,
    pub score: Option<f64>,
    pub input: Value,
    pub expected: Value,
    pub output: Value,
    /// Set when the case could not be run at all.
    pub error: Option<String>,
    pub tags: Vec<String>,
    /// Short names of what was wrong, for a failed case.
    pub failures: Vec<String>,
    pub metrics: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Run {
    pub id: String,
    pub solution: String,
    /// "agent" or "eval".
    pub run_type: String,
    pub title: String,
    pub attrs: Map<String, Value>,
    /// RFC 3339, UTC.
    pub started: String,
    pub status: Option<String>,
    pub outcome: Option<String>,
    pub outcome_level: Option<String>,
    /// In file order; if a case id repeats, the last result is kept.
    pub cases: Vec<EvalCase>,
    /// A person's verdict on the whole run: "good" or "bad".
    pub rating: Option<String>,
    pub reason: Option<String>,
}

impl Run {
    pub fn is_eval(&self) -> bool {
        self.run_type == "eval"
    }

    /// What this eval ran against. Runs are comparable when this matches.
    pub fn dataset(&self) -> String {
        match self.attrs.get("dataset").and_then(Value::as_str) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => self.title.clone(),
        }
    }

    pub fn attr(&self, key: &str) -> Option<String> {
        match self.attrs.get(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    pub fn passed(&self) -> usize {
        self.cases.iter().filter(|c| c.passed).count()
    }

    /// "2026-12-22 17:05": when it started, to the minute.
    pub fn when(&self) -> String {
        self.started.get(..16).unwrap_or(&self.started).replace('T', " ")
    }

    /// What the run reported about how it was run: every attribute except
    /// the ones that differ between any two runs of the same thing.
    ///
    /// None when the run did not report a commit (`git_sha`). Without one,
    /// two runs with the same model and settings may still be different
    /// code, so they cannot be called the same configuration.
    pub fn config(&self) -> Option<String> {
        const VOLATILE: [&str; 6] = ["pid", "host", "emitter", "cases", "rated_in_runboard", "dataset"];
        self.git_sha()?;
        let kept: BTreeMap<&String, &Value> = self.attrs.iter().filter(|(k, _)| !VOLATILE.contains(&k.as_str())).collect();
        serde_json::to_string(&kept).ok()
    }

    /// The commit the code was at, if the emitter reported one.
    pub fn git_sha(&self) -> Option<String> {
        self.attr("git_sha")
    }
}

/// A value as a person should read it: text as it is, anything else as indented JSON.
pub fn text_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        // An object reads best one field at a time, with text fields as
        // plain text (line breaks and all) instead of escaped JSON.
        Value::Object(fields) if !fields.is_empty() => fields
            .iter()
            .map(|(name, field)| {
                let body = match field {
                    Value::String(s) => s.clone(),
                    Value::Null => "(none)".to_string(),
                    other => serde_json::to_string_pretty(other).unwrap_or_default(),
                };
                format!("{name}:\n{body}")
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// The first line of a value, cut to `limit` characters, for a table cell.
pub fn one_line(value: &Value, limit: usize) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let line = text.lines().next().unwrap_or("");
    if line.chars().count() > limit { format!("{}…", line.chars().take(limit).collect::<String>()) } else { line.to_string() }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn kind_of(line: &str) -> Option<&str> {
    // Emitters write `"kind":"x"` or `"kind": "x"`. Finding it by hand lets
    // the large step lines be skipped without parsing them.
    let at = line.find("\"kind\"")? + 6;
    let rest = line[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    rest.split('"').next()
}

/// Reads one run file. Lines that are not valid events are skipped, as the
/// spec requires of readers. Returns None if the file holds no usable event.
pub fn read_run(path: &Path) -> Option<Run> {
    let file = std::fs::File::open(path).ok()?;
    let mut run = Run { id: path.file_stem()?.to_string_lossy().into_owned(), ..Run::default() };
    let mut any = false;
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { break };
        let Some(kind) = kind_of(&line) else { continue };
        if !matches!(kind, "run.start" | "run.end" | "eval.case" | "feedback") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
        let text = |key: &str| event[key].as_str().map(str::to_string);
        any = true;
        match kind {
            "run.start" => {
                run.solution = text("solution").unwrap_or_default();
                run.run_type = text("run_type").unwrap_or_else(|| "agent".into());
                run.title = text("title").unwrap_or_default();
                run.started = text("ts").unwrap_or_default();
                run.attrs = event["attrs"].as_object().cloned().unwrap_or_default();
            }
            "run.end" => {
                run.status = text("status");
                run.outcome = text("outcome");
                run.outcome_level = text("outcome_level");
            }
            "eval.case" => {
                let Some(case) = text("case") else { continue };
                let result = EvalCase {
                    case: case.clone(),
                    passed: event["passed"].as_bool().unwrap_or(false),
                    score: event["score"].as_f64(),
                    input: event["input"].clone(),
                    expected: event["expected"].clone(),
                    output: event["output"].clone(),
                    error: text("error"),
                    tags: strings(&event["tags"]),
                    failures: strings(&event["failures"]),
                    metrics: event["metrics"]
                        .as_object()
                        .map(|m| m.iter().filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n))).collect())
                        .unwrap_or_default(),
                };
                match run.cases.iter_mut().find(|c| c.case == case) {
                    Some(existing) => *existing = result,
                    None => run.cases.push(result),
                }
            }
            "feedback" => {
                // The last line with a rating wins; "none" withdraws it.
                if let Some(rating) = text("rating") {
                    if rating == "none" {
                        run.rating = None;
                        run.reason = None;
                    } else {
                        run.rating = Some(rating);
                        run.reason = text("reason");
                    }
                }
            }
            _ => {}
        }
    }
    if run.started.is_empty() {
        // No run.start: the spec says to show it with defaults. The id starts with its start time.
        run.started = run.id.clone();
    }
    any.then_some(run)
}

/// What a folder looked like when it was read, to notice changes cheaply.
pub type Signature = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;

pub fn signature(folder: &Path) -> Signature {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut out: Signature = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            Some((p, meta.len(), meta.modified().ok()))
        })
        .collect();
    out.sort();
    out
}

/// Every run in the folder, oldest first.
pub fn read_folder(folder: &Path) -> Vec<Run> {
    let mut runs: Vec<Run> = signature(folder).iter().filter_map(|(path, _, _)| read_run(path)).collect();
    runs.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.id.cmp(&b.id)));
    runs
}

/// The default runs folder: `RUNBOARD_DIR`, else `~/.runboard/runs`.
pub fn default_folder() -> Option<PathBuf> {
    match std::env::var_os("RUNBOARD_DIR") {
        Some(path) if !path.is_empty() => Some(path.into()),
        _ => dirs::home_dir().map(|home| home.join(".runboard").join("runs")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_kind_with_or_without_a_space() {
        assert_eq!(kind_of(r#"{"v":1,"kind":"eval.case","case":"a"}"#), Some("eval.case"));
        assert_eq!(kind_of(r#"{"v": 1, "kind": "run.start"}"#), Some("run.start"));
        assert_eq!(kind_of(r#"{"v":1}"#), None);
    }

    #[test]
    fn reads_a_run_and_skips_what_it_does_not_need() {
        let folder = std::env::temp_dir().join(format!("ew-runs-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("20261222-170513-bde7.jsonl");
        let lines = [
            r#"{"v": 1, "ts": "2026-12-22T17:05:13.094Z", "run": "r", "kind": "run.start", "run_type": "eval", "solution": "docs", "title": "Answer eval", "attrs": {"dataset": "golden", "model": "qwen", "pid": 7, "git_sha": "abc1234"}}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "step", "name": "answer", "input": "\"kind\": \"eval.case\" inside a step must not count"}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "eval.case", "case": "a", "passed": false, "score": 0.3, "input": "q", "expected": {"facts": ["90"]}, "output": "no", "tags": ["t1"], "failures": ["missing fact"], "metrics": {"duration_ms": 12}}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "eval.case", "case": "b", "passed": true}"#,
            "not json at all",
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "eval.case", "case": "a", "passed": true, "output": "yes"}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "run.end", "status": "ok", "outcome": "TARGETS_MET", "outcome_level": "good"}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "feedback", "rating": "bad", "reason": "wrong value"}"#,
            r#"{"v": 1, "ts": "x", "run": "r", "kind": "feedback", "dataset": "set", "case": "r"}"#,
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let run = read_run(&path).unwrap();
        assert_eq!((run.id.as_str(), run.solution.as_str(), run.dataset().as_str()), ("20261222-170513-bde7", "docs", "golden"));
        assert!(run.is_eval());
        assert_eq!(run.cases.len(), 2, "a repeated case id keeps its last result");
        assert!(run.cases[0].passed && text_of(&run.cases[0].output) == "yes");
        assert_eq!(run.outcome.as_deref(), Some("TARGETS_MET"));
        assert_eq!((run.rating.as_deref(), run.reason.as_deref()), (Some("bad"), Some("wrong value")));
        assert_eq!(run.when(), "2026-12-22 17:05");
        assert_eq!(run.config().as_deref(), Some(r#"{"git_sha":"abc1234","model":"qwen"}"#));
        assert_eq!(read_folder(&folder).len(), 1);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn values_read_as_text() {
        assert_eq!(text_of(&Value::String("plain".into())), "plain");
        assert_eq!(text_of(&serde_json::json!({"answer": "line one\nline two", "judge": {"correct": "pass"}})), "answer:\nline one\nline two\n\njudge:\n{\n  \"correct\": \"pass\"\n}");
        assert_eq!(text_of(&serde_json::json!(["a", "b"])), "[\n  \"a\",\n  \"b\"\n]");
        assert_eq!(one_line(&serde_json::json!("first\nsecond"), 80), "first");
        assert_eq!(one_line(&serde_json::json!("abcdef"), 3), "abc…");
    }
}
