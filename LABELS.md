# Grades file format, version 1

Where Eval Workbench keeps the grades you give in the Review tab, written so
another program (a solution's own eval, a judge check) can read them.

The key words MUST, SHOULD and MAY are used as in RFC 2119.

## 1. Where

    <runs folder>/labels/<solution>.jsonl

`<runs folder>` is the Runboard runs folder (`~/.runboard/runs`, or
`RUNBOARD_DIR`). There is one file per solution. Characters in the solution
name other than letters, digits, `-`, `_` and `.` are written as `_` in the
file name; the `solution` field inside holds the real name.

The file is UTF-8 JSON Lines and append-only: one complete JSON object per
line, each written with a single write call, nothing ever rewritten. It is
the same discipline as Runboard's run files, so a reader can follow it while
it grows. Runboard itself ignores this folder.

## 2. A line

| Field | Type | Required | Meaning |
|---|---|---|---|
| `v` | integer | yes | Format version: `1`. |
| `ts` | string | yes | When the grade was given, RFC 3339 UTC. |
| `solution` | string | yes | The solution whose output was graded, as in its runs' `run.start`. |
| `case` | string | yes | The eval case id, as in `eval.case`. |
| `output_hash` | string | yes | Which output was graded (section 3). |
| `verdict` | string | yes | `"pass"`, `"fail"`, `"unsure"`, or `"none"` to withdraw. |
| `reason` | string | no | A short name for what was wrong or right, at most 80 characters. Reused, so grades group by it. |
| `note` | string | no | Anything longer. |
| `dataset` | string | no | The eval set it was graded in. Informational. |
| `run` | string | no | The run it was graded in. Informational. |

```json
{"v":1,"ts":"2026-12-22T18:04:11Z","solution":"docs-retrieval","dataset":"golden-v1 answers hybrid","case":"torque-current","output_hash":"9c1f0a7be2d44a10","run":"20261222-170513-bde7","verdict":"fail","reason":"wrong value","note":"Quoted the withdrawn bulletin."}
```

## 3. What a grade applies to

A grade belongs to one output of one case: the key is
(`solution`, `case`, `output_hash`).

- The last line for a key wins.
- A line with `"verdict":"none"` withdraws the grade for its key.
- `"unsure"` means a person looked and could not decide. It counts as
  reviewed and MUST NOT be counted as a pass or a fail.
- `dataset` and `run` are not part of the key. If two eval sets of one
  solution produce the same output for the same case id, they share the grade.

Because the key includes the output, a grade carries over to any later run
that produces the same output, and does not apply when the output changes.
That is the point: a grade on an old answer says nothing about a new one.

### `output_hash`

16 lowercase hex digits: the 64-bit FNV-1a hash of the output's text, as
UTF-8 bytes.

- If the `output` of the `eval.case` event is a JSON string, the text is the
  string itself.
- If it is absent or null, the text is empty.
- Otherwise the text is the JSON value with object keys sorted, no spaces
  between tokens, and non-ASCII characters written as themselves.

```python
import json

def output_hash(output):
    if output is None:
        text = ""
    elif isinstance(output, str):
        text = output
    else:
        text = json.dumps(output, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    h = 0xcbf29ce484222325
    for byte in text.encode("utf-8"):
        h = ((h ^ byte) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"
```

`output_hash("a")` is `af63dc4c8601ec8c`. One caution: languages print some
floating-point numbers differently (`1.0` against `1`, exponent forms), so
for outputs containing such numbers a hash computed elsewhere may not match
the one in the file. Outputs that are text, or objects of text, integers and
booleans, are safe.

## 4. Rules for readers

A reader MUST:

- Skip a line that is not valid JSON or lacks a required field, and keep reading.
- Ignore fields it does not recognise.
- Not treat an incomplete final line as an error; the writer may be mid-write.
- Skip lines with a `v` higher than it supports.

## 5. Reading the standing grades

```python
import json
from pathlib import Path

def standing_grades(runs_folder, solution_file):
    """{(solution, case, output_hash): line} for every grade still in force."""
    grades = {}
    path = Path(runs_folder) / "labels" / solution_file
    for line in path.read_text(encoding="utf-8").splitlines():
        try:
            row = json.loads(line)
            key = (row["solution"], row["case"], row["output_hash"])
            verdict = row["verdict"]
        except (ValueError, KeyError):
            continue
        if row.get("v", 1) > 1:
            continue
        if verdict == "none":
            grades.pop(key, None)
        else:
            grades[key] = row
    return grades
```

## 6. Versioning

Adding optional fields does not change `v`. A change an existing reader
would misread (a different hash, a different meaning for a verdict) is
version 2.
