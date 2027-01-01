# Eval Workbench

A desktop app for looking after evals over time. It reads the eval runs your
projects already report to [Runboard](../runboard) and answers three
questions Runboard's run-by-run view does not:

- **Which cases are stable, which broke, and which are just noisy?**
- **Would I have graded these outputs the way the eval did?**
- **So can the eval be trusted?**

Written in Rust with [egui](https://github.com/emilk/egui). It needs no
changes to your projects: anything that emits `eval.case` events shows up.

**[Download for macOS](https://github.com/bross1207/eval-workbench/releases/latest)**:
get `Eval-Workbench-<version>.dmg` from the latest release, open it and drag
the app into Applications.

![The Matrix tab: every case of an eval set against its last four runs](docs/matrix.png)

*The Matrix tab on `docs-retrieval`'s judged answer eval: 32 cases down, four
runs across. Eight cases were fixed in the latest run, four changed result
more than once, two fail in every run.*

| | |
|---|---|
| [Run](#run) | first start, options |
| [The four tabs](#the-four-tabs) | what each shows and how to read it |
| [Reading the numbers](#reading-the-numbers) | the range beside a pass rate, and kappa |
| [What your projects need to report](#what-your-projects-need-to-report) | |
| [Where your grades go](#where-your-grades-go) | |
| [How it fits with the other apps](#how-it-fits-with-the-other-apps) | |
| [What it does not do](#what-it-does-not-do) | |

## Run

    cargo run --release

It opens `~/.runboard/runs` and starts on the eval set with the most recent
run. New runs appear within a few seconds of being written. The first build
takes a few minutes.

    cargo run --release -- --solution docs-retrieval --set "golden-v1 answers hybrid"
    cargo run --release -- --tab review
    cargo run --release -- /some/other/runs/folder
    cargo test

| Option | Meaning |
|---|---|
| `RUNS_FOLDER` | The Runboard runs folder to read. Default: `$RUNBOARD_DIR`, then `~/.runboard/runs`. |
| `--solution NAME` | Open this solution's evals. |
| `--set NAME` | Open this eval set: the `dataset` name its runs report. |
| `--case ID` | Select this case. |
| `--tab NAME` | Start on `matrix`, `review`, `agreement` or `collected`. |

## The four tabs

**Solution** and **Eval set** at the top choose what every tab works on. An
eval set is all the runs of one solution that report the same dataset name.

### Matrix

One row per case, one square per run, oldest on the left: green passed, red
failed, a dot where the run did not have the case. A failed case with a
partial score is a paler red.

Each row is named for what its history shows:

| Pattern | Meaning |
|---|---|
| **flaky** | Passed in one run and failed in another that reported the same model, settings and commit. Nothing you changed explains it, so the case measures noise as well as quality. |
| **unstable** | Changed result more than once, across runs with different settings. |
| **broke** | Passed earlier, fails in the latest run. Look at these first. |
| **always fails** | A real gap in the system, or a case that is wrong about the right answer. |
| **fixed** | Failed earlier, passes now. |
| **always passes** | Over many runs, a case that has stopped telling you anything new. |
| **one run** | Nothing to compare yet. |

"Flaky" is only claimed when two runs report the same commit (`git_sha`).
Runs that report no commit are never treated as the same code, and a commit
marked `+changes` means uncommitted edits could also be the cause.

- Click a pattern above the table to filter by it; filter by tag or case id too.
- The bars in the header are each run's pass rate. `=` above a bar means the
  run reported the same settings as the one before it.
- Click a square for that case in that run: input, expected, output, and
  the previous run's output beside it when the two differ.
- The side panel has the pass rate per run with its plausible range, the
  list of runs, what the latest run failed on, and results by tag.

### Review

Grade a run's outputs yourself, one at a time: **Pass**, **Fail** or
**Unsure**, with an optional short reason and note. `P`, `F`, `U` and the
arrow keys work when the cursor is not in a text box.

![The Review tab: one output to grade, with the eval's verdict hidden](docs/review.png)

- **Hide the eval's verdict until I grade** is on by default. Seeing the
  verdict first pulls your grade toward it, and then comparing the two proves
  nothing. While it is on, the queue keeps the run's own order (failures are
  not listed first) and an automated verdict stored inside the output, such
  as docqa's judge result, is held back too.
- A grade belongs to the exact output it was given for. Run the eval again
  and get the same answer: the grade carries over. Get a different answer:
  it needs grading again, and the tab shows what you said about the earlier one.
- Reasons you have used appear as buttons, so the same problem keeps the same name.
- The queue can be: to review, failed by the eval, disagreements, or all.

### Agreement

Your grades against the eval's verdicts on the same outputs.

- **Agreement** with its plausible range, and **kappa**.
- **Too lenient**: the eval passed what you failed. It hides real problems
  and is the number to drive to zero.
- **Too strict**: the eval failed what you passed. Time spent chasing
  answers that were fine.
- The disagreements, each one click from Review; agreement by tag; and your
  reasons for failing outputs with how many of each the eval also caught.

Below about 12 graded outputs the tab says so: treat the numbers as a first
impression. A disagreement can also mean your grade was the wrong one.

### Collected

Test cases added from real runs with Runboard's **Add to eval set**: the
question, what a right answer is, and what the run actually said. This is
how an eval set grows from use. The tab is read-only (Runboard adds them)
and flags cases that say nothing about what a right answer is. They are
candidates until your solution's own eval reads the file and scores them.

## Reading the numbers

**The range beside a pass rate.** "90.6% (76–97%)" means 29 of 32 passed,
and that a different 32 questions could plausibly have given anything from
76% to 97%. It is the 95% Wilson interval, which behaves at small sizes and
at 0% and 100%. When two runs' ranges overlap, the difference between them
may be noise; the Matrix side panel says which case you are in.

**Kappa.** If an eval passes nearly everything and so do you, the two of you
agree most of the time without either looking closely. Cohen's kappa
subtracts that luck: 0 is no better than chance, 1 is perfect. An eval that
passes everything can show 90% agreement and a kappa of 0. Kappa is shown
as – when it cannot be computed: you and the eval each gave every graded
output the same verdict, so there is nothing to tell apart.

## What your projects need to report

Nothing new. The app reads `run.start`, `run.end`, `eval.case` and
`feedback` events in the format of Runboard's `SPEC.md`. It works better
the more of this a project does, all of which the bundled emitters and
`docqa` already do:

| The project reports | So that |
|---|---|
| `attrs.dataset` on eval runs, the same name each time | runs of the same eval line up as one set |
| the same `case` id for the same test each run | rows line up |
| `attrs.git_sha` (the Python emitter adds it) | "flaky" can be told from "you changed something" |
| `attrs.model` and other settings | the same |
| `failures` on failed cases | "what the latest run failed on" has names |
| `input`, `expected`, `output` on each case | there is something to read and grade |

## Where your grades go

`~/.runboard/runs/labels/<solution>.jsonl`: one line appended per grade,
nothing rewritten. [LABELS.md](LABELS.md) is the format, with a few lines of
Python for reading it. Run files are never modified.

## How it fits with the other apps

| App | Answers | Gets its data from |
|---|---|---|
| Runboard | What did this run do, and how did it compare with the last one? | Events the project emits |
| Ollama Dash | How fast is the model, and what is the machine doing? | Ollama, and its own proxy |
| Retrieval Inspector | Why did retrieval return this, and what would change it? | A project's index file |
| Eval Workbench | Are the evals stable, and do they agree with a person? | The same event files as Runboard, plus your grades |

Runboard rates whole runs (Good or Bad on a question someone asked) and
compares one eval run with another. This app works across all the runs of
an eval set, and grades individual eval outputs.

## Layout

| File | What it does |
|---|---|
| `src/main.rs` | Command line, window. |
| `src/runs.rs` | Reads run files, keeping only what evals need. |
| `src/history.rs` | An eval set across its runs: the matrix and the patterns. |
| `src/stats.rs` | Wilson interval, agreement table, kappa. |
| `src/labels.rs` | Your grades: the file, the output hash, what carries over. |
| `src/collected.rs` | Reads the eval sets Runboard collects from runs. |
| `src/app/` | The UI: `mod.rs` (state, top bar), one file per tab. |
| `tests/ui_smoke.rs` | Draws every tab without a window and follows a grade to disk. |
| `LABELS.md` | The grades file format. |

## What it does not do

- **It does not run evals.** It reads what was run. Use each project's own
  command (`make eval`, `python -m qi eval`).
- **It does not edit eval sets.** Adding, changing or retiring cases happens
  in the project's own files and in Runboard.
- **Nothing reads your grades yet except this app.** `docqa`'s judge check
  uses Runboard's run ratings and its own labelled answers, not this file.
  Teaching it to read `labels/` is the natural next step.
- **One grade per output.** Not separate grades for "correct" and
  "grounded", and one grader, so no agreement between people.
- **The blind mode is by convention.** An automated verdict inside an output
  is hidden only if its field is named like one (`judge`, `verdict`, `score`,
  `passed`, `failures`...). A verdict under another name will show.
- **Not yet run on a Mac.** It was built and tested on Linux, and the UI was
  checked under a virtual display against a copy of the run files from
  `~/.runboard/runs`. The two screenshots above are from that, taken
  2026-12-22 with no grades given.

## Ideas to extend

- Have `docqa eval judge` read these grades as more graded answers
- Export graded outputs as judge cases (`eval/judge_cases.jsonl`)
- Separate grades per criterion, to match a judge that grades two things
- A second grader, and agreement between people
- Retire a saturated case, or promote a collected one, from inside the app

## Shared desktop theme

The app uses the Industrial palette and widget style from the shared crate.

The source build uses the local `industrial-egui-theme` crate. Place its source
folder as a sibling of this project (for example, `~/dev/industrial-egui-theme`)
before running Cargo or the macOS bundle script. The compiled app includes
the theme; end users of built binaries do not need the crate. The shared crate
has not yet been published to a registry.
