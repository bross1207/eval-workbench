//! The Agreement tab: your grades against the eval's verdicts on the same
//! outputs. This is how you find out whether the eval can be trusted.

use std::collections::BTreeMap;

use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

use super::{Action, BAD, GOOD, MUTED, WARN, WorkbenchApp, label_mark, stat, verdict_text};
use crate::history::History;
use crate::labels::{Label, Verdict};
use crate::runs::{EvalCase, Run};
use crate::stats::Confusion;

/// Below this many graded outputs, agreement is too uncertain to act on.
/// The same floor docqa uses before believing its judge.
pub const ENOUGH: usize = 12;

/// Every case of a run that carries a pass or fail grade for its exact output.
pub fn graded<'a>(run: &'a Run, solution: &str, labels: &'a crate::labels::LabelStore) -> Vec<(&'a EvalCase, &'a Label, bool)> {
    run.cases
        .iter()
        .filter_map(|case| {
            let label = labels.get(solution, &case.case, &case.output)?;
            Some((case, label, label.verdict.grade()?))
        })
        .collect()
}

pub fn confusion(graded: &[(&EvalCase, &Label, bool)]) -> Confusion {
    let mut out = Confusion::default();
    for (case, _, person) in graded {
        out.add(*person, case.passed);
    }
    out
}

impl WorkbenchApp {
    pub(super) fn agreement_tab(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        let Some(key) = self.key.clone() else { return };
        let Some(run) = self.working_run(history) else { return };
        let pairs = graded(&runs[run], &key.solution, &self.labels);
        let table = confusion(&pairs);
        let unsure = runs[run].cases.iter().filter(|c| self.labels.get(&key.solution, &c.case, &c.output).is_some_and(|l| l.verdict == Verdict::Unsure)).count();
        let mut open: Option<String> = None;

        egui::Panel::right("agreement_side").resizable(true).default_size(400.0).min_size(300.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("By tag").strong());
                let mut tags: BTreeMap<&str, Confusion> = BTreeMap::new();
                for (case, _, person) in &pairs {
                    for tag in &case.tags {
                        tags.entry(tag).or_default().add(*person, case.passed);
                    }
                }
                if tags.is_empty() {
                    ui.label(RichText::new("Nothing graded yet.").weak());
                }
                egui::Grid::new("agreement_by_tag").num_columns(3).spacing([12.0, 2.0]).show(ui, |ui| {
                    for (tag, c) in &tags {
                        ui.label(RichText::new(format!("{}/{}", c.agreed(), c.total())).color(if c.agreed() == c.total() { GOOD } else { WARN }));
                        ui.label(*tag);
                        let mut notes = Vec::new();
                        if c.eval_lenient > 0 {
                            notes.push(format!("{} too lenient", c.eval_lenient));
                        }
                        if c.eval_strict > 0 {
                            notes.push(format!("{} too strict", c.eval_strict));
                        }
                        ui.label(RichText::new(notes.join(", ")).size(11.5).weak());
                        ui.end_row();
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Why you failed outputs").strong());
                ui.label(RichText::new("Your reasons for a fail, and how many of those the eval also failed.").size(11.5).weak());
                let mut reasons: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
                for (case, label, person) in &pairs {
                    if !*person {
                        let name = if label.reason.is_empty() { "(no reason given)" } else { label.reason.as_str() };
                        let entry = reasons.entry(name).or_insert((0, 0));
                        entry.0 += 1;
                        entry.1 += (!case.passed) as usize;
                    }
                }
                if reasons.is_empty() {
                    ui.label(RichText::new("You have not failed anything in this run.").weak());
                }
                let mut sorted: Vec<(&str, (usize, usize))> = reasons.into_iter().collect();
                sorted.sort_by(|a, b| b.1.0.cmp(&a.1.0));
                egui::Grid::new("fail_reasons").num_columns(3).spacing([12.0, 2.0]).show(ui, |ui| {
                    for (reason, (failed, caught)) in sorted {
                        ui.label(RichText::new(failed.to_string()).color(BAD));
                        ui.label(reason);
                        let text = format!("eval caught {caught}");
                        ui.label(RichText::new(text).size(11.5).color(if caught == failed { GOOD } else { WARN }));
                        ui.end_row();
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Reading these numbers").strong());
                for line in [
                    "Agreement is how often the eval's verdict matched yours. The range beside it is how far the true figure could plausibly be from that, given how few outputs you graded.",
                    "Kappa discounts agreement that would happen by luck. If nearly everything passes, two graders agree most of the time without either looking; kappa near 0 says that is all that is happening.",
                    "Too lenient is the costly direction: the eval is passing answers a person would reject, so its pass rate overstates quality.",
                    "A disagreement can also mean your grade was wrong. Reading them and changing your mind is the process working.",
                ] {
                    ui.label(RichText::new(line).size(11.5).weak());
                    ui.add_space(2.0);
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Run of {}: {} of {} outputs graded pass or fail{}.",
                    runs[run].when(),
                    table.total(),
                    runs[run].cases.len(),
                    if unsure > 0 { format!(", {unsure} marked unsure and left out") } else { String::new() }
                ))
                .weak(),
            );
            if table.total() == 0 {
                ui.add_space(16.0);
                ui.label("Nothing to compare yet.");
                ui.label(RichText::new("Grade some of this run's outputs in the Review tab. The comparison appears here as you go.").weak());
                if ui.button("Go to Review").clicked() {
                    self.actions.push(Action::Show(super::Tab::Review));
                }
                return;
            }

            let agreement = table.agreement();
            ui.horizontal(|ui| {
                stat(ui, "Agreement", &format!("{:.0}%", agreement.value * 100.0), Some(if agreement.value >= 0.85 { GOOD } else { WARN }), "How often the eval's verdict matched yours.");
                stat(ui, "Plausible range", &format!("{:.0}–{:.0}%", agreement.low * 100.0, agreement.high * 100.0), None, "95% Wilson interval: where the true agreement plausibly lies, given the number graded.");
                match table.kappa() {
                    Some(kappa) => stat(ui, "Kappa", &format!("{kappa:.2}"), None, &format!("Agreement beyond chance: {}. 0 is no better than luck, 1 is perfect.", Confusion::kappa_words(kappa))),
                    None => stat(ui, "Kappa", "–", None, "Undefined: you and the eval each gave every graded output the same verdict, so there is nothing to tell apart. Grade some outputs of the other kind."),
                }
                stat(ui, "Eval too lenient", &table.eval_lenient.to_string(), Some(if table.eval_lenient == 0 { GOOD } else { BAD }), "The eval passed what you failed. It hides real problems.");
                stat(ui, "Eval too strict", &table.eval_strict.to_string(), Some(if table.eval_strict == 0 { GOOD } else { WARN }), "The eval failed what you passed. Time spent chasing answers that were fine.");
            });
            if table.total() < ENOUGH {
                ui.label(RichText::new(format!("Only {} graded. Below about {ENOUGH}, treat these numbers as a first impression: one more grade can move them a lot.", table.total())).color(WARN));
            }

            ui.add_space(6.0);
            ui.label(RichText::new("You against the eval").strong());
            egui::Grid::new("confusion").num_columns(3).spacing([18.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.label(RichText::new("eval passed").weak());
                ui.label(RichText::new("eval failed").weak());
                ui.end_row();
                ui.label(RichText::new("you passed").weak());
                ui.label(RichText::new(table.both_pass.to_string()).size(18.0).color(GOOD));
                ui.label(RichText::new(table.eval_strict.to_string()).size(18.0).color(if table.eval_strict > 0 { WARN } else { MUTED })).on_hover_text("Too strict");
                ui.end_row();
                ui.label(RichText::new("you failed").weak());
                ui.label(RichText::new(table.eval_lenient.to_string()).size(18.0).color(if table.eval_lenient > 0 { BAD } else { MUTED })).on_hover_text("Too lenient");
                ui.label(RichText::new(table.both_fail.to_string()).size(18.0).color(GOOD));
                ui.end_row();
            });

            ui.add_space(8.0);
            ui.separator();
            let disagreements: Vec<&(&EvalCase, &Label, bool)> = pairs.iter().filter(|(case, _, person)| *person != case.passed).collect();
            ui.label(RichText::new(format!("Disagreements ({})", disagreements.len())).strong());
            if disagreements.is_empty() {
                ui.label(RichText::new("None among what you have graded.").color(GOOD));
                return;
            }
            ui.label(RichText::new("Click one to read it in Review.").size(11.5).weak());
            let row_height = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
            let selectable = super::rows_take_the_pointer(ui);
            TableBuilder::new(ui)
                .id_salt("disagreements")
                .striped(true)
                .sense(egui::Sense::click())
                .column(Column::initial(200.0).at_least(120.0).clip(true).resizable(true))
                .column(Column::exact(100.0))
                .column(Column::exact(60.0))
                .column(Column::initial(170.0).clip(true).resizable(true))
                .column(Column::exact(60.0))
                .column(Column::remainder().clip(true))
                .header(22.0, |mut header| {
                    for title in ["Case", "Direction", "You", "Your reason", "Eval", "The eval's reasons"] {
                        header.col(|ui| {
                            ui.strong(title);
                        });
                    }
                })
                .body(|mut body| {
                    for (case, label, person) in disagreements {
                        body.row(row_height, |mut row| {
                            row.col(|ui| {
                                ui.label(&case.case).on_hover_text(case.tags.join(", "));
                            });
                            row.col(|ui| {
                                let (text, colour) = if *person { ("too strict", WARN) } else { ("too lenient", BAD) };
                                ui.label(RichText::new(text).color(colour));
                            });
                            row.col(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(label_mark(label.verdict));
                                    ui.label(label.verdict.label());
                                });
                            });
                            row.col(|ui| {
                                ui.label(&label.reason).on_hover_text(&label.note);
                            });
                            row.col(|ui| {
                                ui.label(verdict_text(case.passed));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(case.failures.join("; ")).weak());
                            });
                            if row.response().clicked() {
                                open = Some(case.case.clone());
                            }
                        });
                    }
                });
            super::text_selection_back(ui, selectable);
        });
        if let Some(case) = open {
            self.actions.push(Action::Review { case, run: Some(run) });
        }
    }
}
