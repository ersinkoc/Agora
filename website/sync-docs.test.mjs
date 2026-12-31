import test from "node:test";
import assert from "node:assert/strict";
import { snapshot, update, sections } from "./sync-docs.mjs";
import { structure } from "./docs.mjs";

const english = "# A\n\nOne\n\nTwo\n\n## B\n\nThree";
const turkish = "# Başlık\n\nBir\n\nİki\n\n## Diğer\n\nÜç";
const prior = snapshot(english, turkish);
const never = () =>
  assert.fail("Unchanged text must not be sent to the translator");
test("a second run and Turkish-only edits need no inference", () => {
  assert.equal(update(english, turkish, prior, never), turkish);
  const revised = turkish.replace("Üç", "Elle düzeltildi");
  assert.equal(update(english, revised, prior, never), revised);
});
test("a prose-only edit translates just its paragraph", () => {
  const calls = [];
  const result = update(english.replace("Two", "Four"), turkish, prior, (s) => {
    calls.push(s);
    return "Dört";
  });
  assert.deepEqual(calls, ["Four"]);
  assert.equal(result, turkish.replace("İki", "Dört"));
});
test("manual corrections survive a separate edit in the same section", () => {
  const en = english.replace("Two", "Four");
  const tr = turkish.replace("Bir", "İlk");
  assert.equal(
    update(en, tr, prior, () => "Dört"),
    tr.replace("İki", "Dört"),
  );
  assert.equal(
    update(en, turkish.replace("İki", "Dört"), prior, never),
    turkish.replace("İki", "Dört"),
  );
});
test("insertions, removals and reordered headings follow the English document", () => {
  const changed = "# A\n\nOne\n\nTwo\n\n## C\n\nFour\n\n## B\n\nThree";
  const result = update(
    changed,
    turkish,
    prior,
    (s) => ({ "## C": "## Yeni", Four: "Dört" })[s],
  );
  assert.equal(
    result,
    turkish.replace("## Diğer", "## Yeni\n\nDört\n\n## Diğer"),
  );
  assert.equal(
    update(english, result, snapshot(changed, result), never),
    turkish,
  );
  assert.equal(
    update("# A\n\nOne\n\nTwo", turkish, prior, never),
    "# Başlık\n\nBir\n\nİki",
  );
  const reordering = english + "\n\n## D\n\nFour";
  assert.equal(
    update(
      english.replace("## B\n\nThree", "## D\n\nFour\n\n## B\n\nThree"),
      turkish + "\n\n## Son\n\nDört",
      snapshot(reordering, turkish + "\n\n## Son\n\nDört"),
      never,
    ),
    turkish.replace("## Diğer", "## Son\n\nDört\n\n## Diğer"),
  );
});
test("a renamed heading keeps its existing body", () => {
  assert.equal(
    update(english.replace("## B", "## Details"), turkish, prior, (s) =>
      s === "## Details" ? "## Ayrıntılar" : never(),
    ),
    turkish.replace("## Diğer", "## Ayrıntılar"),
  );
});
test("fences, table rows and unchanged list items remain intact", () => {
  const code = "```sh\n# example\n\nagora status\n```";
  const en =
    "# Page\n\n" +
    code +
    "\n\n| Term | Value |\n| --- | --- |\n| A | One |\n| B | Two |\n\n- End";
  const tr = en
    .replace("# Page", "# Sayfa")
    .replace("One", "Bir")
    .replace("Two", "İki");
  assert.equal(sections(en).length, 1);
  const result = update(
    en.replace("Two", "Four"),
    tr,
    snapshot(en, tr),
    (s) => {
      assert.equal(s, "| B | Four |");
      return "| B | Dört |";
    },
  );
  assert.equal(result, tr.replace("İki", "Dört"));
  assert.deepEqual(structure(en), structure(result));
});
test("new pages are translated, missing Turkish files are rebuilt", () => {
  for (const old of [undefined, prior])
    assert.equal(
      update(english, "", old, (s) => (s === english ? turkish : never())),
      turkish,
    );
  assert.equal(update(english, turkish, undefined, never), turkish);
});
test("the structure check detects changed code, targets and tables", () => {
  for (const s of [
    "`agora status`",
    "[a](a.md)",
    "![alt](img.svg)",
    "```sh\nagora status\n```",
    "| A | B |\n|---|---|\n| 1 | 2 |",
  ])
    assert.notDeepEqual(structure(s), structure("missing"));
});
