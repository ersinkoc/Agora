import { readFileSync, readdirSync } from "node:fs";

export const index = "guides/README.md";
export const canonical = (path) =>
  path.replace(/-tr\.md$/, ".md").replace("manual/tr/", "manual/");
const read = (path) => readFileSync(path, "utf8").replaceAll("\r", "").trim();
const guideIndex = () =>
  read("../docs/" + index)
    .replace(
      "Your first flow, in Turkish](flow-trial-tr.md)",
      "Your first flow](flow-trial.md)",
    )
    .replace(/^ +\[Türkçe rehber\].*$/m, "")
    .replace(/\n\n11\./, "\n11.");

// The site and synchronizer must agree on both the roster and the text the reader sees.
export function topics() {
  const order = [...guideIndex().matchAll(/\]\(([\w-]+\.md)/g)].map((m) =>
    canonical("guides/" + m[1]),
  );
  const markdown = (folder) =>
    readdirSync("../docs/" + folder)
      .filter((name) => name.endsWith(".md") && !name.endsWith("-tr.md"))
      .sort()
      .map((name) => folder + "/" + name);
  return [
    ...new Set([
      index,
      "getting-started.md",
      ...order,
      ...markdown("guides"),
      ...markdown("manual"),
      "design/backup-restore.md",
      "specs/mesh-tools.md",
      "skills/agora-mesh/SKILL.md",
      "security/threat-model.md",
      "adr/0190-a-host-protocol-for-terminal-agents.md",
    ]),
  ];
}

export function sourcePath(file, lang) {
  if (lang === "en" && file !== "guides/flow-trial.md")
    return "../docs/" + file;
  if (lang === "tr" && file.startsWith("manual/"))
    return "../docs/" + file.replace("manual/", "manual/tr/");
  if (
    lang === "tr" &&
    ["guides/flow-trial.md", "guides/hub-operations.md"].includes(file)
  )
    return "../docs/" + file.replace(".md", "-tr.md");
  return "translations/" + lang + "/" + file;
}

export function source(file, lang) {
  let text =
    file === index && lang === "en"
      ? guideIndex()
      : read(sourcePath(file, lang));
  if (file === "guides/flow-trial.md" && lang === "tr")
    text = text.replace(" (Türkçe)", "");
  return text
    .replace(/^---\n[\s\S]*?\n---\n/, "")
    .trim()
    .replaceAll("Gemini CLI", "Antigravity")
    .replace(
      "agents only), same_workspace, working",
      "agents only), `same_workspace, working",
    );
}
