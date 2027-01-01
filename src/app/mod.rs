//! The window: shared state, the top bar, loading and reloading. Each tab's
//! drawing is in its own file.

mod agreement;
mod collected;
mod matrix;
mod review;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use serde_json::Value;

use crate::collected::Collected;
use crate::history::{DatasetKey, History, Pattern};
use crate::labels::{LabelStore, Verdict};
use crate::runs::{self, EvalCase, Run, Signature};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const GOOD: Color32 = industrial_egui_theme::colors::GREEN;
pub const BAD: Color32 = industrial_egui_theme::colors::RED;
pub const WARN: Color32 = industrial_egui_theme::colors::AMBER;
pub const ACCENT: Color32 = industrial_egui_theme::colors::CYAN;
pub const MUTED: Color32 = industrial_egui_theme::colors::MUTED;

/// How many run columns the matrix draws at most.
pub const MAX_COLUMNS: usize = 40;

/// Where to start. Everything is optional.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// The Runboard runs folder. Default: `RUNBOARD_DIR`, else `~/.runboard/runs`.
    pub runs_folder: Option<PathBuf>,
    pub solution: Option<String>,
    /// The eval set (dataset name) to open.
    pub set: Option<String>,
    pub tab: Option<Tab>,
    /// A case to select at the start.
    pub case: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Matrix,
    Review,
    Agreement,
    Collected,
}

impl Tab {
    pub fn from_name(name: &str) -> Option<Tab> {
        match name.to_lowercase().as_str() {
            "matrix" | "history" => Some(Tab::Matrix),
            "review" => Some(Tab::Review),
            "agreement" => Some(Tab::Agreement),
            "collected" => Some(Tab::Collected),
            _ => None,
        }
    }
}

/// Which cases the Review tab queues up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queue {
    /// Not graded yet.
    ToReview,
    /// The eval failed them.
    Failed,
    /// Graded, and the grade differs from the eval's.
    Disagree,
    All,
}

/// Things a tab asks for while drawing, carried out after the frame's drawing.
enum Action {
    SelectCell { case: String, run: Option<usize> },
    Label { run: usize, case: String, verdict: Verdict, reason: String, note: String, advance: bool },
    Review { case: String, run: Option<usize> },
    Show(Tab),
}

pub struct WorkbenchApp {
    folder: PathBuf,
    runs: Vec<Run>,
    signature: Signature,
    last_check: Instant,
    sets: Vec<(DatasetKey, usize)>,
    key: Option<DatasetKey>,
    /// Most recent runs shown in the matrix; 0 = all.
    window: usize,
    built_window: usize,
    history: Option<History>,
    labels: LabelStore,
    collected: BTreeMap<String, Vec<Collected>>,

    /// The case under inspection, shared by every tab.
    selected_case: Option<String>,
    /// The run it is inspected in: a position in `runs`. None = the latest that has it.
    selected_run: Option<usize>,

    // Matrix
    pattern_filter: Option<Pattern>,
    tag_filter: Option<String>,
    search: String,
    show_previous: bool,

    // Review
    review_run: Option<usize>,
    queue: Queue,
    blind: bool,
    advance: bool,
    reason: String,
    note: String,
    /// The (run, case) the reason and note fields currently belong to.
    fields_for: Option<(usize, String)>,

    // Collected
    collected_set: Option<String>,
    collected_case: Option<String>,

    pub tab: Tab,
    actions: Vec<Action>,
}

impl WorkbenchApp {
    pub fn new(config: Config) -> Self {
        let folder = config.runs_folder.clone().or_else(runs::default_folder).unwrap_or_else(|| PathBuf::from("."));
        let mut app = WorkbenchApp {
            labels: LabelStore::open(&folder),
            collected: BTreeMap::new(),
            folder,
            runs: Vec::new(),
            signature: Vec::new(),
            last_check: Instant::now(),
            sets: Vec::new(),
            key: None,
            window: 10,
            built_window: 10,
            history: None,
            selected_case: config.case.clone(),
            selected_run: None,
            pattern_filter: None,
            tag_filter: None,
            search: String::new(),
            show_previous: false,
            review_run: None,
            queue: Queue::ToReview,
            blind: true,
            advance: true,
            reason: String::new(),
            note: String::new(),
            fields_for: None,
            collected_set: None,
            collected_case: None,
            tab: config.tab.unwrap_or(Tab::Matrix),
            actions: Vec::new(),
        };
        app.reload();
        // Start on the set asked for, else the one with the most recent run.
        let wanted = app.sets.iter().map(|(key, _)| key).find(|key| {
            config.solution.as_ref().is_none_or(|s| &key.solution == s) && config.set.as_ref().is_none_or(|d| &key.dataset == d)
        });
        let wanted = if config.solution.is_some() || config.set.is_some() { wanted.cloned() } else { None };
        app.key = wanted.or_else(|| app.most_recent_set());
        app.rebuild();
        app
    }

    fn most_recent_set(&self) -> Option<DatasetKey> {
        let run = self.runs.iter().rev().find(|r| r.is_eval() && !r.cases.is_empty())?;
        Some(DatasetKey { solution: run.solution.clone(), dataset: run.dataset() })
    }

    /// Reads the folder again: runs, labels and collected cases.
    pub fn reload(&mut self) {
        self.signature = runs::signature(&self.folder);
        self.runs = runs::read_folder(&self.folder);
        self.sets = crate::history::datasets(&self.runs);
        self.labels = LabelStore::open(&self.folder);
        self.collected = crate::collected::read(&self.folder);
        if self.key.as_ref().is_some_and(|key| !self.sets.iter().any(|(k, _)| k == key)) {
            self.key = None;
        }
        if self.key.is_none() {
            self.key = self.most_recent_set();
        }
        // Positions in `runs` may have shifted.
        self.selected_run = None;
        self.review_run = None;
        self.fields_for = None;
        self.rebuild();
    }

    pub fn open_folder(&mut self, folder: &Path) {
        self.folder = folder.to_path_buf();
        self.key = None;
        self.selected_case = None;
        self.reload();
    }

    fn rebuild(&mut self) {
        self.history = self.key.as_ref().map(|key| History::build(&self.runs, key, self.window));
        self.built_window = self.window;
    }

    fn choose(&mut self, key: DatasetKey) {
        self.key = Some(key);
        self.selected_case = None;
        self.selected_run = None;
        self.review_run = None;
        self.pattern_filter = None;
        self.tag_filter = None;
        self.fields_for = None;
        self.rebuild();
    }

    pub fn history(&self) -> Option<&History> {
        self.history.as_ref()
    }

    pub fn labels(&self) -> &LabelStore {
        &self.labels
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn key(&self) -> Option<&DatasetKey> {
        self.key.as_ref()
    }

    pub fn selected_case(&self) -> Option<&str> {
        self.selected_case.as_deref()
    }

    /// The Review tab's queue for the run it is working on.
    pub fn queue(&self) -> Vec<String> {
        match self.history.as_ref().and_then(|history| self.working_run(history)) {
            Some(run) => self.review_queue(&self.runs, run),
            None => Vec::new(),
        }
    }

    pub fn set_blind(&mut self, blind: bool) {
        self.blind = blind;
    }

    pub fn select(&mut self, case: &str) {
        self.selected_case = Some(case.to_string());
        self.selected_run = None;
    }

    /// Records a verdict on a case's output in a run.
    pub fn label(&mut self, run: usize, case: &str, verdict: Verdict, reason: &str, note: &str) {
        let Some(key) = self.key.clone() else { return };
        let Some(result) = self.runs.get(run).and_then(|r| r.cases.iter().find(|c| c.case == case)) else { return };
        let output = result.output.clone();
        let run_id = self.runs[run].id.clone();
        self.labels.set(&key.solution, &key.dataset, case, &run_id, &output, verdict, reason, note);
    }

    /// The run the Review and Agreement tabs work on: the one chosen, else the set's latest.
    fn working_run(&self, history: &History) -> Option<usize> {
        self.review_run.filter(|&r| history.columns.iter().any(|c| c.run == r)).or_else(|| history.columns.last().map(|c| c.run))
    }

    /// The cases the Review tab steps through, in the run's own order.
    fn review_queue(&self, runs: &[Run], run: usize) -> Vec<String> {
        self.queue_of(runs, run, self.queue)
    }

    fn queue_of(&self, runs: &[Run], run: usize, queue: Queue) -> Vec<String> {
        let Some(key) = &self.key else { return Vec::new() };
        let mut cases: Vec<&EvalCase> = runs[run]
            .cases
            .iter()
            .filter(|c| {
                let label = self.labels.get(&key.solution, &c.case, &c.output);
                match queue {
                    Queue::ToReview => label.is_none(),
                    Queue::Failed => !c.passed,
                    Queue::Disagree => label.and_then(|l| l.verdict.grade()).is_some_and(|grade| grade != c.passed),
                    Queue::All => true,
                }
            })
            .collect();
        // Failures first, unless that order would give the eval's verdict away.
        if !self.blind {
            cases.sort_by_key(|c| c.passed);
        }
        cases.into_iter().map(|c| c.case.clone()).collect()
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::SelectCell { case, run } => {
                self.selected_case = Some(case);
                self.selected_run = run;
                self.show_previous = false;
            }
            Action::Label { run, case, verdict, reason, note, advance } => {
                // Work out where to go next before the queue changes.
                let queue = self.review_queue(&self.runs, run);
                let position = queue.iter().position(|c| c == &case);
                self.label(run, &case, verdict, &reason, &note);
                if advance {
                    let after = self.review_queue(&self.runs, run);
                    let next = match position {
                        // Still queued (filter "All"): step forward. Gone: the next one slid into its place.
                        Some(p) if after.get(p) == Some(&case) => after.get(p + 1).or(after.get(p)),
                        Some(p) => after.get(p).or(after.last()),
                        None => after.first(),
                    };
                    if let Some(next) = next.cloned() {
                        self.selected_case = Some(next);
                    }
                }
                self.fields_for = None;
            }
            Action::Review { case, run } => {
                self.selected_case = Some(case);
                if run.is_some() {
                    self.review_run = run;
                }
                self.queue = Queue::All;
                self.fields_for = None;
                self.tab = Tab::Review;
            }
            Action::Show(tab) => self.tab = tab,
        }
    }

    // ---- top bar -----------------------------------------------------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut open: Option<PathBuf> = None;
        let mut reload = false;
        let mut choose: Option<DatasetKey> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Eval Workbench").strong());
            ui.separator();
            ui.label(RichText::new(display_path(&self.folder)).weak())
                .on_hover_text("The Runboard runs folder. Run files are only read. Your grades are added under labels/ inside it.");
            if ui.button("Open folder…").clicked() {
                open = rfd::FileDialog::new().set_title("Choose a Runboard runs folder").set_directory(&self.folder).pick_folder();
            }
            reload = ui.button("Reload").on_hover_text("Read the folder again. New runs are also picked up automatically within a few seconds.").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("v{VERSION}")).weak());
                ui.separator();
                ui.label(RichText::new(format!("{} outputs graded", self.labels.len())).weak())
                    .on_hover_text(format!("Your grades, across all solutions, in {}", self.labels.folder().display()));
                if let Some(error) = &self.labels.write_error {
                    ui.label(RichText::new("Grades are not being saved").color(BAD)).on_hover_text(error);
                }
            });
        });
        ui.horizontal(|ui| {
            let solutions: Vec<String> = {
                let mut names: Vec<String> = self.sets.iter().map(|(k, _)| k.solution.clone()).collect();
                names.dedup();
                names
            };
            let current = self.key.clone();
            ui.label(RichText::new("Solution").weak());
            egui::ComboBox::from_id_salt("solution")
                .selected_text(current.as_ref().map_or("none", |k| k.solution.as_str()))
                .width(190.0)
                .show_ui(ui, |ui| {
                    for name in &solutions {
                        let chosen = current.as_ref().is_some_and(|k| &k.solution == name);
                        if ui.selectable_label(chosen, name).clicked() && !chosen {
                            // Its set with the most runs.
                            choose = self.sets.iter().filter(|(k, _)| &k.solution == name).max_by_key(|(_, n)| *n).map(|(k, _)| k.clone());
                        }
                    }
                });
            ui.label(RichText::new("Eval set").weak());
            egui::ComboBox::from_id_salt("eval_set")
                .selected_text(current.as_ref().map_or("none", |k| k.dataset.as_str()))
                .width(300.0)
                .show_ui(ui, |ui| {
                    for (key, count) in self.sets.iter().filter(|(k, _)| current.as_ref().is_some_and(|c| c.solution == k.solution)) {
                        let chosen = current.as_ref() == Some(key);
                        if ui.selectable_label(chosen, format!("{}  ({count} runs)", key.dataset)).clicked() && !chosen {
                            choose = Some(key.clone());
                        }
                    }
                })
                .response
                .on_hover_text("Runs are comparable when they report the same solution and the same dataset name.");
            if let Some(history) = &self.history {
                let shown = history.columns.len();
                let total = shown + history.earlier_runs;
                ui.label(RichText::new(format!("{} cases · {total} runs", history.rows.len())).weak());
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Matrix, "Matrix")
                .on_hover_text("Every case against every run: what is stable, what broke, what is flaky.");
            ui.selectable_value(&mut self.tab, Tab::Review, "Review").on_hover_text("Grade outputs yourself, one at a time.");
            ui.selectable_value(&mut self.tab, Tab::Agreement, "Agreement")
                .on_hover_text("Your grades against the eval's: can the eval be trusted?");
            let collected: usize = self.collected.values().map(Vec::len).sum();
            ui.selectable_value(&mut self.tab, Tab::Collected, format!("Collected ({collected})"))
                .on_hover_text("Test cases added from real runs in Runboard, waiting to become part of an eval.");
        });
        if let Some(folder) = open {
            self.open_folder(&folder);
        } else if reload {
            self.reload();
        } else if let Some(key) = choose {
            self.choose(key);
        }
    }

    /// Picks up new or changed run files without being asked.
    fn watch(&mut self, ctx: &egui::Context) {
        if self.last_check.elapsed() >= Duration::from_secs(3) {
            self.last_check = Instant::now();
            if runs::signature(&self.folder) != self.signature {
                let (case, run_id) = (self.selected_case.clone(), self.selected_run.map(|r| self.runs[r].id.clone()));
                let review_id = self.review_run.map(|r| self.runs[r].id.clone());
                self.reload();
                self.selected_case = case;
                self.selected_run = run_id.and_then(|id| self.runs.iter().position(|r| r.id == id));
                self.review_run = review_id.and_then(|id| self.runs.iter().position(|r| r.id == id));
            }
        }
        ctx.request_repaint_after(Duration::from_secs(3));
    }
}

/// A path with the home folder written as `~`.
/// For tables whose rows are clickable. Text in egui can normally be
/// selected with the mouse, which means each piece of text claims the
/// pointer: a row would only take clicks in the gaps between its words.
/// This turns text selection off for what is drawn next in `ui`, so the
/// whole row responds, and returns the setting to hand to
/// [`text_selection_back`] once the table is drawn.
pub fn rows_take_the_pointer(ui: &mut egui::Ui) -> bool {
    std::mem::replace(&mut ui.style_mut().interaction.selectable_labels, false)
}

pub fn text_selection_back(ui: &mut egui::Ui, before: bool) {
    ui.style_mut().interaction.selectable_labels = before;
}

pub fn display_path(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// PASS or FAIL, coloured.
pub fn verdict_text(passed: bool) -> RichText {
    if passed { RichText::new("PASS").color(GOOD).strong() } else { RichText::new("FAIL").color(BAD).strong() }
}

pub fn label_mark(verdict: Verdict) -> RichText {
    match verdict {
        Verdict::Pass => RichText::new("✔").color(GOOD),
        Verdict::Fail => RichText::new("✘").color(BAD),
        Verdict::Unsure => RichText::new("?").color(WARN),
        Verdict::None => RichText::new(""),
    }
}

/// A readout: small label, large value.
pub fn stat(ui: &mut egui::Ui, label: &str, value: &str, colour: Option<Color32>, hover: &str) {
    let response = ui
        .vertical(|ui| {
            ui.label(RichText::new(label).size(11.5).weak());
            let text = RichText::new(value).size(19.0);
            ui.label(match colour {
                Some(colour) => text.color(colour),
                None => text,
            });
        })
        .response;
    if !hover.is_empty() {
        response.on_hover_text(hover);
    }
    ui.add_space(18.0);
}

/// A titled block of text that can be selected and scrolls when long.
pub fn text_block(ui: &mut egui::Ui, salt: &str, title: &str, value: &Value, height: f32) {
    ui.label(RichText::new(title).size(11.5).weak());
    let text = runs::text_of(value);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt(salt).max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            // Columns justify their contents, which stretches the spaces in wrapped text.
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                if text.is_empty() {
                    ui.label(RichText::new("(none)").weak());
                } else {
                    ui.add(egui::Label::new(text).wrap().selectable(true));
                }
            });
        });
    });
}

impl eframe::App for WorkbenchApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.watch(ui.ctx());
        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));

        // Lend the runs and the history out for the frame, so drawing code
        // can read them while it changes the rest of the state.
        let (runs, history) = (std::mem::take(&mut self.runs), self.history.take());
        match (&history, self.tab) {
            (_, Tab::Collected) => self.collected_tab(ui),
            (Some(history), Tab::Matrix) => self.matrix_tab(ui, &runs, history),
            (Some(history), Tab::Review) => self.review_tab(ui, &runs, history),
            (Some(history), Tab::Agreement) => self.agreement_tab(ui, &runs, history),
            (None, _) => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(24.0);
                    ui.heading("No eval runs here yet");
                    ui.add_space(6.0);
                    ui.label(format!("Looked in {}", display_path(&self.folder)));
                    ui.label(
                        "This app reads the run files your projects write for Runboard. Run an eval in one of them \
                         (for example `make eval` in messy_docs_retrieval) and it will appear here within a few seconds.",
                    );
                });
            }
        }
        self.runs = runs;
        self.history = history;
        for action in std::mem::take(&mut self.actions) {
            self.apply(action);
        }
        // The matrix's controls may have changed how many runs to show.
        if self.built_window != self.window {
            self.rebuild();
        }
    }
}
