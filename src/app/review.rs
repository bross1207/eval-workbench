//! The Review tab: grade an eval run's outputs yourself, one at a time.
//!
//! By default the eval's own verdict is hidden until you have graded, so
//! your grade is yours and not an echo of what the eval said.

use eframe::egui::{self, Key, RichText};
use serde_json::Value;

use super::{ACCENT, Action, BAD, GOOD, MUTED, Queue, WARN, WorkbenchApp, label_mark, text_block, verdict_text};
use crate::history::History;
use crate::labels::Verdict;
use crate::runs::Run;

/// Field names that carry an automated verdict when an eval puts one inside
/// its output (docqa's judged eval stores the judge's verdict there).
const VERDICT_FIELDS: [&str; 9] = ["judge", "judgement", "judgment", "verdict", "grade", "grader", "score", "passed", "failures"];

/// An output with any automated verdict taken out, and the names of what was removed.
pub fn without_verdicts(output: &Value) -> (Value, Vec<String>) {
    let Value::Object(fields) = output else { return (output.clone(), Vec::new()) };
    let hidden: Vec<String> = fields.keys().filter(|name| VERDICT_FIELDS.contains(&name.to_lowercase().as_str())).cloned().collect();
    if hidden.is_empty() {
        return (output.clone(), hidden);
    }
    let kept: serde_json::Map<String, Value> = fields.iter().filter(|(name, _)| !hidden.contains(name)).map(|(k, v)| (k.clone(), v.clone())).collect();
    // One text field left: show it as the plain text it is.
    let shown = match kept.len() {
        1 => kept.values().next().cloned().unwrap_or(Value::Null),
        _ => Value::Object(kept),
    };
    (shown, hidden)
}

impl WorkbenchApp {
    pub(super) fn review_tab(&mut self, ui: &mut egui::Ui, runs: &[Run], history: &History) {
        let Some(key) = self.key.clone() else { return };
        let Some(run) = self.working_run(history) else { return };
        let queue = self.review_queue(runs, run);
        // Stay on the selected case if it is in this run, else start at the top of the queue.
        let in_run = |case: &String| runs[run].cases.iter().any(|c| &c.case == case);
        if !self.selected_case.as_ref().is_some_and(in_run) {
            self.selected_case = queue.first().cloned();
        }

        egui::Panel::top("review_bar").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Run").weak());
                let name = |r: usize| format!("{}   {}/{} passed", runs[r].when(), runs[r].passed(), runs[r].cases.len());
                egui::ComboBox::from_id_salt("review_run").selected_text(name(run)).width(250.0).show_ui(ui, |ui| {
                    for column in history.columns.iter().rev() {
                        if ui.selectable_label(column.run == run, name(column.run)).clicked() {
                            self.review_run = Some(column.run);
                            self.fields_for = None;
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("Queue").weak());
                let count = |queue: Queue| self.queue_of(runs, run, queue).len();
                let counts = [count(Queue::ToReview), count(Queue::Failed), count(Queue::Disagree), count(Queue::All)];
                for (queue, label, n, hover) in [
                    (Queue::ToReview, "to review", counts[0], "Outputs you have not graded."),
                    (Queue::Failed, "failed by the eval", counts[1], "Outputs the eval failed, graded or not."),
                    (Queue::Disagree, "disagreements", counts[2], "Outputs where your grade differs from the eval's."),
                    (Queue::All, "all", counts[3], "Every case in the run."),
                ] {
                    ui.selectable_value(&mut self.queue, queue, format!("{label} ({n})")).on_hover_text(hover);
                }
                ui.separator();
                ui.checkbox(&mut self.blind, "Hide the eval's verdict until I grade").on_hover_text(
                    "Seeing the verdict first pulls your grade toward it, and then comparing the two proves nothing. \
                     Leave this on while building up grades to check the eval against.",
                );
                ui.checkbox(&mut self.advance, "Move on after grading");
            });
            let graded = runs[run].cases.iter().filter(|c| self.labels.get(&key.solution, &c.case, &c.output).is_some()).count();
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(graded as f32 / runs[run].cases.len().max(1) as f32).desired_width(220.0).desired_height(8.0));
                ui.label(RichText::new(format!("{graded} of {} graded in this run", runs[run].cases.len())).weak());
                ui.label(RichText::new("Keys:  P pass   F fail   U unsure   ← →  previous / next").size(11.5).weak())
                    .on_hover_text("The keys work when the cursor is not in a text box.");
            });
            ui.add_space(2.0);
        });

        egui::Panel::left("review_queue").resizable(true).default_size(250.0).min_size(160.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if queue.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(match self.queue {
                        Queue::ToReview => "Everything in this run is graded.",
                        Queue::Failed => "The eval failed nothing in this run.",
                        Queue::Disagree => "No disagreements among what you have graded.",
                        Queue::All => "This run has no cases.",
                    }).color(GOOD));
                }
                for case in &queue {
                    let Some(result) = runs[run].cases.iter().find(|c| &c.case == case) else { continue };
                    let label = self.labels.get(&key.solution, case, &result.output);
                    ui.horizontal(|ui| {
                        ui.label(label.map_or(RichText::new("·").color(MUTED), |l| label_mark(l.verdict)));
                        // The eval's verdict stays out of sight for ungraded cases in blind mode.
                        if !self.blind || label.is_some() {
                            ui.label(RichText::new("●").size(9.0).color(if result.passed { GOOD } else { BAD }));
                        }
                        let chosen = self.selected_case.as_ref() == Some(case);
                        if ui.selectable_label(chosen, case).clicked() {
                            self.selected_case = Some(case.clone());
                            self.fields_for = None;
                        }
                    });
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let Some(case) = self.selected_case.clone() else {
                ui.add_space(20.0);
                ui.label(RichText::new("Nothing to grade in this queue.").weak());
                return;
            };
            let Some(result) = runs[run].cases.iter().find(|c| c.case == case) else { return };
            let existing = self.labels.get(&key.solution, &case, &result.output).cloned();
            let earlier = self.labels.earlier(&key.solution, &case, &result.output).cloned();

            // Fill the reason and note from the existing grade when arriving at a case.
            if self.fields_for.as_ref() != Some(&(run, case.clone())) {
                self.reason = existing.as_ref().map(|l| l.reason.clone()).unwrap_or_default();
                self.note = existing.as_ref().map(|l| l.note.clone()).unwrap_or_default();
                self.fields_for = Some((run, case.clone()));
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&case).strong().size(15.0));
                if !result.tags.is_empty() {
                    ui.label(RichText::new(result.tags.join(", ")).weak());
                }
                if let Some(position) = queue.iter().position(|c| c == &case) {
                    ui.label(RichText::new(format!("{} of {} in the queue", position + 1, queue.len())).weak());
                }
            });

            // The grading controls sit at the bottom so they do not move as texts change length.
            let controls_height = 150.0;
            let text_height = ((ui.available_height() - controls_height - 70.0) / 2.0).max(70.0);
            ui.columns(2, |columns| {
                text_block(&mut columns[0], "review_input", "Input", &result.input, text_height);
                text_block(&mut columns[1], "review_expected", "Expected", &result.expected, text_height);
            });
            // Blind and ungraded: an automated verdict stored inside the output stays out of sight too.
            let (shown, hidden) = if self.blind && existing.is_none() { without_verdicts(&result.output) } else { (result.output.clone(), Vec::new()) };
            text_block(ui, "review_output", "Output: what you are grading", &shown, text_height);
            if !hidden.is_empty() {
                ui.label(RichText::new(format!("Hidden until you grade: {}.", hidden.join(", "))).size(11.5).weak())
                    .on_hover_text("This eval stores an automated verdict inside its output. It is shown once you have graded, like the eval's own verdict.");
            }

            ui.add_space(4.0);
            let mut verdict: Option<Verdict> = None;
            ui.horizontal(|ui| {
                let big = |text: &str, colour| egui::Button::new(RichText::new(text).size(15.0).color(colour)).min_size(egui::vec2(96.0, 30.0));
                if ui.add(big("Pass  (P)", GOOD)).clicked() {
                    verdict = Some(Verdict::Pass);
                }
                if ui.add(big("Fail  (F)", BAD)).clicked() {
                    verdict = Some(Verdict::Fail);
                }
                if ui.add(big("Unsure  (U)", WARN)).on_hover_text("You looked and could not decide. It counts as reviewed, and is left out of agreement.").clicked() {
                    verdict = Some(Verdict::Unsure);
                }
                if existing.is_some() && ui.button("Clear grade").clicked() {
                    verdict = Some(Verdict::None);
                }
                ui.separator();
                match &existing {
                    Some(label) => {
                        ui.label("Your grade:");
                        ui.label(label_mark(label.verdict));
                        ui.label(RichText::new(label.verdict.label()).strong());
                        ui.label(RichText::new(label.ts.get(..10).unwrap_or("")).weak());
                    }
                    None => {
                        ui.label(RichText::new("Not graded yet.").weak());
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Reason");
                ui.add(egui::TextEdit::singleline(&mut self.reason).desired_width(220.0).char_limit(80).hint_text("short, reusable: \"wrong value\""))
                    .on_hover_text("A few words naming what was wrong or right. Use the same words each time and your grades group by them.");
                let used = self.labels.reasons(&key.solution, Verdict::Fail);
                for reason in used.iter().take(6) {
                    if ui.small_button(reason).clicked() {
                        self.reason = reason.clone();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Note   ");
                ui.add(egui::TextEdit::singleline(&mut self.note).desired_width(520.0).hint_text("anything longer (optional)"));
            });
            if let (None, Some(before)) = (&existing, &earlier) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("You graded an earlier, different output of this case:").color(ACCENT));
                    ui.label(label_mark(before.verdict));
                    ui.label(format!("{}{}", before.verdict.label(), if before.reason.is_empty() { String::new() } else { format!(" ({})", before.reason) }));
                    ui.label(RichText::new("The output has changed, so it needs grading again.").weak());
                });
            }

            // The eval's own verdict: shown once you have graded, or always with blind mode off.
            ui.separator();
            if self.blind && existing.is_none() {
                ui.label(RichText::new("The eval's verdict is hidden until you grade.").weak());
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label("The eval says:");
                    ui.label(verdict_text(result.passed));
                    if let Some(score) = result.score {
                        ui.label(RichText::new(format!("score {score:.2}")).weak());
                    }
                    if !result.failures.is_empty() {
                        ui.label(RichText::new(result.failures.join("; ")).color(BAD));
                    }
                    if let Some(grade) = existing.as_ref().and_then(|l| l.verdict.grade()) {
                        if grade == result.passed {
                            ui.label(RichText::new("You agree.").color(GOOD));
                        } else if result.passed {
                            ui.label(RichText::new("You disagree: the eval passed what you failed (too lenient).").color(WARN));
                        } else {
                            ui.label(RichText::new("You disagree: the eval failed what you passed (too strict).").color(WARN));
                        }
                    }
                });
            }

            // Keys, when no text box has the cursor.
            let mut step: i32 = 0;
            if !ui.ctx().egui_wants_keyboard_input() {
                ui.input(|input| {
                    if input.key_pressed(Key::P) {
                        verdict = Some(Verdict::Pass);
                    } else if input.key_pressed(Key::F) {
                        verdict = Some(Verdict::Fail);
                    } else if input.key_pressed(Key::U) {
                        verdict = Some(Verdict::Unsure);
                    }
                    if input.key_pressed(Key::ArrowRight) {
                        step = 1;
                    } else if input.key_pressed(Key::ArrowLeft) {
                        step = -1;
                    }
                });
            }
            if let Some(verdict) = verdict {
                self.actions.push(Action::Label {
                    run,
                    case: case.clone(),
                    verdict,
                    reason: if verdict == Verdict::None { String::new() } else { self.reason.clone() },
                    note: if verdict == Verdict::None { String::new() } else { self.note.clone() },
                    advance: self.advance && verdict != Verdict::None,
                });
            } else if step != 0 && !queue.is_empty() {
                let at = queue.iter().position(|c| c == &case).map_or(0, |p| (p as i32 + step).clamp(0, queue.len() as i32 - 1) as usize);
                self.selected_case = Some(queue[at].clone());
                self.fields_for = None;
            }
            if ui.small_button("Show this case in the Matrix").clicked() {
                self.actions.push(Action::Show(super::Tab::Matrix));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_automated_verdict_inside_the_output_is_held_back() {
        let judged = json!({"answer": "450 N·m [1]", "judge": {"correct": "pass"}});
        let (shown, hidden) = without_verdicts(&judged);
        assert_eq!(shown, json!("450 N·m [1]"));
        assert_eq!(hidden, vec!["judge"]);

        let several = json!({"status": "COMPLETED", "invoice": {"total": 10}, "Score": 0.9});
        let (shown, hidden) = without_verdicts(&several);
        assert_eq!(shown, json!({"status": "COMPLETED", "invoice": {"total": 10}}));
        assert_eq!(hidden, vec!["Score"]);

        for plain in [json!("just text"), json!(["a", "b"]), json!({"answer": "x", "cited": ["d"]})] {
            assert_eq!(without_verdicts(&plain), (plain.clone(), vec![]));
        }
    }
}
