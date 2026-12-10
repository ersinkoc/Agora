#!/usr/bin/env node
// Checks the project board's done tasks against git: a task counts as done only when its summary (or a commit message) shows the work
// on origin/main. `node scripts/check-done.mjs [--since t-NNNN] [--json FILE] [--md FILE]`, run by an agent of the project: it reads
// the board through that agent's own mesh socket (`AGORA_AGENT_SOCKET`, set for every agent Agora starts), never another agent's.
//
// Each done task gets one verdict:
//   verified   - a commit hash in its summary is on origin/main
//   by-id      - no hash in the summary, but a commit on origin/main names the task id
//   no-change  - its summary says it needed no change (a duplicate, parked, superseded, nothing to fix)
//   missing    - a hash in its summary is not on origin/main (or is no commit at all)
//   unverified - nothing ties it to main
// and flags when its summary itself says something is open: a pending push, a red or failing run, something not run or unverified.
// Exit 0 when every task is verified, by-id or no-change and none is flagged; 1 otherwise; 2 when it cannot read the board.
// Run `git fetch` first: it compares with the local origin/main.
import { spawn, execFileSync, spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const since = opt("--since");
const jsonOut = opt("--json");
const mdOut = opt("--md");
const socket = process.env.AGORA_AGENT_SOCKET;
if (!socket) {
  console.error("check-done: AGORA_AGENT_SOCKET is not set; run it from an agent Agora started (it reads the board as that agent).");
  process.exit(2);
}

// The mesh's MCP server over stdio: initialize, then tools/call.
const mesh = spawn("agora", ["mesh", "stdio", "--socket", socket], { stdio: ["pipe", "pipe", "inherit"] });
const pending = new Map();
createInterface({ input: mesh.stdout }).on("line", (line) => {
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  const done = pending.get(msg.id);
  if (done) {
    pending.delete(msg.id);
    done(msg);
  }
});
let nextId = 1;
const rpc = (method, params) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, (msg) => (msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result)));
    mesh.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  });
const tool = async (name, args) => {
  const result = await rpc("tools/call", { name, arguments: args });
  if (result.isError) throw new Error(`${name}: ${result.content?.[0]?.text}`);
  return result.content.map((c) => c.text);
};

const git = (...a) => spawnSync("git", a, { encoding: "utf8" });
const onMain = new Map();
// true: on origin/main; false: a commit, not on main; null: no such commit.
function hashOnMain(hash) {
  if (onMain.has(hash)) return onMain.get(hash);
  const rev = git("rev-parse", "--verify", "-q", `${hash}^{commit}`);
  let v = null;
  if (rev.status === 0) v = git("merge-base", "--is-ancestor", rev.stdout.trim(), "origin/main").status === 0;
  onMain.set(hash, v);
  return v;
}

const NO_CHANGE = /duplicate|superseded|obsolete|already (?:on main|done|fixed|landed)|no longer needed|moot|not needed|nothing to (?:do|fix)|no production change|closed with no work/i;
// Read per sentence. A red that the same sentence turns green (a red-first proof, a failure reproduced before the fix) is no flag.
const FLAGS = [
  ["pending-push", /pending push|not (?:yet )?pushed|after the push|push(?:es)? later/i],
  ["red", /completed red|exit ?101|went red|\bRED\b|\b[1-9]\d* failed\b/],
  ["not-run", /\bnot run\b|was not run|wasn't run|could not run|couldn't run/i],
  ["unverified", /\bunverified\b|not verified/i],
];
const TURNED_GREEN = /then green|then pass|green after|before the fix|red[- ]first|red twice|reproduced|→ green|-> green|proof/i;
const flagsOf = (summary) =>
  FLAGS.filter(([name, re]) =>
    summary.split(/(?<=[.;])\s+/).some((s) => re.test(s) && !(name === "red" && TURNED_GREEN.test(s))),
  ).map(([name]) => name);

try {
  await rpc("initialize", { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "check-done", version: "1" } });
  mesh.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
  const tasks = new Map();
  let before;
  for (;;) {
    const page = await tool("task_list", before ? { status: "done", before } : { status: "done" });
    for (const t of JSON.parse(page[0])) tasks.set(t.task_id, t);
    before = page[1] ? JSON.parse(page[1]).next_before : undefined;
    if (!before) break;
  }
  mesh.stdin.end();
  mesh.kill();

  const log = execFileSync("git", ["log", "origin/main", "--format=%H %B"], { encoding: "utf8", maxBuffer: 1 << 30 });
  const idNum = (id) => Number(id.replace(/^\D+/, "")) || 0;
  const rows = [];
  for (const t of tasks.values()) {
    if (since && idNum(t.task_id) < idNum(since)) continue;
    const summary = t.summary ?? "";
    const hashes = [...new Set(summary.match(/\b[0-9a-f]{7,40}\b/g) ?? [])].filter((h) => /[a-f]/.test(h) && /\d/.test(h));
    const found = hashes.map((h) => [h, hashOnMain(h)]);
    let verdict;
    if (found.some(([, v]) => v === true)) verdict = "verified";
    else if (new RegExp(`\\b${t.task_id}\\b`).test(log)) verdict = "by-id";
    else if (NO_CHANGE.test(summary)) verdict = "no-change";
    else if (found.length) verdict = "missing";
    else verdict = "unverified";
    const flags = flagsOf(summary);
    rows.push({
      task_id: t.task_id,
      title: t.title,
      owner: t.owner ?? "",
      verdict,
      flags,
      on_main: found.filter(([, v]) => v === true).map(([h]) => h),
      not_on_main: found.filter(([, v]) => v !== true).map(([h]) => h),
      summary,
    });
  }
  rows.sort((a, b) => idNum(b.task_id) - idNum(a.task_id));
  const count = (v) => rows.filter((r) => r.verdict === v).length;
  const totals = {
    done: rows.length,
    verified: count("verified"),
    by_id: count("by-id"),
    no_change: count("no-change"),
    missing: count("missing"),
    unverified: count("unverified"),
    flagged: rows.filter((r) => r.flags.length).length,
  };
  const main = git("rev-parse", "--short", "origin/main").stdout.trim();
  const report = { checked_at: new Date().toISOString(), origin_main: main, totals, tasks: rows };
  if (jsonOut) writeFileSync(jsonOut, JSON.stringify(report, null, 2));
  const bad = rows.filter((r) => r.verdict === "missing" || r.verdict === "unverified" || r.flags.length);
  const lines = [
    `# Done tasks against origin/main (${main}), ${report.checked_at}`,
    "",
    `${totals.done} done: ${totals.verified} verified, ${totals.by_id} by id, ${totals.no_change} no change, ` +
      `${totals.missing} missing, ${totals.unverified} unverified; ${totals.flagged} flagged.`,
    "",
    ...bad.map((r) => `- ${r.task_id} [${[r.verdict, ...r.flags].join(", ")}] ${r.title} (${r.owner})`),
  ];
  if (mdOut) writeFileSync(mdOut, lines.join("\n") + "\n");
  console.log(lines.join("\n"));
  process.exit(bad.length ? 1 : 0);
} catch (e) {
  console.error(`check-done: ${e.message}`);
  mesh.kill();
  process.exit(2);
}
