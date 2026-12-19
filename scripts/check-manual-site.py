"""Build the release manual after npm ci in apps/web and check its offline navigation."""

from html.parser import HTMLParser
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.links = set()
        self.headings = []
        self.rows = []
        self.feed(path.read_text(encoding="utf-8"))
        self.close()

    def handle_starttag(self, tag, attrs):
        if tag in ("a", "link"):
            self.links.add(dict(attrs)["href"])
        elif tag in ("h1", "h2", "h3", "h4", "h5", "h6"):
            self.headings.append(tag)
        elif tag == "tr":
            self.rows.append(0)
        elif tag in ("th", "td"):
            self.rows[-1] += 1


def check(site):
    manual = Path("docs/manual")
    topics = {p.stem for p in manual.glob("*.md")}
    twins = {p.stem for p in (manual / "tr").glob("*.md")}
    assert topics and twins and twins <= topics, f"Check manual topics and translations: {twins - topics}"
    pages = {}
    for folder, names in [(site, topics), (site / "tr", twins)]:
        for name in names | {"index"}:
            path = folder / f"{name}.html"
            page = pages[path] = Page(path)
            assert page.headings[:1] == ["h1"], f"{path}: missing title"
            assert "index.html" in page.links, f"{path}: missing index link"
            for href in page.links:
                url = urlsplit(href)
                if url.scheme or url.netloc or not url.path:
                    continue
                target = (folder / url.path).resolve()
                assert target.is_relative_to(site) and target.is_file(), f"{path}: broken link {href}"
        missing = {f"{name}.html" for name in names} - pages[folder / "index.html"].links
        assert not missing, f"{folder}: missing index entries {missing}"

    for name in twins | {"index"}:
        en = pages[site / f"{name}.html"]
        tr = pages[site / "tr" / f"{name}.html"]
        assert f"tr/{name}.html" in en.links and f"../{name}.html" in tr.links, f"{name}: language switch"
        assert en.headings == tr.headings, f"{name}: heading levels differ"
        assert en.rows == tr.rows, f"{name}: table rows or columns differ"
    print(f"Checked {len(pages)} manual pages including both indexes")


with TemporaryDirectory() as tmp:
    site = Path(tmp).resolve() / "manual"
    run(["node", "scripts/build-manual-site.mjs", site, "0.0.0"], check=True)
    check(site)
