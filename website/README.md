# Site documentation

The Website workflow runs the Turkish sync before building Pages. The English
topics and their Turkish destinations are defined in [doc-sources.mjs](doc-sources.mjs).
New English guides in `docs/guides/` and manual topics in `docs/manual/` are included
automatically. Add other published references to the topic list and the workflow
path filters together.

The synchronizer compares headings and content with the fingerprints in
`translations/sync.json`. It reuses existing Turkish sections and, where the two
versions align, individual paragraphs, table rows and list items. An edit to the
Turkish counterpart in the same change takes precedence. To correct a translation,
edit the Turkish Markdown in its usual location. Leave the fingerprint file to
the synchronizer.

On a translation run, the runner downloads a pinned CTranslate2 conversion of
[OPUS-MT English to Turkish](https://huggingface.co/ooeoeo/opus-mt-tc-big-en-tr-ct2-float16).
It checks the model files against the hashes in `translate.py` and runs inference on
the CPU. There is no translation API key. Markdown checks catch structural errors,
but terminology and meaning may still need editorial corrections.

## Local checks

Run from the repository root with Node 24 and Python 3.12. The sync writes
changed Turkish Markdown and the fingerprint file after validation.

```sh
npm ci --ignore-scripts --prefix website
npm --prefix website test
node website/sync-docs.mjs --plan
```

With changed text, install the translation dependencies in a virtual environment.
Use its Python executable as `SITE_PYTHON`. Set `SITE_MODEL_DIR` to reuse a local
copy of the pinned model. Without changed text, neither is required.

```sh
python3 -m venv .temp_files/site-translator
.temp_files/site-translator/bin/python -m pip install --only-binary=:all: -r website/translation-requirements.txt
SITE_PYTHON=.temp_files/site-translator/bin/python npm --prefix website run sync:tr
```

For the full site, install the web client dependencies, generate the protocol types
with `sh scripts/gen-ts.sh` and run `npm --prefix website run build`. Pages uses
the latest release notes. A local build uses the checked-out changelog by default.

## Publication

A failed translation or invalid bilingual build stops deployment. The last published
site stays online. Correct the source or its Turkish counterpart, or retry a transient
download failure with the Website workflow's manual trigger.

Only the separate save job can push. It applies the validated patch to the allowed
Turkish files and fingerprint file, skips stale inputs, and never force-pushes.
If the repository disallows the bot push, Pages can still publish the validated
build and the next run will try to synchronize again.
