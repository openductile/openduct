// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What runs around a step's code in the real interpreters: it reads what the step is given from its input, runs the
//! code as the built-in steps do (JavaScript `return`s, Python sets `result`), sends what the code prints to the
//! step's logs, and writes the answer - after a mark only this run knows - as one line of JSON.

/// Python: `run.py` beside the step's `step.py`.
pub(crate) const PYTHON: &str = r#"
import json, os, sys, traceback

def _plain(o):
    import datetime, decimal
    if isinstance(o, (datetime.datetime, datetime.date, datetime.time)):
        return o.isoformat()
    if isinstance(o, decimal.Decimal):
        return str(o)
    if isinstance(o, (set, frozenset, tuple)):
        return list(o)
    if isinstance(o, bytes):
        return o.decode("utf-8", "replace")
    raise TypeError(type(o).__name__ + " is not JSON")

def _shown(error, here):
    if isinstance(error, MemoryError):
        return "the script used more memory than it may: it was stopped"
    told = traceback.TracebackException.from_exception(error)
    told.stack = traceback.StackSummary.from_list([f for f in told.stack if f.filename != here])
    return "".join(told.format()).rstrip()

def _main():
    given = json.loads(sys.stdin.buffer.read() or b"{}")
    mark = given["mark"]
    answer = os.dup(1)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    here = os.path.abspath(__file__)
    with open(os.path.join(os.path.dirname(here), "step.py"), encoding="utf-8") as f:
        source = f.read()
    scope = {"__name__": "__main__", "__builtins__": __builtins__}
    scope.update(given.get("names") or {})
    try:
        try:
            exec(compile(source, "<step>", "exec"), scope)
        except SystemExit as e:
            if e.code not in (None, 0):
                raise
        try:
            text = json.dumps({"result": scope.get("result")}, default=_plain, allow_nan=False)
        except (TypeError, ValueError) as e:
            text = json.dumps({"error": "result cannot be JSON: " + str(e)})
    except BaseException as e:
        text = json.dumps({"error": _shown(e, here)})
    sys.stderr.flush()
    data = (mark + text + "\n").encode("utf-8")
    while data:
        data = data[os.write(answer, data):]
    os._exit(0)

_main()
"#;

/// Node.js: `run.mjs` beside the step's `step.mjs`.
pub(crate) const NODE: &str = r#"
import { readFileSync } from "node:fs";
const given = JSON.parse(readFileSync(0, "utf8") || "{}");
const mark = given.mark;
const answer = process.stdout.write.bind(process.stdout);
const toLogs = process.stderr.write.bind(process.stderr);
process.stdout.write = (chunk, encoding, done) => toLogs(chunk, encoding, done);
for (const [name, value] of Object.entries(given.names ?? {})) globalThis[name] = value;
const here = new URL(".", import.meta.url);
function shown(e) {
  if (!(e instanceof Error)) return String(e);
  const stack = String(e.stack ?? e.message);
  const lines = stack
    .split("\n")
    .filter((l) => !l.includes("run.mjs") && !l.includes("node:internal"))
    .map((l) => l.split(here.href + "step.mjs").join("step").split(here.pathname + "step.mjs").join("step"));
  return lines.join("\n").trim();
}
let text;
try {
  const step = (await import("./step.mjs")).default;
  const result = await step();
  try {
    text = JSON.stringify({ result: result === undefined ? null : result });
  } catch (e) {
    text = JSON.stringify({ error: "the answer cannot be JSON: " + e.message });
  }
} catch (e) {
  text = JSON.stringify({ error: shown(e) });
}
answer(mark + text + "\n", () => process.exit(0));
"#;

/// Whether `line` starts an `import` statement (not `import(`, not `import.meta`).
fn imports(line: &str) -> bool {
    let t = line.trim_start();
    t.strip_prefix("import")
        .is_some_and(|rest| rest.starts_with([' ', '\t', '{', '*', '"', '\'']))
}

/// Whether an import statement ends on `line`: a `from "..."` or a bare `import "..."`.
fn ends_import(line: &str) -> bool {
    let t = line.trim().trim_end_matches(';').trim_end();
    t.ends_with(['"', '\'']) && (t.contains("from") || t.trim_start().starts_with("import"))
}

/// The step's code as a module: its first lines' `import` statements kept at the top, the rest the body of the
/// function the wrapper calls. Each line stays on its own line number, so an error's line is the code's own.
pub(crate) fn node_step(code: &str) -> String {
    let mut hoisted = Vec::new();
    let mut body = Vec::new();
    let mut in_import = false;
    let mut leading = true;
    for line in code.lines() {
        if leading && (in_import || imports(line)) {
            hoisted.push(line.trim().to_owned());
            in_import = !ends_import(line);
            body.push(String::new());
            continue;
        }
        let t = line.trim();
        if !(t.is_empty() || t.starts_with("//")) {
            leading = false;
        }
        body.push(line.to_owned());
    }
    format!(
        "import {{ createRequire as __openductRequire }} from \"node:module\"; const require = \
         __openductRequire(import.meta.url); {} export default async function () {{ {}\n}}\n",
        hoisted.join(" "),
        body.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steps_imports_go_to_the_top_and_its_lines_keep_their_numbers() {
        let made = node_step(
            "import dayjs from 'dayjs';\nimport {\n  a,\n} from \"x\";\n// note\nconst y = import('z');\nreturn dayjs(1);",
        );
        let lines: Vec<&str> = made.lines().collect();
        assert!(
            lines[0].contains("import dayjs from 'dayjs'; import { a, } from \"x\";"),
            "{}",
            lines[0]
        );
        assert!(
            lines[0].ends_with("export default async function () { "),
            "{}",
            lines[0]
        );
        assert_eq!(lines[4], "// note");
        assert_eq!(lines[5], "const y = import('z');");
        assert_eq!(lines[6], "return dayjs(1);");
        let later = node_step("const a = 1;\nimport x from 'x';");
        assert!(
            !later.lines().next().unwrap_or("").contains("import x"),
            "only leading imports are hoisted"
        );
    }
}
