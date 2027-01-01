// Don't open a console window alongside the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use eval_workbench::app::{Config, Tab, WorkbenchApp};

const USAGE: &str = "\
Usage: eval-workbench [RUNS_FOLDER] [--solution NAME] [--set NAME] [--case ID]
                      [--tab matrix|review|agreement|collected]

  RUNS_FOLDER      the Runboard runs folder to read.
                   Default: $RUNBOARD_DIR, then ~/.runboard/runs.
  --solution NAME  open this solution's evals
  --set NAME       open this eval set (the dataset name its runs report)
  --case ID        select this case
  --tab NAME       the tab to start on
";

fn config() -> Result<Config, String> {
    let mut config = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Err(String::new()),
            "--solution" => config.solution = Some(value("--solution")?),
            "--set" => config.set = Some(value("--set")?),
            "--case" => config.case = Some(value("--case")?),
            "--tab" => {
                let name = value("--tab")?;
                config.tab = Some(Tab::from_name(&name).ok_or(format!("unknown tab {name:?}"))?);
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            path => config.runs_folder = Some(PathBuf::from(path)),
        }
    }
    Ok(config)
}

/// The app icon, embedded in the binary so it shows in the Dock while running.
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")).expect("assets/icon-256.png is a valid PNG")
}

fn main() -> eframe::Result {
    let config = match config() {
        Ok(config) => config,
        Err(problem) => {
            if !problem.is_empty() {
                eprintln!("{problem}\n");
            }
            eprint!("{USAGE}");
            std::process::exit(if problem.is_empty() { 0 } else { 2 });
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Eval Workbench")
            .with_icon(app_icon())
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Eval Workbench",
        options,
        Box::new(move |cc| {
            industrial_egui_theme::apply(&cc.egui_ctx);
            Ok(Box::new(WorkbenchApp::new(config)))
        }),
    )
}
