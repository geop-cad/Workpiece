// Builds every example's part files again in the browser's build of the kernel (the
// application's workpiece.js and workpiece_bg.wasm, as hosts/website/frontend/app/build.sh wrote them), and
// holds what they build to against what the command line built them to on the desktop, as
// examples/build_all.py keeps it in examples/built.json: the same steps, none failed, the same
// volumes, the same faces and edges, the same drawing problems. A part must build in the
// browser as it does on the desktop, so a difference is an error (the site's CI runs this
// before a deploy).
//
//   node examples/wasm_check.mjs [app dir, default hosts/website/frontend/app/dist] [example names...]
//
// The files are built side by side, in as many processes as there are processors (at most
// four: a large assembly takes over 2 GB; WORKPIECE_CHECK_JOBS says another number).
//
// Needs Node 20 or later; nothing else.
import { fork } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const [appDir = join(HERE, "..", "website", "app", "dist"), ...only] = process.argv.slice(2);
// (build.sh names the two by their contents: workpiece-<hash>.js, workpiece_bg-<hash>.wasm.)
const named = (pattern) => {
  const found = readdirSync(appDir).filter((f) => pattern.test(f));
  if (found.length !== 1) throw new Error(`${appDir} has ${found.length} files like ${pattern}: build it with hosts/website/frontend/app/build.sh`);
  return join(appDir, found[0]);
};
const built = JSON.parse(readFileSync(join(HERE, "built.json"), "utf8"));
const listed = JSON.parse(readFileSync(join(HERE, "index.json"), "utf8")).examples.map((e) => e.name);
const names = only.length ? only : listed;

// What a `--report` says a file built to: as build_all.py's summary().
function summary(report) {
  const bodies = report.bodies.map((b) => [b.name, b.faces.length, b.edges.length]);
  for (const placed of report.placed) {
    for (const b of placed.bodies) bodies.push([`${placed.name}/${b.name}`, b.faces.length, b.edges.length]);
  }
  return {
    steps: report.steps.length,
    failed: report.failed_steps,
    volumes: Object.fromEntries(report.masses.map((m) => [m.name, m.volume])),
    bodies,
    drawing_problems: report.drawings.reduce((n, d) => n + d.inventory.problems.length, 0),
  };
}

// How `got` differs from `want`, in words; empty if it does not.
function differences(got, want) {
  const said = [];
  for (const key of ["steps", "failed", "drawing_problems"]) {
    if (got[key] !== want[key]) said.push(`${key} ${got[key]}, on the desktop ${want[key]}`);
  }
  for (const [name, volume] of Object.entries(want.volumes)) {
    const v = got.volumes[name];
    if (v === undefined || Math.abs(v - volume) > 1e-9 * Math.max(Math.abs(volume), 1)) {
      said.push(`volume of ${name} ${v}, on the desktop ${volume}`);
    }
  }
  if (JSON.stringify(got.bodies) !== JSON.stringify(want.bodies)) {
    said.push(`bodies (name, faces, edges) ${JSON.stringify(got.bodies)}, on the desktop ${JSON.stringify(want.bodies)}`);
  }
  return said;
}

// (A process whose kernel broke can run nothing more.)
let broke = false;

// Builds `file` of the example `name`, and says what it came to; whether as on the desktop.
function check(kernel, name, file, say) {
  const expected = built[name][file];
  const folder = join(HERE, name);
  const files = {};
  for (const f of readdirSync(folder)) if (/\.(wpc|step|stp)$/i.test(f)) files[f] = readFileSync(join(folder, f));
  const t = Date.now();
  let said;
  try {
    const done = kernel.workpieceCommand(["report", file, "--report", "wasm-check.json"], files);
    const json = done.written["wasm-check.json"];
    said = json
      ? differences(summary(JSON.parse(Buffer.from(json).toString("utf8"))), expected)
      : [`no report: ${done.stderr.trim()}`];
    for (const line of done.stdout.split("\n")) if (line.startsWith("FAILED")) said.push(line);
  } catch (e) {
    // (A panic ends the instance: what it said, and nothing after it can run.)
    broke = true;
    say(`${name}/${file}: the kernel broke: ${kernel.workpiecePanic() ?? e}`);
    return false;
  }
  const seconds = ((Date.now() - t) / 1000).toFixed(1);
  if (said.length) say(`${name}/${file}: DIFFERS from the desktop (${seconds} s)\n  ${said.join("\n  ")}`);
  else say(`${name}/${file}: ${expected.steps} steps ok, as on the desktop (${seconds} s)`);
  return !said.length;
}

if (process.send) {
  // One of the processes: a file at a time, as it is told.
  const kernel = await import(pathToFileURL(named(/^workpiece(-[0-9a-f]+)?\.js$/)).href);
  kernel.initSync({ module: readFileSync(named(/^workpiece_bg(-[0-9a-f]+)?\.wasm$/)) });
  kernel.workpieceKernelStart();
  process.on("message", ([name, file]) => {
    const said = [];
    const good = check(kernel, name, file, (line) => said.push(line));
    // (Where it broke, another takes its place.)
    process.send({ said, good, broke });
  });
  process.send({ ready: true });
} else {
  const started = Date.now();
  let bad = 0;
  let waiting = [];
  for (const name of names) {
    if (built[name]) {
      waiting.push(...Object.keys(built[name]).map((file) => [name, file]));
    } else {
      console.log(`${name}: not in built.json: run python3 examples/build_all.py ${name}`);
      bad++;
    }
  }
  // (Those with the most faces first, so that none is left to run alone at the end.)
  const faces = ([name, file]) => built[name][file].bodies.reduce((n, [, f]) => n + f, 0);
  waiting = waiting.map((w) => [w, faces(w)]).sort((a, b) => b[1] - a[1]).map(([w]) => w);
  const lane = () =>
    new Promise((done) => {
      const child = fork(fileURLToPath(import.meta.url), process.argv.slice(2));
      let at = null;
      let over = false;
      const end = (next) => {
        if (over) return;
        over = true;
        child.kill();
        done(next);
      };
      child.on("message", (m) => {
        if (m.said) {
          for (const line of m.said) console.log(line);
          if (!m.good) bad++;
          at = null;
          if (m.broke) return end(waiting.length ? lane() : undefined);
        }
        if (!waiting.length) return end();
        at = waiting.shift();
        child.send(at);
      });
      child.on("exit", (code, signal) => {
        if (over) return;
        bad++;
        console.log(`${at?.join("/") ?? "the kernel"}: the process ended (${signal ?? code})`);
        end(at && waiting.length ? lane() : undefined);
      });
    });
  const jobs = Number(process.env.WORKPIECE_CHECK_JOBS) || Math.min(4, availableParallelism());
  await Promise.all(Array.from({ length: Math.min(jobs, waiting.length) }, lane));
  if (waiting.length) {
    bad += waiting.length;
    console.log(`not checked: ${waiting.map((w) => w.join("/")).join(", ")}`);
  }
  console.log(`${names.length} examples, ${bad} not as on the desktop, ${((Date.now() - started) / 1000).toFixed(1)} s`);
  process.exit(bad ? 1 : 0);
}
