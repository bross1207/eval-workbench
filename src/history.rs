//! One eval set's results across its runs: a row per case, a column per
//! run, and what the pattern in each row means.

use std::collections::BTreeMap;

use crate::runs::Run;
use crate::stats::Interval;

/// Which eval set: runs are comparable when both parts match.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DatasetKey {
    pub solution: String,
    pub dataset: String,
}

/// Every eval set found in the runs, with how many runs each has, in name order.
pub fn datasets(runs: &[Run]) -> Vec<(DatasetKey, usize)> {
    let mut found: BTreeMap<DatasetKey, usize> = BTreeMap::new();
    for run in runs.iter().filter(|r| r.is_eval() && !r.cases.is_empty()) {
        *found.entry(DatasetKey { solution: run.solution.clone(), dataset: run.dataset() }).or_insert(0) += 1;
    }
    found.into_iter().collect()
}

/// What one row's pattern says about the case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pattern {
    /// Flipped between two runs that reported the same settings.
    Flaky,
    /// Flipped more than once, across runs with different settings.
    Unstable,
    /// Was passing, now fails.
    Broke,
    /// Fails in every run shown.
    AlwaysFails,
    /// Was failing, now passes.
    Fixed,
    /// In only one of the runs shown.
    Single,
    /// Passes in every run shown.
    AlwaysPasses,
}

impl Pattern {
    pub const ALL: [Pattern; 7] =
        [Pattern::Flaky, Pattern::Unstable, Pattern::Broke, Pattern::AlwaysFails, Pattern::Fixed, Pattern::Single, Pattern::AlwaysPasses];

    pub fn label(self) -> &'static str {
        match self {
            Pattern::Flaky => "flaky",
            Pattern::Unstable => "unstable",
            Pattern::Broke => "broke",
            Pattern::AlwaysFails => "always fails",
            Pattern::Fixed => "fixed",
            Pattern::Single => "one run",
            Pattern::AlwaysPasses => "always passes",
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            Pattern::Flaky => {
                "Passed in one run and failed in another that reported the same model, settings and commit. \
                 Nothing you changed explains it, so the case is measuring noise as well as quality. \
                 (If the commit is marked +changes, an uncommitted edit could also be the cause. \
                 Runs that report no commit are never called the same.)"
            }
            Pattern::Unstable => "Changed result more than once, between runs with different settings. Either several real changes or noise; the runs' settings say which.",
            Pattern::Broke => "Passed earlier and fails in the latest run: a regression to look at first.",
            Pattern::AlwaysFails => "Fails in every run shown. Either a real gap in the system or a case that is wrong about what the right answer is.",
            Pattern::Fixed => "Failed earlier and passes in the latest run.",
            Pattern::Single => "Appears in only one of the runs shown, so there is nothing to compare.",
            Pattern::AlwaysPasses => "Passes in every run shown. Once that holds over many runs the case has stopped telling you anything new.",
        }
    }
}

/// One case in one run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub passed: bool,
    pub score: Option<f64>,
    /// The case could not be run at all.
    pub errored: bool,
}

#[derive(Clone, Debug)]
pub struct CaseRow {
    pub id: String,
    /// Tags from the most recent run that had the case.
    pub tags: Vec<String>,
    /// One per run in the window, oldest first. None = the run did not have this case.
    pub cells: Vec<Option<Cell>>,
    pub present: usize,
    pub passes: usize,
    /// Times the result differed from the previous run that had the case.
    pub flips: usize,
    /// Of those, between two runs reporting the same settings.
    pub same_config_flips: usize,
    pub pattern: Pattern,
}

impl CaseRow {
    pub fn pass_rate(&self) -> f64 {
        if self.present == 0 { 0.0 } else { self.passes as f64 / self.present as f64 }
    }

    /// The result in the most recent run that had the case.
    pub fn latest(&self) -> Option<Cell> {
        self.cells.iter().rev().flatten().next().copied()
    }
}

#[derive(Clone, Debug)]
pub struct RunColumn {
    /// Position in the slice of all runs.
    pub run: usize,
    pub cases: usize,
    pub passed: usize,
    /// Share passed, with the range the true rate plausibly lies in.
    pub rate: Interval,
    /// Same settings as the run before it in the window.
    pub same_config_as_previous: bool,
}

pub struct History {
    pub key: DatasetKey,
    /// Runs of this set that are outside the window (older).
    pub earlier_runs: usize,
    pub columns: Vec<RunColumn>,
    pub rows: Vec<CaseRow>,
}

impl History {
    /// `window` is how many of the most recent runs to include; 0 means all.
    pub fn build(runs: &[Run], key: &DatasetKey, window: usize) -> History {
        let mut of_set: Vec<usize> = (0..runs.len())
            .filter(|&i| runs[i].is_eval() && !runs[i].cases.is_empty() && runs[i].solution == key.solution && runs[i].dataset() == key.dataset)
            .collect();
        let earlier_runs = if window > 0 && of_set.len() > window { of_set.len() - window } else { 0 };
        of_set.drain(..earlier_runs);

        // None = the run reported no commit, so it is not known to match any other.
        let configs: Vec<Option<String>> = of_set.iter().map(|&i| runs[i].config()).collect();
        let same = |a: usize, b: usize| configs[a].is_some() && configs[a] == configs[b];
        let columns: Vec<RunColumn> = of_set
            .iter()
            .enumerate()
            .map(|(position, &i)| RunColumn {
                run: i,
                cases: runs[i].cases.len(),
                passed: runs[i].passed(),
                rate: Interval::wilson(runs[i].passed(), runs[i].cases.len()),
                same_config_as_previous: position > 0 && same(position, position - 1),
            })
            .collect();

        // Case ids in the order the latest run lists them, then any only older runs have.
        let mut order: Vec<String> = Vec::new();
        for &i in of_set.iter().rev() {
            for case in &runs[i].cases {
                if !order.contains(&case.case) {
                    order.push(case.case.clone());
                }
            }
        }

        let rows = order
            .into_iter()
            .map(|id| {
                let mut cells = Vec::with_capacity(of_set.len());
                let mut tags = Vec::new();
                for &i in &of_set {
                    let found = runs[i].cases.iter().find(|c| c.case == id);
                    if let Some(case) = found {
                        tags = case.tags.clone();
                    }
                    cells.push(found.map(|c| Cell { passed: c.passed, score: c.score, errored: c.error.is_some() }));
                }
                let mut previous: Option<(usize, bool)> = None;
                let (mut flips, mut same_config_flips) = (0, 0);
                for (position, cell) in cells.iter().enumerate() {
                    let Some(cell) = cell else { continue };
                    if let Some((before, passed)) = previous {
                        if passed != cell.passed {
                            flips += 1;
                            if same(before, position) {
                                same_config_flips += 1;
                            }
                        }
                    }
                    previous = Some((position, cell.passed));
                }
                let present = cells.iter().flatten().count();
                let passes = cells.iter().flatten().filter(|c| c.passed).count();
                let latest_passed = previous.is_some_and(|(_, passed)| passed);
                let pattern = if present <= 1 {
                    Pattern::Single
                } else if same_config_flips > 0 {
                    Pattern::Flaky
                } else if flips > 1 {
                    Pattern::Unstable
                } else if flips == 1 {
                    if latest_passed { Pattern::Fixed } else { Pattern::Broke }
                } else if latest_passed {
                    Pattern::AlwaysPasses
                } else {
                    Pattern::AlwaysFails
                };
                CaseRow { id, tags, cells, present, passes, flips, same_config_flips, pattern }
            })
            .collect();
        History { key: key.clone(), earlier_runs, columns, rows }
    }

    /// How many cases show each pattern.
    pub fn pattern_counts(&self) -> Vec<(Pattern, usize)> {
        Pattern::ALL.iter().map(|&p| (p, self.rows.iter().filter(|r| r.pattern == p).count())).filter(|(_, n)| *n > 0).collect()
    }

    /// Per tag: cases carrying it, and how many of those pass in the latest run that has them.
    pub fn by_tag(&self) -> Vec<(String, usize, usize)> {
        let mut tags: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for row in &self.rows {
            let passing = row.latest().is_some_and(|c| c.passed) as usize;
            for tag in &row.tags {
                let entry = tags.entry(tag.clone()).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += passing;
            }
        }
        tags.into_iter().map(|(tag, (total, passing))| (tag, total, passing)).collect()
    }

    /// Failure names in the latest run, most common first.
    pub fn failure_names(&self, runs: &[Run]) -> Vec<(String, usize)> {
        let Some(latest) = self.columns.last() else { return Vec::new() };
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for case in runs[latest.run].cases.iter().filter(|c| !c.passed) {
            if case.failures.is_empty() {
                let name = case.error.as_deref().and_then(|e| e.lines().next()).unwrap_or("(no reason given)");
                *names.entry(name.to_string()).or_insert(0) += 1;
            }
            for name in &case.failures {
                *names.entry(name.clone()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<(String, usize)> = names.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::EvalCase;
    use serde_json::json;

    fn run(id: &str, sha: &str, results: &[(&str, bool)]) -> Run {
        let mut attrs = serde_json::Map::new();
        attrs.insert("dataset".into(), json!("golden"));
        attrs.insert("git_sha".into(), json!(sha));
        attrs.insert("pid".into(), json!(id.len()));
        Run {
            id: id.into(),
            solution: "docs".into(),
            run_type: "eval".into(),
            started: id.into(),
            attrs,
            cases: results.iter().map(|(case, passed)| EvalCase { case: case.to_string(), passed: *passed, tags: vec!["t".into()], ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    fn key() -> DatasetKey {
        DatasetKey { solution: "docs".into(), dataset: "golden".into() }
    }

    #[test]
    fn each_row_gets_the_pattern_its_history_shows() {
        let runs = vec![
            run("1", "aaa", &[("steady", true), ("down", true), ("up", false), ("never", false), ("noisy", true), ("wobble", true)]),
            run("2", "aaa", &[("steady", true), ("down", true), ("up", false), ("never", false), ("noisy", false), ("wobble", false)]),
            run("3", "bbb", &[("steady", true), ("down", false), ("up", true), ("never", false), ("noisy", false), ("wobble", true), ("new", true)]),
        ];
        // "wobble" flips within the same commit (1 to 2), so it is flaky like "noisy".
        let history = History::build(&runs, &key(), 0);
        let pattern = |id: &str| history.rows.iter().find(|r| r.id == id).unwrap().pattern;
        assert_eq!(pattern("steady"), Pattern::AlwaysPasses);
        assert_eq!(pattern("down"), Pattern::Broke);
        assert_eq!(pattern("up"), Pattern::Fixed);
        assert_eq!(pattern("never"), Pattern::AlwaysFails);
        assert_eq!(pattern("noisy"), Pattern::Flaky);
        assert_eq!(pattern("wobble"), Pattern::Flaky);
        assert_eq!(pattern("new"), Pattern::Single);
        assert_eq!(history.rows[0].id, "steady", "rows follow the latest run's order");
        let new = history.rows.iter().find(|r| r.id == "new").unwrap();
        assert_eq!(new.cells, vec![None, None, Some(Cell { passed: true, score: None, errored: false })]);
        assert_eq!(history.columns.iter().map(|c| c.same_config_as_previous).collect::<Vec<_>>(), vec![false, true, false]);
        assert_eq!(history.columns[2].passed, 4);
    }

    #[test]
    fn flips_across_different_settings_are_not_called_flaky() {
        let runs = vec![run("1", "aaa", &[("c", true)]), run("2", "bbb", &[("c", false)]), run("3", "ccc", &[("c", true)])];
        let history = History::build(&runs, &key(), 0);
        assert_eq!((history.rows[0].pattern, history.rows[0].flips, history.rows[0].same_config_flips), (Pattern::Unstable, 2, 0));
    }

    #[test]
    fn runs_that_report_no_commit_are_never_called_the_same() {
        let mut runs = vec![run("1", "x", &[("c", true)]), run("2", "x", &[("c", false)]), run("3", "x", &[("c", false)])];
        for run in &mut runs {
            run.attrs.remove("git_sha");
        }
        let history = History::build(&runs, &key(), 0);
        assert_eq!(history.rows[0].pattern, Pattern::Broke, "one flip, cause unknown: not flaky");
        assert!(history.columns.iter().all(|c| !c.same_config_as_previous));
    }

    #[test]
    fn the_window_keeps_the_most_recent_runs() {
        let runs: Vec<Run> = (1..=5).map(|i| run(&i.to_string(), "aaa", &[("c", i != 2)])).collect();
        let recent = History::build(&runs, &key(), 3);
        assert_eq!((recent.columns.len(), recent.earlier_runs), (3, 2));
        assert_eq!(recent.rows[0].pattern, Pattern::AlwaysPasses, "the failure in run 2 is outside the window");
        assert_eq!(History::build(&runs, &key(), 0).rows[0].pattern, Pattern::Flaky);
    }

    #[test]
    fn datasets_are_listed_per_solution_and_agent_runs_ignored() {
        let mut other = run("9", "aaa", &[("c", true)]);
        other.solution = "invoices".into();
        let mut agent = run("8", "aaa", &[]);
        agent.run_type = "agent".into();
        let runs = vec![run("1", "aaa", &[("c", true)]), run("2", "aaa", &[("c", true)]), other, agent];
        let found = datasets(&runs);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].0.solution.as_str(), found[0].1), ("docs", 2));
    }

    #[test]
    fn tags_and_failure_names_summarise_the_latest_run() {
        let mut latest = run("2", "aaa", &[("a", false), ("b", false), ("c", true)]);
        latest.cases[0].failures = vec!["missing fact".into(), "wrong citation".into()];
        latest.cases[1].failures = vec!["missing fact".into()];
        let runs = vec![run("1", "aaa", &[("a", true)]), latest];
        let history = History::build(&runs, &key(), 0);
        assert_eq!(history.by_tag(), vec![("t".to_string(), 3, 1)]);
        assert_eq!(history.failure_names(&runs), vec![("missing fact".to_string(), 2), ("wrong citation".to_string(), 1)]);
    }
}
