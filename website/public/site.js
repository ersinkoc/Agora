const root = document.documentElement;
const system = matchMedia("(prefers-color-scheme: dark)");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const one = (s) => document.querySelector(s),
  many = (s) => document.querySelectorAll(s);
let theme = "dark",
  motion = true;
try {
  theme = localStorage.theme || theme;
  motion = localStorage.motion !== "off";
} catch {}
function apply() {
  root.dataset.mode =
    theme === "system" ? (system.matches ? "dark" : "light") : theme;
  root.dataset.animate = motion && !reduced.matches;
  many("[data-theme]").forEach((b) =>
    b.setAttribute("aria-pressed", b.dataset.theme === theme),
  );
  if (one("#motion")) {
    one("#motion").checked = motion && !reduced.matches;
    one("#motion").disabled = reduced.matches;
  }
  const active = one('[data-view][aria-pressed="true"]');
  if (active) {
    const img = one(".shot img");
    img.src =
      "/screens/" + active.dataset.view + "-" + root.dataset.mode + ".png";
    img.alt = active.dataset.caption;
    one("#caption").textContent = active.dataset.caption;
  }
}
apply();
system.onchange = reduced.onchange = apply;
document.addEventListener("DOMContentLoaded", () => {
  function close(focus = false) {
    many('[aria-expanded="true"]').forEach((b) => {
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
      if (button.getAttribute("aria-controls") === "prefs")
        one("#prefs").hidden = false;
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
  one("#motion").onchange = (e) => {
    motion = e.target.checked;
    apply();
    try {
      localStorage.motion = motion ? "on" : "off";
    } catch {}
  };
  const dialog = one("dialog");
  if (dialog) {
    many("[data-view]").forEach(
      (b) =>
        (b.onclick = () => {
          many("[data-view]").forEach((other) =>
            other.setAttribute("aria-pressed", b === other),
          );
          apply();
        }),
    );
    one("[data-view]").click();
    one(".shot").onclick = () => {
      const img = one(".shot img");
      one("dialog img").src = img.src;
      one("dialog img").alt = img.alt;
      dialog.showModal();
    };
    dialog.onclick = () => dialog.close();
  }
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
