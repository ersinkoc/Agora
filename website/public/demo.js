// The only UI here is the tour transport. The frame runs the actual web client in #/demo.
(() => {
  const t = JSON.parse(one("#words").textContent);
  const names = ["claude-code · mint", "codex · slate", "Antigravity"];
  const machines = t.machineNames.split("|"),
    views = t.views.split("|");
  const files = ["cart", "shipping", "search"];
  const box = one("#demo"),
    client = one("#client");
  const plan = [
    // view, speaker, message, active agent, board positions
    [3, 2, 0, 2, "100"],
    [0, 0, 1, 0, "100"],
    [1, 1, 2, 1, "110"],
    [2, 0, 3, 0, "210"],
    [0, null, null, 1, "210"],
    [0, 1, 4, 1, "210"],
    [3, 1, 5, 1, "230"],
    [1, 2, 6, 2, "231"],
    [2, 2, 7, 2, "232"],
    [1, 0, 8, 0, "333"],
    [5, null, null, 1, "333"],
  ];
  let tick = 1,
    story = 0,
    messages = [],
    paused = root.dataset.animate !== "true",
    timer,
    visible = false,
    ready = false;
  function schedule() {
    clearTimeout(timer);
    if (ready && visible && !paused && !document.hidden)
      timer = setTimeout(
        advance,
        [5000, 5000, 4400, 5200, 4500, 3900, 6000, 4000, 5400, 4200, 5500][
          tick
        ],
      );
  }
  function emit(move = true) {
    if (!ready) return;
    const [screen, , , active, columns] = plan[tick];
    const file = files[story],
      tasks = t["story" + story].split("|");
    const agents = names.map((name, i) => {
      const machineId = ["laptop", "build", "winpc"][i];
      const state =
        tick === 4 && i === 1
          ? "needs-you"
          : columns[i] === "3"
            ? "finished"
            : columns[i] === "0"
              ? "idle"
              : "working";
      return {
        id: "a" + (i + 1),
        name,
        kind: ["claude-code", "codex", "antigravity"][i],
        machineId,
        machine: machines[i],
        projectId: "webshop",
        project: "webshop",
        workspace: "webshop",
        workspaceRef: { node: machineId, id: "login-fix" },
        branch: "fix/" + file,
        filesChanged: i === 0 ? 1 : 0,
        accent: "var(--agent-" + ["mint", "slate", "amber"][i] + ")",
        state,
        reportedBy: "agent",
        since: Date.now() - 4000,
        preview:
          tasks[i] +
          "\n\n$ git status --short\n M src/" +
          file +
          ".ts\n\n" +
          (i === 1
            ? "$ npm test -- " + file
            : "$ git diff --stat\n src/" + file + ".ts   | 2 +-") +
          "\n\n" +
          t["dialogue" + story].split("|")[Math.max(0, plan[tick][2] ?? 3)],
      };
    });
    const board = tasks.map((title, i) => {
      const a = agents[i];
      return {
        id: "webshop/t-" + (i + 1),
        taskId: "t-" + (i + 1),
        title,
        status: ["open", "claimed", "review", "done"][columns[i]],
        owner: a.name,
        ownerId: a.id,
        ownerAvatar: { kind: a.kind, accent: a.accent },
        ownerState: a.state,
        ownerTile: a,
        machine: { id: a.machineId, name: a.machine },
      };
    });
    const approval =
      tick === 4
        ? {
            id: "build/1",
            node: "build",
            localId: "1",
            agentId: "a2",
            agentName: names[1],
            machineName: machines[1],
            action: "run_command",
            detail: "npm test -- " + file,
            expiresAtMs: 0,
            requestedAtMs: Date.now(),
          }
        : null;
    const frame = {
      screen,
      agents,
      agent: agents[active].id,
      messages: [...messages],
      tasks: board,
      approval,
      file,
      story,
    };
    client.contentWindow.dispatchEvent(
      new CustomEvent("tour", {
        detail: { frame, move, mode: root.dataset.mode },
      }),
    );
    one("#crumb").textContent = views[screen];
    one("#counts").textContent =
      (screen === 5 ? t.planSummary : tasks[active]) +
      " · " +
      [...columns].filter((c) => c === "3").length +
      "/3";
  }
  function record() {
    const [, who, msg] = plan[tick];
    if (who === null) return;
    messages.unshift({
      from: names[who],
      fromId: "a" + (who + 1),
      to: "#project",
      crossMachine: true,
      atMs: Date.now(),
      body: t["dialogue" + story].split("|")[msg],
    });
    messages = messages.slice(0, 16);
  }
  function advance() {
    tick = (tick + 1) % plan.length;
    if (tick === 0) story = (story + 1) % files.length;
    record();
    emit();
    schedule();
  }
  function pause(value) {
    paused = value;
    one("#autoplay").textContent = paused ? "▷ " + t.play : "Ⅱ " + t.pause;
    schedule();
  }
  function reset() {
    story = 0;
    messages = [];
    tick = 0;
    record();
    tick = 1;
    record();
    pause(root.dataset.animate !== "true");
    emit();
  }
  one("#autoplay").onclick = () => {
    pause(!paused);
    if (!paused) emit();
  };
  one("#restart").onclick = reset;
  one("#step").onclick = advance;
  window.addEventListener("tour-ready", () => {
    ready = true;
    for (const type of ["pointerdown", "keydown", "wheel"])
      client.contentWindow.addEventListener(type, () => pause(true), {
        passive: true,
        capture: true,
      });
    emit();
    schedule();
  });
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    schedule();
  }).observe(box);
  document.addEventListener("visibilitychange", schedule);
  new MutationObserver((changes) => {
    if (
      changes.some(
        (c) =>
          c.attributeName === "data-animate" &&
          root.dataset.animate !== c.oldValue,
      )
    )
      pause(root.dataset.animate !== "true");
    emit(false);
  }).observe(root, {
    attributes: true,
    attributeOldValue: true,
    attributeFilter: ["data-animate", "data-mode"],
  });
  reset();
})();
