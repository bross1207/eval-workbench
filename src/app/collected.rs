//! The Collected tab: test cases added from real runs with Runboard's
//! "Add to eval set". Read-only: Runboard is where they are added.

use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

use super::{BAD, GOOD, WARN, WorkbenchApp, text_block};
use crate::runs::one_line;

impl WorkbenchApp {
    pub(super) fn collected_tab(&mut self, ui: &mut egui::Ui) {
        if self.collected.is_empty() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add_space(24.0);
                ui.heading("No collected cases yet");
                ui.add_space(6.0);
                ui.label(format!("Looked in {}", super::display_path(&self.folder.join("datasets"))));
                ui.add_space(6.0);
                ui.label(
                    "In Runboard, open a finished run and use \"Add to eval set…\". That saves the question, what a right \
                     answer is, and any phrases the answer must contain. The case then shows up here.",
                );
                ui.label(
                    RichText::new(
                        "This is how an eval set grows from real use: a question someone actually asked, that the system \
                         got wrong, becomes a test it has to pass from then on.",
                    )
                    .weak(),
                );
            });
            return;
        }
        if self.collected_set.as_ref().is_none_or(|name| !self.collected.contains_key(name)) {
            self.collected_set = self.collected.keys().next().cloned();
        }
        let Some(set) = self.collected_set.clone() else { return };
        let cases = self.collected[&set].clone();

        egui::Panel::bottom("collected_detail").resizable(true).default_size(280.0).min_size(140.0).show(ui, |ui| {
            let Some(case) = self.collected_case.as_ref().and_then(|id| cases.iter().find(|c| &c.id == id)) else {
                ui.add_space(8.0);
                ui.label(RichText::new("Click a case to read it.").weak());
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&case.id).strong());
                ui.label(RichText::new(format!("from run {} of {}", case.source_run, case.solution)).weak());
                if !case.rating.is_empty() {
                    ui.label(RichText::new(format!("rated {}", case.rating)).color(if case.rating == "bad" { BAD } else { GOOD }));
                }
                if !case.reason.is_empty() {
                    ui.label(&case.reason);
                }
                if !case.note.is_empty() {
                    ui.label(RichText::new(&case.note).weak());
                }
            });
            if !case.must_include.is_empty() {
                ui.label(format!("A right answer must include: {}", case.must_include.join("  ·  ")));
            }
            let height = (ui.available_height() - 30.0).max(80.0);
            ui.columns(3, |columns| {
                text_block(&mut columns[0], "collected_input", "What the run was asked", &case.input, height);
                text_block(&mut columns[1], "collected_expected", "What a right answer is", &case.expected, height);
                text_block(&mut columns[2], "collected_output", "What the run answered", &case.output, height);
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Set").weak());
                egui::ComboBox::from_id_salt("collected_set").selected_text(&set).width(260.0).show_ui(ui, |ui| {
                    for (name, items) in &self.collected {
                        ui.selectable_value(&mut self.collected_set, Some(name.clone()), format!("{name}  ({})", items.len()));
                    }
                });
                let incomplete = cases.iter().filter(|c| c.expected.is_null() && c.must_include.is_empty()).count();
                ui.label(RichText::new(format!("{} case{}", cases.len(), if cases.len() == 1 { "" } else { "s" })).weak());
                if incomplete > 0 {
                    ui.label(RichText::new(format!("{incomplete} say nothing about what a right answer is")).color(WARN))
                        .on_hover_text("A case needs an expected answer or phrases it must include, or an eval has nothing to score it by.");
                }
            });
            ui.label(
                RichText::new(format!(
                    "Added in Runboard, stored in datasets/{set}.jsonl. Your solution's own eval decides how to score them; \
                     until it reads this file they are candidates, not tests."
                ))
                .size(11.5)
                .weak(),
            );
            ui.separator();
            let row_height = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
            let mut pick = None;
            let selectable = super::rows_take_the_pointer(ui);
            TableBuilder::new(ui)
                .id_salt("collected_cases")
                .striped(true)
                .sense(egui::Sense::click())
                .column(Column::exact(130.0))
                .column(Column::exact(60.0))
                .column(Column::initial(150.0).clip(true).resizable(true))
                .column(Column::initial(360.0).clip(true).resizable(true))
                .column(Column::remainder().clip(true))
                .header(22.0, |mut header| {
                    for title in ["Added", "Rated", "Reason", "Input", "Right answer"] {
                        header.col(|ui| {
                            ui.strong(title);
                        });
                    }
                })
                .body(|mut body| {
                    for case in cases.iter().rev() {
                        body.row(row_height, |mut row| {
                            row.set_selected(self.collected_case.as_ref() == Some(&case.id));
                            row.col(|ui| {
                                ui.label(RichText::new(case.added.get(..16).unwrap_or(&case.added).replace('T', " ")).weak());
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(&case.rating).color(if case.rating == "bad" { BAD } else { GOOD }));
                            });
                            row.col(|ui| {
                                ui.label(&case.reason);
                            });
                            row.col(|ui| {
                                ui.label(one_line(&case.input, 200));
                            });
                            row.col(|ui| {
                                let expected = one_line(&case.expected, 160);
                                let text = if case.must_include.is_empty() { expected } else { format!("{expected}  [must include: {}]", case.must_include.join(", ")) };
                                ui.label(RichText::new(text).weak());
                            });
                            if row.response().clicked() {
                                pick = Some(case.id.clone());
                            }
                        });
                    }
                });
            super::text_selection_back(ui, selectable);
            if pick.is_some() {
                self.collected_case = pick;
            }
        });
    }
}
