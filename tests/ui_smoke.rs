//! Drives the app without a window: every tab is drawn, and the grading
//! flow is followed from a grade to the agreement numbers. It cannot check
//! how anything looks.

use std::path::{Path, PathBuf};

use eframe::egui;
use eval_workbench::app::{Config, Tab, WorkbenchApp};
use eval_workbench::history::Pattern;
use eval_workbench::labels::{LabelStore, Verdict};
use serde_json::json;

/// A runs folder with three runs of one eval set, one agent run, and a collected case.
fn runs_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ew-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("datasets")).unwrap();
    let eval = |id: &str, sha: &str, results: &[(&str, bool, &str)]| {
        let mut lines = vec![json!({"v": 1, "ts": format!("2026-12-2{}T10:00:00.000Z", &id[7..8]), "run": id, "kind": "run.start", "run_type": "eval",
            "solution": "docs", "title": "Answer eval", "attrs": {"dataset": "golden", "model": "qwen", "git_sha": sha}})];
        lines.push(json!({"v": 1, "ts": "x", "run": id, "kind": "step", "name": "answer", "step_type": "llm", "duration_ms": 5, "status": "ok"}));
        for (case, passed, output) in results {
            lines.push(json!({"v": 1, "ts": "x", "run": id, "kind": "eval.case", "case": case, "passed": passed, "input": format!("question for {case}"),
                "expected": {"answer": "the right answer", "facts": ["450"]}, "output": output, "tags": ["torque"],
                "failures": if *passed { json!([]) } else { json!(["missing fact"]) }}));
        }
        lines.push(json!({"v": 1, "ts": "x", "run": id, "kind": "run.end", "status": "ok", "outcome": "TARGETS_MET"}));
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        std::fs::write(folder.join(format!("{id}.jsonl")), text.join("\n") + "\n").unwrap();
    };
    eval("2026122100-aaaa", "abc1234", &[("steady", true, "450 [1]"), ("slips", true, "450 [1]"), ("noisy", true, "450"), ("wrong", false, "465 [1]")]);
    eval("2026122200-bbbb", "abc1234", &[("steady", true, "450 [1]"), ("slips", true, "450 [1]"), ("noisy", false, "no idea"), ("wrong", false, "465 [1]")]);
    eval("2026122300-cccc", "def5678", &[("steady", true, "450 [1]"), ("slips", false, "465 [2]"), ("noisy", true, "450"), ("wrong", false, "465 [1]")]);
    std::fs::write(
        folder.join("2026122400-dddd.jsonl"),
        json!({"v": 1, "ts": "2026-12-24T10:00:00.000Z", "run": "2026122400-dddd", "kind": "run.start", "run_type": "agent", "solution": "docs", "title": "A question"}).to_string() + "\n",
    )
    .unwrap();
    std::fs::write(
        folder.join("datasets").join("docs-feedback.jsonl"),
        json!({"id": "2026122400-dddd", "added": "2026-12-24T10:05:00.000Z", "solution": "docs", "source_run": "2026122400-dddd", "input": "A question",
            "expected": "An answer", "must_include": ["450"], "output": "465", "rating": "bad", "reason": "wrong value"}).to_string() + "\n",
    )
    .unwrap();
    folder
}

fn frame(ctx: &egui::Context, app: &mut WorkbenchApp) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0))), ..Default::default() };
    let mut frame = eframe::Frame::_new_kittest();
    let mut output = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    // Nothing paints these; say so, or egui treats dropping them as a mistake.
    output.textures_delta.clear();
}

fn all_tabs(ctx: &egui::Context, app: &mut WorkbenchApp) {
    for tab in [Tab::Matrix, Tab::Review, Tab::Agreement, Tab::Collected] {
        app.tab = tab;
        frame(ctx, app);
        frame(ctx, app);
    }
}

fn open(folder: &Path) -> WorkbenchApp {
    WorkbenchApp::new(Config { runs_folder: Some(folder.to_path_buf()), ..Config::default() })
}

#[test]
fn every_tab_draws_and_the_history_reads_right() {
    let folder = runs_folder("tabs");
    let ctx = egui::Context::default();
    industrial_egui_theme::apply(&ctx);
    let mut app = open(&folder);
    assert_eq!(app.runs().len(), 4);
    assert_eq!(app.key().map(|k| (k.solution.as_str(), k.dataset.as_str())), Some(("docs", "golden")));
    all_tabs(&ctx, &mut app);

    let history = app.history().expect("the eval set was opened");
    assert_eq!(history.columns.len(), 3);
    let pattern = |id: &str| history.rows.iter().find(|r| r.id == id).unwrap().pattern;
    assert_eq!(pattern("steady"), Pattern::AlwaysPasses);
    assert_eq!(pattern("wrong"), Pattern::AlwaysFails);
    assert_eq!(pattern("slips"), Pattern::Broke, "passed, then failed after the commit changed");
    assert_eq!(pattern("noisy"), Pattern::Flaky, "flipped between two runs of the same commit");

    app.select("slips");
    all_tabs(&ctx, &mut app);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn grading_is_saved_and_follows_the_exact_output() {
    let folder = runs_folder("grading");
    let ctx = egui::Context::default();
    industrial_egui_theme::apply(&ctx);
    let mut app = open(&folder);
    let latest = app.history().unwrap().columns.last().unwrap().run;

    // Blind by default: the queue is in the run's own order, not failures first.
    assert_eq!(app.queue(), vec!["steady", "slips", "noisy", "wrong"]);
    app.set_blind(false);
    assert_eq!(app.queue(), vec!["slips", "wrong", "steady", "noisy"]);
    app.set_blind(true);

    app.label(latest, "steady", Verdict::Pass, "", "");
    app.label(latest, "wrong", Verdict::Pass, "", "I think the eval is wrong here");
    app.label(latest, "slips", Verdict::Fail, "wrong value", "");
    assert_eq!(app.queue(), vec!["noisy"], "graded cases leave the to-review queue");
    all_tabs(&ctx, &mut app);

    // On disk, in the runs folder, readable by anything.
    let saved = LabelStore::open(&folder);
    assert_eq!(saved.len(), 3);
    let text = std::fs::read_to_string(folder.join("labels").join("docs.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("\"verdict\":\"fail\"") && text.contains("\"reason\":\"wrong value\""));

    // "wrong" gives the same output in every run, so its grade applies to all three.
    // "slips" was graded on its new output only; the earlier output is ungraded.
    let runs = app.runs();
    let output_of = |run: usize, case: &str| runs[run].cases.iter().find(|c| c.case == case).unwrap().output.clone();
    assert!(app.labels().get("docs", "wrong", &output_of(0, "wrong")).is_some());
    assert!(app.labels().get("docs", "slips", &output_of(latest, "slips")).is_some());
    assert!(app.labels().get("docs", "slips", &output_of(0, "slips")).is_none());
    assert_eq!(app.labels().earlier("docs", "slips", &output_of(0, "slips")).map(|l| l.verdict), Some(Verdict::Fail));

    // A reload (new run files arriving) keeps the grades.
    app.reload();
    assert_eq!(app.labels().len(), 3);
    all_tabs(&ctx, &mut app);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_empty_or_missing_folder_shows_a_message() {
    let ctx = egui::Context::default();
    industrial_egui_theme::apply(&ctx);
    let folder = std::env::temp_dir().join(format!("ew-ui-missing-{}", std::process::id()));
    let mut app = open(&folder);
    assert!(app.history().is_none());
    all_tabs(&ctx, &mut app);
    assert!(!folder.join("labels").exists(), "nothing is written until something is graded");
}

/// One frame with the pointer doing something.
fn pointer_frame(ctx: &egui::Context, app: &mut WorkbenchApp, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0))),
        events,
        ..Default::default()
    };
    let mut frame = eframe::Frame::_new_kittest();
    let mut output = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    output.textures_delta.clear();
}

/// Clicks a point and says which case that selected, if any.
fn click_selects(ctx: &egui::Context, app: &mut WorkbenchApp, pos: egui::Pos2) -> Option<String> {
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    app.select("nothing");
    pointer_frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
    pointer_frame(ctx, app, vec![button(true)]);
    pointer_frame(ctx, app, vec![button(false)]);
    pointer_frame(ctx, app, vec![]);
    app.selected_case().filter(|case| *case != "nothing").map(str::to_string)
}

/// A row in the Matrix must take a click anywhere along it, on its text as
/// much as between it. Text that can be selected with the mouse claims the
/// pointer, which once left rows clickable only in the gaps between words.
#[test]
fn a_matrix_row_takes_a_click_anywhere_along_it() {
    let folder = runs_folder("pointer");
    let mut app = open(&folder);
    let ctx = egui::Context::default();
    industrial_egui_theme::apply(&ctx);
    app.tab = Tab::Matrix;
    frame(&ctx, &mut app);
    frame(&ctx, &mut app);

    // Find the rows: go down a line through the empty end of the table, clear of the filters above it.
    let mut rows: Vec<(String, Vec<f32>)> = Vec::new();
    let mut y = 100.0;
    while y < 500.0 {
        if let Some(case) = click_selects(&ctx, &mut app, egui::pos2(1000.0, y)) {
            match rows.last_mut() {
                Some((last, ys)) if *last == case => ys.push(y),
                _ => rows.push((case, vec![y])),
            }
        }
        y += 3.0;
    }
    let names: Vec<&str> = rows.iter().map(|(case, _)| case.as_str()).collect();
    assert_eq!(names.len(), 4, "expected the four cases as rows, found {names:?}");

    // Then cross each row through its middle, where its text is. The table
    // starts at the window's left edge; stop short of the panel beside it.
    for (case, ys) in &rows {
        let y = ys[ys.len() / 2];
        let mut dead = Vec::new();
        let mut x = 12.0;
        while x <= 600.0 {
            if click_selects(&ctx, &mut app, egui::pos2(x, y)).as_deref() != Some(case.as_str()) {
                dead.push(x);
            }
            x += 3.0;
        }
        // The one place allowed to ignore a click is the handle that resizes
        // the Case column, a few points wide.
        assert!(dead.len() <= 3, "the row for '{case}' (y={y}) ignores a click at x = {dead:?}");
    }
    let _ = std::fs::remove_dir_all(folder);
}
