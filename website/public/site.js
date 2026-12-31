const root = document.documentElement;
const system = matchMedia("(prefers-color-scheme: dark)");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const one = (s) => document.querySelector(s),
  many = (s) => document.querySelectorAll(s);
let theme = "system",
  motion = true;
try {
  if (["light", "dark", "system"].includes(localStorage.theme))
    theme = localStorage.theme;
  motion = localStorage.motion !== "off";
} catch {}
function apply() {
  root.dataset.mode =
    theme === "system" ? (system.matches ? "dark" : "light") : theme;
  root.dataset.animate = motion && !reduced.matches;
  many("[data-theme]").forEach((b) =>
    b.setAttribute("aria-pressed", b.dataset.theme === theme),
  );
  many("[data-choice]").forEach((b) => (b.hidden = b.dataset.choice !== theme));
  if (one("#motion")) {
    one(".trigger").setAttribute(
      "aria-label",
      one("#prefs strong").textContent +
        " · " +
        one("[data-choice]:not([hidden])").textContent,
    );
    one("#motion").setAttribute("aria-pressed", root.dataset.animate);
    one("#motion").disabled = reduced.matches;
    one("#scheme").textContent = one(
      '[data-theme][aria-pressed="true"]',
    ).dataset.hint;
  }
}
apply();
system.onchange = reduced.onchange = apply;
document.addEventListener("DOMContentLoaded", () => {
  try {
    if (one(".languages")) localStorage.docsLanguage = root.lang;
    if (localStorage.docsLanguage === "tr") {
      many('a[href="/docs/"]:not(.languages a, .reading a, #topics a)').forEach(
        (a) => (a.href = "/docs/tr/"),
      );
      many('#features a[href^="/docs/"]').forEach((a) => {
        a.pathname = a.pathname.startsWith("/docs/manual/")
          ? a.pathname.replace("/manual/", "/manual/tr/")
          : a.pathname.replace(/\/$/, "-tr/");
      });
    }
  } catch {}
  function close(focus = false) {
    many('header [aria-expanded="true"]').forEach((b) => {
      b.setAttribute("aria-expanded", false);
      if (focus) b.focus();
    });
    one("#prefs").hidden = true;
  }
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") close(true);
  });
  document.addEventListener("click", (e) => {
    const button = e.target.closest("[aria-controls]");
    if (!button && e.target.closest("#prefs")) return;
    const open = button?.getAttribute("aria-expanded") === "false";
    close();
    if (open) {
      button.setAttribute("aria-expanded", true);
      if (button.getAttribute("aria-controls") === "prefs") {
        one("#prefs").hidden = false;
        one("[data-theme][aria-pressed=true]").focus({ preventScroll: true });
      }
    }
  });
  many("[data-theme]").forEach(
    (b) =>
      (b.onclick = () => {
        theme = b.dataset.theme;
        apply();
        try {
          localStorage.theme = theme;
        } catch {}
      }),
  );
  one("#motion").onclick = () => {
    motion = !motion;
    apply();
    try {
      localStorage.motion = motion ? "on" : "off";
    } catch {}
  };
  new IntersectionObserver((entries) =>
    entries.forEach((e) => (e.target.dataset.visible = e.isIntersecting)),
  ).observe(one(".oxog-studio"));
  document.addEventListener("focusin", (e) => {
    if (!e.target.closest("#prefs,.trigger") && !one("#prefs").hidden) close();
  });
  const copy = one(".command button");
  if (copy) {
    const label = copy.textContent,
      code = one(".command code");
    const raw =
      "https://raw.githubusercontent.com/ersinkoc/Agora/main/install.";
    let timer;
    many("[data-platform]").forEach(
      (b) =>
        (b.onclick = () => {
          many("[data-platform]").forEach((other) =>
            other.setAttribute("aria-pressed", b === other),
          );
          const win = b.dataset.platform === "2";
          code.textContent = win
            ? "irm " + raw + "ps1 | iex"
            : "curl -fsSL " + raw + "sh | sh";
          copy.textContent = label;
        }),
    );
    const index = /Win/.test(navigator.platform)
      ? 2
      : /Mac/.test(navigator.platform)
        ? 0
        : 1;
    many("[data-platform]")[index].click();
    copy.onclick = async () => {
      try {
        await navigator.clipboard.writeText(code.textContent);
        copy.textContent = copy.dataset.copied;
      } catch {
        window.getSelection().selectAllChildren(code);
        copy.textContent = copy.dataset.error;
      }
      clearTimeout(timer);
      timer = setTimeout(() => (copy.textContent = label), 2500);
    };
  }
  apply();
});
