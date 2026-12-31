"""Translate changed Markdown on the runner. Only model downloads use the network."""

import hashlib
import json
import os
import re
import shutil
import sys
import time
import urllib.request
from functools import lru_cache
from pathlib import Path

MODEL = "ooeoeo/opus-mt-tc-big-en-tr-ct2-float16"
REVISION = "4729dd2c625df6a5782d0a2225a36b14d52925b0"
FILES = {
    "config.json": "8f6496adfc930cbfecbe8281112197705c488fab47d34b4829b06d7f478909af",
    "shared_vocabulary.json": "19bb107d0d72fde62e5c28378da7eb1bb379a2203b9957890618d3df18ba2bb3",
    "source.spm": "180d3f94ddfee5585d78b702290ded0f4f9bd40f299349c8383b32a579fefad4",
    "target.spm": "cd0c475692178b6c626aadaef01bd8f98d8053946938e4e67005fc1e4811d797",
    "model.bin": "98f9d6fb3d59f18e66ed87f26c9ef37ee0d7c00f1185402523089452497adae5",
}


@lru_cache(maxsize=1)
def engine():
    import ctranslate2
    import sentencepiece

    folder = Path(
        os.environ.get(
            "SITE_MODEL_DIR", Path.home() / ".cache" / "agora-site" / REVISION
        )
    )
    folder.mkdir(parents=True, exist_ok=True)
    for name, expected in FILES.items():
        path = folder / name
        if path.exists():
            with path.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() == expected:
                    continue
        url = f"https://huggingface.co/{MODEL}/resolve/{REVISION}/{name}"
        tmp = path.with_suffix(".partial")
        for attempt in range(3):
            try:
                with (
                    urllib.request.urlopen(url, timeout=120) as response,
                    tmp.open("wb") as stream,
                ):
                    shutil.copyfileobj(response, stream)
                with tmp.open("rb") as stream:
                    if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
                        raise ValueError(f"Unexpected model download: {name}")
                tmp.replace(path)
                break
            except (OSError, ValueError):
                if attempt == 2:
                    raise
                time.sleep(2**attempt)
    return (
        ctranslate2.Translator(
            str(folder), device="cpu", compute_type="int8", intra_threads=2
        ),
        sentencepiece.SentencePieceProcessor(model_file=str(folder / "source.spm")),
        sentencepiece.SentencePieceProcessor(model_file=str(folder / "target.spm")),
    )


def labels(lang):
    items = {}
    for path in sorted(Path("../locales", lang).glob("*.ftl")):
        for line in path.read_text(encoding="utf-8").splitlines():
            match = re.fullmatch(r"([\w-]+) = ([^{}]+)", line)
            if match:
                items[match[1]] = match[2].strip()
    return items


english, turkish = labels("en"), labels("tr")
ui = {s: turkish[k] for k, s in english.items() if k in turkish and len(s) > 1}
ui.update(
    {
        "Agent": "Ajan",
        "Agents": "Ajanlar",
        "Machine": "Makine",
        "Machines": "Makineler",
        "Project": "Proje",
        "Projects": "Projeler",
        "Usage": "Kullanım",
        "Team chat": "Ekip sohbeti",
        "Tasks": "Görevler",
        "Settings": "Ayarlar",
        "Shell": "Shell",
        "Home": "Ana sayfa",
        "Start an agent": "Ajan başlat",
        "Add a machine": "Makine ekle",
        "Task board": "Görev panosu",
    }
)

# Keep the destination and translate the visible label. Command arguments, file
# names in code, URLs, cross-references, and brand names are restored verbatim.
PROTECTED = re.compile(
    r"``.+?``|`[^`]+`|!?\[(?:[^\]]|\](?!\())+?\]\((?:[^()]|\([^()]*\))*\)"
    r"|\*\*[^*]+?\*\*|https?://\S+|<[^<>]+>|\\\|"
    r"|X\d{2,}|\b(?:ADR-\d+|t-\d+|[A-Z]\d+[a-z]?|[A-Za-z]\w*_\w+|v?\d+(?:\.\d+)+|"
    r"Agora Wing|Agora|WrongStack|Antigravity|Claude Code|Codex|GitHub|OpenCode|PowerShell|Tailscale|MCP|SSH)\b"
)
SLOT = re.compile(r"X[0-9]{2,}")
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")
LEADER = re.compile(r"^\s*(?:#{1,6} |(?:[-*+]|\d+[.)]) +|> ?)")
WORD = re.compile("[a-zA-Z]{2,}")


@lru_cache(maxsize=8192)
def infer(text):
    if not WORD.search(text) or re.fullmatch(r"[\dA-Z_./:-]+", text):
        return text
    if text in ui:
        return ui[text]
    translator, src, tgt = engine()
    tokens = src.encode(text, out_type=str)
    if len(tokens) > 200:
        # Split before inference, never allow the model to silently truncate input.
        cuts = [m.start() for m in re.finditer(" ", text)]
        if not cuts:
            return text
        at = min(
            cuts,
            key=lambda i: (
                abs(i - len(text) // 2) - (60 if text[i - 1] in ".;?!" else 0)
            ),
        )
        return infer(text[:at]) + " " + infer(text[at + 1 :])
    result = translator.translate_batch(
        [tokens + ["</s>"]],
        beam_size=3,
        max_decoding_length=420,
        repetition_penalty=1.05,
    )[0]
    output = tgt.decode(result.hypotheses[0]).strip()
    if (
        not output
        or len(result.hypotheses[0]) >= 419
        or "⁇" in output
        or re.search(r"(.{10,60})\1{2}", output)
    ):
        raise ValueError("Incomplete translation. Supply a reviewed Turkish passage.")
    return output


def prose(text):
    stripped = text.strip()
    if not stripped or not WORD.search(stripped):
        return text
    values = []

    def protect(match):
        value = match[0]
        if value.startswith("**"):
            value = "**" + prose(value[2:-2]) + "**"
        elif value.startswith(("[", "![")):
            prefix, rest = value.split("[", 1)
            label, destination = rest.split("](", 1)
            value = prefix + "[" + prose(label) + "](" + destination
        values.append(value)
        return f"X{len(values):02d}"

    masked = PROTECTED.sub(protect, stripped)
    if not WORD.search(SLOT.sub("", masked)):
        output = masked
    else:
        output = infer(masked)
    if sorted(SLOT.findall(output)) != sorted(SLOT.findall(masked)):
        # When a placeholder is lost or repeated, translate only the surrounding prose.
        parts = re.split(r"(X\d{2,})", masked)
        output = "".join(
            s if i % 2 or not s.strip() else s.replace(s.strip(), infer(s.strip()))
            for i, s in enumerate(parts)
        )
    if sorted(SLOT.findall(output)) != sorted(SLOT.findall(masked)):
        raise ValueError("Lost a protected term")

    # Avoid suffixes chosen for a placeholder's pronunciation, e.g. "X01'i".
    def suffix(match):
        value = values[int(match[1][1:]) - 1]
        if value.startswith("**"):
            return match[1] + " seçeneğini"
        if value.startswith("`"):
            return match[1] + " komutunu" if value.startswith("`agora ") else match[1]
        if value.startswith("["):
            return match[1] + " bağlantısını"
        return match[0]

    output = re.sub(r"(X\d{2,})['’]y?[ıiuü]\b", suffix, output)
    output = SLOT.sub(lambda m: values[int(m[0][1:]) - 1], output)
    return text.replace(stripped, output)


def markdown(text):
    lines, paragraph = [], []
    fence = None

    def flush():
        if paragraph:
            raw = paragraph[0] + "".join(" " + line.strip() for line in paragraph[1:])
            prefix = LEADER.match(raw)
            n = prefix.end() if prefix else len(raw) - len(raw.lstrip())
            lines.append(raw[:n] + prose(raw[n:]))
            paragraph.clear()

    for line in text.split("\n"):
        match = FENCE.match(line)
        if fence or match:
            flush()
            lines.append(line)
            if not fence:
                fence = match[1]
            elif line.strip().startswith(fence) and re.fullmatch(
                r"`+|~+", line.strip()
            ):
                fence = None
        elif not line.strip() or re.fullmatch(r"\s*[-=_*]{3,}\s*", line):
            flush()
            lines.append(line)
        elif line.lstrip().startswith("|"):
            flush()
            # Pipes inside inline code are part of the snippet.
            cells = re.split(r"(`[^`]*`)", line)
            joined = "".join(
                part.replace("|", "\x00") if i % 2 else part
                for i, part in enumerate(cells)
            )
            lines.append(
                "|".join(
                    prose(cell) for cell in re.split(r"(?<!\\)\|", joined)
                ).replace("\x00", "|")
            )
        else:
            if LEADER.match(line):
                flush()
            paragraph.append(line)
            if line.startswith("#") or line.endswith("  "):
                flush()
    flush()
    return "\n".join(lines)


if __name__ == "__main__":
    json.dump(
        [markdown(text) for text in json.load(sys.stdin)],
        sys.stdout,
        ensure_ascii=False,
    )
