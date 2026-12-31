// Included only in the website build, inside the client's demoData module.
import { requestPlace } from "./layout/requests";
import { themeStore } from "./themes/store";
import { PHONE_QUERY } from "./phone/width";
import { setLanguage } from "./i18n";

if (window.parent !== window && location.hash === "#/demo") {
  const phone = matchMedia(PHONE_QUERY);
  setLanguage("en");
  let pending;
  const cancel = () => clearTimeout(pending);
  for (const name of ["pointerdown", "keydown", "wheel"])
    window.addEventListener(name, cancel, { capture: true, passive: true });
  window.addEventListener("tour", (e: CustomEvent) => {
    const { frame, mode, move } = e.detail;
    if (document.documentElement.dataset.theme !== mode)
      themeStore.setMode(mode);
    if (!frame || !loaded) return;
    const { agents, messages, tasks, approval, screen, agent } = frame;
    const demoMachines = loaded.demoMachines.map((m, i) => ({
      ...m,
      online: true,
      name: agents[i].machine,
      agentsRunning: 1,
    }));
    const demoBoards = [
      {
        projectId: "webshop",
        project: "webshop",
        folders: agents.map((a) => ({
          nodeId: a.machineId,
          machine: a.machine,
          path: "/src/webshop",
        })),
        leases: [],
        tasks,
      },
    ];
    loaded = {
      ...loaded,
      demoAgents: agents,
      demoBoards,
      demoMessages: messages,
      demoMachines,
      demoApprovals: approval ? [approval] : [],
      demoPreviewState: { ...loaded.demoPreviewState, suggestions: [] },
    };
    for (const listener of listeners) listener();
    if (!move) return;
    cancel();
    if (phone.matches) {
      const demoPage = [
        "#/agent/" + agent,
        "#/projects/webshop/tasks",
        "#/agent/a1",
        "#/messages/all",
        "#/machines",
        "#/usage",
      ][screen];
      history.replaceState({ demoPage }, "");
      window.dispatchEvent(
        new PopStateEvent("popstate", { state: { demoPage } }),
      );
    } else {
      if (screen === 0) requestPlace("agents", agent);
      if (screen === 1)
        requestPlace("board", "webshop", { section: "columns", replace: true });
      if (screen === 2) requestPlace("agents", "a1");
      if (screen === 3) requestPlace("chat", "all");
      if (screen === 4) requestPlace("machines");
      if (screen === 5) requestPlace("usage");
    }
    if (screen === 2 || (screen === 0 && !phone.matches)) {
      pending = setTimeout(() => {
        const target = phone.matches
          ? ".phone-tools button:first-child"
          : screen === 2
            ? '[data-pane-view="changes"]'
            : '[data-pane-view="terminal"]';
        const button = [
          ...document.querySelectorAll<HTMLButtonElement>(target),
        ].find((b) => b.offsetWidth);
        if (button?.getAttribute("aria-pressed") !== "true") button?.click();
      }, 450);
    }
  });
  const ready = new MutationObserver(() => {
    if (!loaded || !document.querySelector("main[data-place],.phone")) return;
    ready.disconnect();
    window.parent.dispatchEvent(new Event("tour-ready"));
  });
  ready.observe(document.body, { childList: true, subtree: true });
}
