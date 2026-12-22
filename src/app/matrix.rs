//! The Matrix tab: every case against every run of an eval set.

use eframe::egui::{self, Color32, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use egui_plot::{HLine, Line, Plot, Points};

use super::{ACCENT, Action, BAD, GOOD, MAX_COLUMNS, MUTED, WARN, WorkbenchApp, label_mark, text_block, verdict_text};
use crate::history::{Cell, History, Pattern};
use crate::runs::Run;

const CELL: f32 = 18.0;

fn pattern_colour(pattern: Pattern) -> Color32 {
    match pattern {
        Pattern::Flaky | Pattern::Unstable => WARN,
        Pattern::Broke | Pattern::AlwaysFails => BAD,
        Pattern::Fixed => GOOD,
        Pattern::Single | Pattern::AlwaysPasses => MUTED,
    }
}

fn cell_colour(cell: Cell) -> Color32 {
    if cell.errored {
        WARN
    } else if cell.passed {
        GOOD
    } else {
        BAD
    }
}

/// One line describing a run, for tooltips and the run list.
fn run_summary(run: &Run) -> String {
    let mut parts = vec![run.when()];
    if let Some(model) = run.attr("model") {
        parts.push(model);
    }
    if let Some(sha) = run.git_sha() {
        parts.push(sha);
    }
    parts.join(" · ")
}

impl WorkbenchApp {
    pub(super) fn matrix_tab(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        egui::Panel::right("matrix_side").resizable(true).default_size(390.0).min_size(300.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.matrix_side(ui, runs, history));
        });
        egui::Panel::bottom("case_detail").resizable(true).default_size(300.0).min_size(140.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.case_detail(ui, runs, history));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.matrix_controls(ui, history);
            ui.separator();
            self.matrix_table(ui, runs, history);
        });
    }

    fn matrix_controls(&mut self, ui: &mut egui::Ui, history: &History) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Runs").weak());
            for (label, window) in [("Last 5", 5), ("Last 10", 10), ("Last 20", 20), ("All", 0)] {
                ui.selectable_value(&mut self.window, window, label);
            }
            ui.separator();
            ui.label(RichText::new("Show").weak());
            if ui.selectable_label(self.pattern_filter.is_none(), format!("all ({})", history.rows.len())).clicked() {
                self.pattern_filter = None;
            }
            for (pattern, count) in history.pattern_counts() {
                let text = RichText::new(format!("{} ({count})", pattern.label())).color(pattern_colour(pattern));
                if ui.selectable_label(self.pattern_filter == Some(pattern), text).on_hover_text(pattern.meaning()).clicked() {
                    self.pattern_filter = if self.pattern_filter == Some(pattern) { None } else { Some(pattern) };
                }
            }
        });
        ui.horizontal(|ui| {
            let tags = history.by_tag();
            egui::ComboBox::from_id_salt("tag_filter")
                .selected_text(self.tag_filter.clone().map_or("any tag".to_string(), |t| format!("tag: {t}")))
                .width(150.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.tag_filter, None, "any tag");
                    for (tag, total, passing) in &tags {
                        ui.selectable_value(&mut self.tag_filter, Some(tag.clone()), format!("{tag}  ({passing}/{total})"));
                    }
                });
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(200.0).hint_text("Filter by case id"));
            if !self.search.is_empty() && ui.small_button("×").clicked() {
                self.search.clear();
            }
            if history.earlier_runs > 0 {
                ui.label(RichText::new(format!("{} earlier run(s) not shown", history.earlier_runs)).weak());
            }
            if history.columns.len() > MAX_COLUMNS {
                ui.label(RichText::new(format!("showing the latest {MAX_COLUMNS} columns")).weak());
            }
        });
    }

    fn matrix_table(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        let Some(key) = &self.key else { return };
        let needle = self.search.to_lowercase();
        let rows: Vec<usize> = (0..history.rows.len())
            .filter(|&i| {
                let row = &history.rows[i];
                self.pattern_filter.is_none_or(|p| row.pattern == p)
                    && self.tag_filter.as_ref().is_none_or(|t| row.tags.contains(t))
                    && (needle.is_empty() || row.id.to_lowercase().contains(&needle))
            })
            .collect();
        if rows.is_empty() {
            ui.label(RichText::new("No case matches the filters.").weak());
            return;
        }
        // The columns drawn: the most recent, oldest on the left.
        let skip = history.columns.len().saturating_sub(MAX_COLUMNS);
        let shown: Vec<usize> = (skip..history.columns.len()).collect();
        let latest = history.columns.last().map(|c| c.run);
        let selected_run = self.selected_run.or(latest);
        let row_height = CELL + 4.0;
        let mut pick: Option<(String, Option<usize>)> = None;

        let selectable = super::rows_take_the_pointer(ui);
        TableBuilder::new(ui)
            .id_salt("matrix")
            .striped(true)
            .sense(Sense::click())
            .column(Column::initial(230.0).at_least(120.0).clip(true).resizable(true))
            .column(Column::exact(96.0))
            .column(Column::exact(44.0))
            .column(Column::exact(30.0))
            .columns(Column::exact(CELL + 2.0), shown.len())
            .column(Column::remainder())
            .header(34.0, |mut header| {
                header.col(|ui| {
                    ui.strong("Case");
                });
                header.col(|ui| {
                    ui.strong("Pattern").on_hover_text("What the row's history shows. Hover a pattern above the table for what each one means.");
                });
                header.col(|ui| {
                    ui.strong("Pass").on_hover_text("Runs passed out of runs that had this case.");
                });
                header.col(|ui| {
                    ui.strong("You").on_hover_text("Your grade for the output in the latest run that has the case, if you gave one.");
                });
                for &position in &shown {
                    let column = &history.columns[position];
                    let run = &runs[column.run];
                    header.col(|ui| {
                        // A bar as tall as the run's pass rate.
                        let (rect, response) = ui.allocate_exact_size(egui::vec2(CELL, 30.0), Sense::click());
                        let height = (rect.height() - 2.0) * column.rate.value as f32;
                        let bar = egui::Rect::from_min_max(egui::pos2(rect.left() + 3.0, rect.bottom() - height.max(1.0)), egui::pos2(rect.right() - 3.0, rect.bottom()));
                        let chosen = selected_run == Some(column.run);
                        ui.painter().rect_filled(bar, 2.0, if chosen { ACCENT } else { MUTED });
                        if column.same_config_as_previous {
                            ui.painter().text(egui::pos2(rect.center().x, rect.top() + 1.0), egui::Align2::CENTER_TOP, "=", egui::FontId::proportional(10.0), MUTED);
                        }
                        let response = response.on_hover_text(format!(
                            "{}\n{} of {} passed: {}{}{}\n\nClick to inspect cases in this run.",
                            run_summary(run),
                            column.passed,
                            column.cases,
                            column.rate.text(),
                            run.outcome.as_ref().map_or(String::new(), |o| format!("\nOutcome: {o}")),
                            if column.same_config_as_previous { "\n= same reported settings as the run before it" } else { "" },
                        ));
                        if response.clicked() {
                            pick = Some((self.selected_case.clone().unwrap_or_else(|| history.rows[rows[0]].id.clone()), Some(column.run)));
                        }
                    });
                }
                header.col(|_| {});
            })
            .body(|body| {
                body.rows(row_height, rows.len(), |mut row| {
                    let case = &history.rows[rows[row.index()]];
                    let is_selected = self.selected_case.as_deref() == Some(case.id.as_str());
                    row.set_selected(is_selected);
                    row.col(|ui| {
                        ui.label(&case.id).on_hover_text(case.tags.join(", "));
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(case.pattern.label()).color(pattern_colour(case.pattern))).on_hover_text(case.pattern.meaning());
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(format!("{}/{}", case.passes, case.present)).weak());
                    });
                    row.col(|ui| {
                        // The latest run that has the case, and the grade for that exact output.
                        let latest = history.columns.iter().rev().find_map(|c| runs[c.run].cases.iter().find(|r| r.case == case.id));
                        if let Some(label) = latest.and_then(|r| self.labels.get(&key.solution, &case.id, &r.output)) {
                            ui.label(label_mark(label.verdict)).on_hover_text(if label.reason.is_empty() { label.verdict.label().to_string() } else { format!("{}: {}", label.verdict.label(), label.reason) });
                        }
                    });
                    let mut cell_clicked = false;
                    for &position in &shown {
                        let column = &history.columns[position];
                        row.col(|ui| {
                            let (rect, response) = ui.allocate_exact_size(egui::vec2(CELL, CELL), Sense::click());
                            match case.cells[position] {
                                Some(cell) => {
                                    let colour = cell_colour(cell);
                                    // A partial score shows as a paler square.
                                    let strength = if cell.passed { 1.0 } else { 0.55 + 0.45 * (1.0 - cell.score.unwrap_or(0.0)) as f32 };
                                    ui.painter().rect_filled(rect.shrink(2.0), 3.0, colour.gamma_multiply(strength));
                                    if is_selected && selected_run == Some(column.run) {
                                        ui.painter().rect_stroke(rect.shrink(0.5), 4.0, egui::Stroke::new(2.0, ui.visuals().strong_text_color()), egui::StrokeKind::Inside);
                                    }
                                    let result = runs[column.run].cases.iter().find(|r| r.case == case.id);
                                    let why = result.map(|r| r.failures.join("; ")).filter(|f| !f.is_empty()).map_or(String::new(), |f| format!("\n{f}"));
                                    let score = cell.score.map_or(String::new(), |s| format!(", score {s:.2}"));
                                    let response = response.on_hover_text(format!("{}\n{}{score}{why}", run_summary(&runs[column.run]), if cell.passed { "passed" } else { "failed" }));
                                    if response.clicked() {
                                        pick = Some((case.id.clone(), Some(column.run)));
                                        cell_clicked = true;
                                    }
                                }
                                None => {
                                    ui.painter().circle_filled(rect.center(), 1.5, MUTED.gamma_multiply(0.5));
                                    response.on_hover_text("This run did not have the case.");
                                }
                            }
                        });
                    }
                    row.col(|_| {});
                    if row.response().clicked() && !cell_clicked {
                        pick = Some((case.id.clone(), None));
                    }
                });
            });
        super::text_selection_back(ui, selectable);
        if let Some((case, run)) = pick {
            self.actions.push(Action::SelectCell { case, run });
        }
    }

    /// The runs, the trend with its uncertainty, and what the latest run failed on.
    fn matrix_side(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        ui.add_space(4.0);
        ui.label(RichText::new("Pass rate by run").strong());
        ui.label(
            RichText::new(
                "The line is the share of cases that passed. The band is the range the true rate plausibly lies in, \
                 given how few cases there are. Two runs whose bands overlap may not really differ.",
            )
            .size(11.5)
            .weak(),
        );
        let points: Vec<[f64; 2]> = history.columns.iter().enumerate().map(|(i, c)| [i as f64 + 1.0, c.rate.value * 100.0]).collect();
        let low: Vec<[f64; 2]> = history.columns.iter().enumerate().map(|(i, c)| [i as f64 + 1.0, c.rate.low * 100.0]).collect();
        let high: Vec<[f64; 2]> = history.columns.iter().enumerate().map(|(i, c)| [i as f64 + 1.0, c.rate.high * 100.0]).collect();
        Plot::new("trend")
            .height(150.0)
            .include_y(0.0)
            .include_y(100.0)
            .include_x(0.5)
            .include_x(history.columns.len() as f64 + 0.5)
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .show_x(false)
            .label_formatter(|_| None)
            .show(ui, |plot| {
                plot.hline(HLine::new("", 100.0).color(MUTED.gamma_multiply(0.4)).width(1.0));
                plot.line(Line::new("plausible range", low).color(ACCENT.gamma_multiply(0.45)).width(1.0));
                plot.line(Line::new("plausible range", high).color(ACCENT.gamma_multiply(0.45)).width(1.0));
                plot.line(Line::new("pass rate", points.clone()).color(ACCENT).width(2.0));
                plot.points(Points::new("pass rate", points).radius(3.0).color(ACCENT));
            });
        if let [.., before, latest] = history.columns.as_slice() {
            let moved = (latest.rate.value - before.rate.value) * 100.0;
            if moved.abs() > 1e-9 {
                let (text, colour) = if latest.rate.overlaps(&before.rate) {
                    (format!("Latest run moved {moved:+.1} points; the ranges overlap, so this could be noise."), MUTED)
                } else {
                    (format!("Latest run moved {moved:+.1} points, more than the ranges allow for noise."), if moved > 0.0 { GOOD } else { BAD })
                };
                ui.label(RichText::new(text).size(11.5).color(colour));
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("Runs").strong());
        let chosen = self.selected_run.or(history.columns.last().map(|c| c.run));
        let mut pick = None;
        for column in history.columns.iter().rev() {
            let run = &runs[column.run];
            let line = format!("{}   {}/{}   {}", run.when(), column.passed, column.cases, column.rate.text());
            let response = ui.selectable_label(chosen == Some(column.run), RichText::new(line).monospace().size(11.5));
            let mut detail = vec![run.title.clone()];
            for (name, value) in &run.attrs {
                if !matches!(name.as_str(), "pid" | "host" | "emitter") {
                    detail.push(format!("{name}: {}", value.as_str().map_or(value.to_string(), str::to_string)));
                }
            }
            if let Some(outcome) = &run.outcome {
                detail.push(format!("outcome: {outcome}"));
            }
            if column.same_config_as_previous {
                detail.push("Same reported settings as the run before it.".into());
            }
            if response.on_hover_text(detail.join("\n")).clicked() {
                pick = Some(column.run);
            }
        }
        if let Some(run) = pick {
            let case = self.selected_case.clone().or_else(|| history.rows.first().map(|r| r.id.clone()));
            if let Some(case) = case {
                self.actions.push(Action::SelectCell { case, run: Some(run) });
            }
        }

        let failures = history.failure_names(runs);
        if !failures.is_empty() {
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("What the latest run failed on").strong());
            egui::Grid::new("failure_names").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                for (name, count) in failures.iter().take(12) {
                    ui.label(RichText::new(count.to_string()).color(BAD));
                    ui.label(name);
                    ui.end_row();
                }
            });
        }

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("By tag, latest run").strong());
        egui::Grid::new("by_tag").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
            for (tag, total, passing) in history.by_tag() {
                ui.label(RichText::new(format!("{passing}/{total}")).color(if passing == total { GOOD } else { BAD }));
                ui.label(tag);
                ui.end_row();
            }
        });
    }

    /// The selected case in the selected run: what went in, what was expected, what came out.
    fn case_detail(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        let Some(key) = &self.key else { return };
        let Some(row) = self.selected_case.as_ref().and_then(|id| history.rows.iter().find(|r| &r.id == id)) else {
            ui.add_space(8.0);
            ui.label(RichText::new("Click a case, or one of its squares, to see what was asked, what was expected and what came out.").weak());
            return;
        };
        // The run asked for if it has the case, else the latest that does.
        let with_case = |run: usize| runs[run].cases.iter().find(|c| c.case == row.id).map(|c| (run, c));
        let found = self.selected_run.and_then(with_case).or_else(|| history.columns.iter().rev().find_map(|c| with_case(c.run)));
        let Some((run, result)) = found else { return };

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&row.id).strong());
            ui.label(verdict_text(result.passed));
            if let Some(score) = result.score {
                ui.label(RichText::new(format!("score {score:.2}")).weak());
            }
            if !result.failures.is_empty() {
                ui.label(RichText::new(result.failures.join("; ")).color(BAD));
            }
            if let Some(error) = &result.error {
                ui.label(RichText::new(format!("could not run: {error}")).color(WARN));
            }
            ui.label(RichText::new(format!("in {}", run_summary(&runs[run]))).weak());
            if !row.tags.is_empty() {
                ui.label(RichText::new(row.tags.join(", ")).weak());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(row.pattern.label()).color(pattern_colour(row.pattern)));
            ui.label(RichText::new(row.pattern.meaning()).size(11.5).weak());
        });
        ui.horizontal_wrapped(|ui| {
            match self.labels.get(&key.solution, &row.id, &result.output) {
                Some(label) => {
                    ui.label("Your grade for this output:");
                    ui.label(label_mark(label.verdict));
                    ui.label(RichText::new(label.verdict.label()).strong());
                    if !label.reason.is_empty() {
                        ui.label(&label.reason);
                    }
                    if label.verdict.grade().is_some_and(|grade| grade != result.passed) {
                        ui.label(RichText::new("The eval disagrees.").color(WARN));
                    }
                }
                None => {
                    ui.label(RichText::new("You have not graded this output.").weak());
                }
            }
            if ui.button("Grade in Review").clicked() {
                self.actions.push(Action::Review { case: row.id.clone(), run: Some(run) });
            }
            // The output of the run before this one, when it differs.
            let position = history.columns.iter().position(|c| c.run == run).unwrap_or(0);
            let previous = history.columns[..position].iter().rev().find_map(|c| with_case(c.run));
            match previous {
                Some((_, before)) if before.output != result.output => {
                    ui.checkbox(&mut self.show_previous, "Compare with the previous run's output")
                        .on_hover_text("The output differs from the run before this one.");
                }
                Some(_) => {
                    self.show_previous = false;
                    ui.label(RichText::new("Same output as the run before.").weak());
                }
                None => self.show_previous = false,
            }
        });

        let position = history.columns.iter().position(|c| c.run == run).unwrap_or(0);
        let previous = history.columns[..position].iter().rev().find_map(|c| with_case(c.run));
        let height = (ui.available_height() - 40.0).max(80.0);
        let shown_previous = self.show_previous.then_some(previous).flatten();
        ui.columns(if shown_previous.is_some() { 4 } else { 3 }, |columns| {
            text_block(&mut columns[0], "detail_input", "Input", &result.input, height);
            text_block(&mut columns[1], "detail_expected", "Expected", &result.expected, height);
            text_block(&mut columns[2], "detail_output", "Output", &result.output, height);
            if let Some((before_run, before)) = shown_previous {
                let title = format!("Output in the run before ({}, {})", runs[before_run].when(), if before.passed { "passed" } else { "failed" });
                text_block(&mut columns[3], "detail_previous", &title, &before.output, height);
            }
        });
    }
}
