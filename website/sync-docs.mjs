// English drives the site. Reuse unchanged Turkish sections and paragraphs.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { topics, source, sourcePath } from "./doc-sources.mjs";
import { documentation, structure } from "./docs.mjs";

const digest = (text) =>
  createHash("sha256").update(text).digest("hex").slice(0, 24);
const manifest = "translations/sync.json";
const key = (section) => digest(section.title);
const bodyKey = (section) => digest(section.body);

// Ignore headings and paragraph breaks within fenced examples.
export function sections(text) {
  const result = [];
  let fence = null;
  for (const line of text.split("\n")) {
    const mark = line.match(/^\s*(`{3,}|~{3,})/);
    if (!fence && /^#{1,6}\s/.test(line))
      result.push({ title: line, lines: [] });
    else if (result.length) result.at(-1).lines.push(line);
    else if (line.trim())
      throw Error("Document must start with a Markdown heading");
    if (mark) {
      if (!fence) fence = mark[1];
      else if (line.trim().startsWith(fence) && /^([`]+|~+)$/.test(line.trim()))
        fence = null;
    }
  }
  if (fence) throw Error("Unclosed code fence");
  return result.map(({ title, lines }) => ({
    title,
    body: lines.join("\n").trimEnd().replace(/^\n+/, ""),
  }));
}
function parts(s) {
  // Keep separators from the English source. A table row or a fenced block is
  // its own unit so a single edit doesn't regenerate a whole reference table.
  const units = [];
  let fence = null,
    gap = "",
    current = [];
  function flush() {
    if (!current.length) return;
    units.push({ gap, text: current.join("\n") });
    gap = "\n";
    current = [];
  }
  for (const line of s.split("\n")) {
    const marker = line.match(/^\s*(`{3,}|~{3,})/);
    if (fence) {
      current.push(line);
      if (line.trim().startsWith(fence) && /^(`+|~+)$/.test(line.trim())) {
        flush();
        fence = null;
      }
    } else if (marker) {
      flush();
      fence = marker[1];
      current.push(line);
    } else if (!line.trim()) {
      flush();
      gap += "\n";
    } else if (/^\s*\|/.test(line)) {
      flush();
      current.push(line);
      flush();
    } else {
      if (/^\s*(?:[-*+] |\d+\. )/.test(line)) flush();
      current.push(line);
    }
  }
  flush();
  return units;
}
export function snapshot(enText, trText) {
  const en = sections(enText),
    tr = sections(trText);
  if (!en.length || en.length !== tr.length) throw Error("Unpaired headings");
  return en.map((s, i) => {
    const a = parts(s.body),
      b = parts(tr[i].body);
    const record = {
      en: key(s),
      body: bodyKey(s),
      tr: key(tr[i]),
      translated: bodyKey(tr[i]),
    };
    if (a.length > 1 && a.length === b.length)
      record.parts = a.map((p, j) => digest(p.text) + ":" + digest(b[j].text));
    return record;
  });
}
const assemble = (ss) =>
  ss.map((s) => s.title + (s.body ? "\n\n" + s.body : "")).join("\n\n");
function matches(records, sourceSections) {
  // Reserve exact headings first so an insertion cannot steal the next translation.
  const available = new Set(records.keys());
  const order = sourceSections.map((s) => {
    const same = [...available].filter((i) => records[i].en === key(s));
    const found = same.find((i) => records[i].body === bodyKey(s)) ?? same[0];
    available.delete(found);
    return found;
  });
  return order.map((idx, i) => {
    if (idx !== undefined) return idx;
    const renamed = [...available].find(
      (j) => records[j].body === bodyKey(sourceSections[i]),
    );
    available.delete(renamed);
    return renamed;
  });
}
function reuseParagraphs(before, body, tr, translate) {
  const old = parts(tr);
  const edited = digest(tr) !== before.translated;
  if (!before.parts || before.parts.length !== old.length)
    return edited ? tr : translate(body);
  const available = before.parts.map((pair) => pair.split(":"));
  const fresh = parts(body);
  return fresh
    .map(({ gap, text }, i) => {
      const hash = digest(text);
      const index = available.findIndex((pair) => pair?.[0] === hash);
      if (index !== -1) {
        available[index] = null;
        return gap + old[index].text;
      }
      if (
        edited &&
        fresh.length === old.length &&
        digest(old[i].text) !== before.parts[i].split(":")[1]
      )
        return gap + old[i].text;
      return gap + translate(text);
    })
    .join("");
}

export function update(enText, trText, prior, translate) {
  const en = sections(enText),
    tr = sections(trText);
  if (!prior || !trText) return trText || translate(enText);
  const order = matches(prior, en);
  const unchanged =
    en.length === prior.length &&
    en.every((s, i) => key(s) === prior[i].en && bodyKey(s) === prior[i].body);
  if (unchanged) return trText;
  // An author can supply both editions in one change, including new headings.
  if (tr.length !== prior.length) {
    if (tr.length === en.length) return trText;
    throw Error(
      "Concurrent heading edits in both languages need matching sections",
    );
  }
  return assemble(
    en.map((s, i) => {
      const j = order[i];
      if (j === undefined)
        return { title: translate(s.title), body: translate(s.body) };
      const saved = prior[j],
        existing = tr[j];
      return {
        title:
          key(s) === saved.en || key(existing) !== saved.tr
            ? existing.title
            : translate(s.title),
        body:
          bodyKey(s) === saved.body
            ? existing.body
            : reuseParagraphs(saved, s.body, existing.body, translate),
      };
    }),
  );
}

function run() {
  const baseline = JSON.parse(readFileSync(manifest, "utf8"));
  const next = {},
    queue = new Set(),
    pending = [];
  const files = topics();
  for (const file of files) {
    const path = sourcePath(file, "tr");
    const en = source(file, "en"),
      tr = existsSync(path) ? source(file, "tr") : "";
    const plan = (fn) =>
      update(en, tr, baseline[file], (s) => (s ? fn(s) : ""));
    plan((s) => {
      queue.add(s);
      return s;
    });
    pending.push({ file, path, en, tr, plan });
  }
  if (process.argv.includes("--plan")) {
    console.log("Translation units:", queue.size);
    if (process.env.GITHUB_OUTPUT)
      writeFileSync(
        process.env.GITHUB_OUTPUT,
        "needed=" + Boolean(queue.size) + "\n",
        { flag: "a" },
      );
    return;
  }
  const translations = new Map();
  if (queue.size) {
    const python = process.env.SITE_PYTHON || "python3";
    const result = spawnSync(python, ["-X", "utf8", "translate.py"], {
      input: JSON.stringify([...queue]),
      encoding: "utf8",
      maxBuffer: 32 * 1024 * 1024,
      stdio: ["pipe", "pipe", "inherit"],
    });
    if (result.error) throw result.error;
    if (result.status !== 0) throw Error("Translation failed");
    const values = JSON.parse(result.stdout);
    if (
      values.length !== queue.size ||
      values.some((v) => typeof v !== "string" || !v.trim())
    )
      throw Error("Incomplete translation");
    Array.from(queue).forEach((s, i) => {
      if (JSON.stringify(structure(s)) !== JSON.stringify(structure(values[i])))
        throw Error(
          "Translation changed protected Markdown in unit " + digest(s),
        );
      translations.set(s, values[i]);
    });
  }
  const changes = new Map();
  for (const { file, path, en, tr, plan } of pending) {
    const result = plan((s) => translations.get(s));
    next[file] = snapshot(en, result);
    if (result !== tr) changes.set(file, result);
  }
  // Validate the entire candidate in memory before changing any translation.
  const words = Object.fromEntries(
    readFileSync("locales/en/site.ftl", "utf8")
      .trim()
      .split(/\r?\n/)
      .map((line) => line.split(" = ")),
  );
  documentation(words, "https://github.com/ersinkoc/Agora", changes);
  for (const [file, value] of changes) {
    const path = sourcePath(file, "tr");
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, value + "\n");
  }
  const json = JSON.stringify(next, null, 2) + "\n";
  if (json !== readFileSync(manifest, "utf8").replaceAll("\r", ""))
    writeFileSync(manifest, json);
  console.log(
    "Checked",
    files.length,
    "topics, translated",
    queue.size,
    "units in",
    changes.size,
    "files",
  );
}
if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  process.chdir(fileURLToPath(new URL(".", import.meta.url)));
  run();
}
