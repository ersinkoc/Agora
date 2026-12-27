// A local walkthrough. No command, approval or chat message leaves the page.
(() => {
  const t = JSON.parse(one("#words").textContent);
  const people = ["Claude Code", "Codex", "WrongStack"];
  const machines = ["Build server", "Laptop", "Workstation"];
  const marks = ["claude-acp", "codex-acp", "wrongstack"];
  const views = t.views.split("|"),
    labels = t.labels.split("|"),
    states = t.taskStates.split("|");
  const scene = one("#scene");
  let pane, agent, phase, positions, notes, timer;
  function reset() {
    clearTimeout(timer);
    pane = agent = 0;
    phase = "blocked";
    positions = [1, 0, 1];
    notes = [];
    render();
  }
  const avatar = (i) =>
    `<img src="/${marks[i]}.svg" width="21" height="21" alt="">`;
  const action = (id, label, primary = false) =>
    `<button class="btn ${primary ? "primary" : ""}" data-action="${id}">${label}</button>`;
  function agents() {
    const status = [
      t[phase],
      positions[1] === 3
        ? t.complete
        : phase === "passed"
          ? t.ready
          : t.waiting,
      states[positions[2]],
    ];
    const peopleList = people
      .map(
        (person, i) =>
          `<button data-agent="${i}" aria-pressed="${agent === i}">${avatar(i)}<span>${person}<small>${status[i]}</small></span></button>`,
      )
      .join("");
    let content =
      agent === 0
        ? `<h3>${phase === "blocked" ? t.ask : t[phase]}</h3>
<p>${phase === "blocked" ? t.detail : labels[0]}</p>
<pre>$ npm test -- checkout${phase === "passed" ? "\n✓ checkout.test.ts    12 / 12" : ""}</pre>
<div class="choices">${phase === "blocked" ? action("deny", t.deny) + action("allow", t.approve, true) : phase === "denied" ? action("retry", t.retry) : phase === "working" ? '<div class="progress"></div>' : action("diff", t.review, true)}</div>`
        : `<h3>${labels[agent]}</h3><p>${agent === 1 ? t.first : t.second}</p>
<div class="choices">${agent === 1 ? action("diff", t.review, true) : action("tasks", views[1], true)}</div>`;
    return `<div class="split"><div class="roster">${peopleList}</div><div class="request">
<div class="byline">${avatar(agent)} ${people[agent]} <span>${machines[agent]}</span></div>${content}</div></div>`;
  }
  function tasks() {
    return `<div class="board">${labels
      .map(
        (
          s,
          i,
        ) => `<div><small>AW-10${i + 1}</small><h3>${s}</h3><p>${avatar(i)} ${people[i]}</p>
<label>${t.move}<select data-task="${i}">${states.map((v, j) => `<option value="${j}" ${positions[i] === j ? "selected" : ""}>${v}</option>`).join("")}</select></label></div>`,
      )
      .join("")}</div>`;
  }
  function changes() {
    return `<h3>${labels[0]}</h3><pre>src/checkout.ts   +1 −1
<del>− return total * 100</del><ins>+ return Math.round(total * 100)</ins></pre>
<div class="choices">${phase !== "passed" ? action("open", t[phase]) : positions[1] === 3 ? t.complete : action("approve", t.approveChange, true)}</div>`;
  }
  function chat() {
    return `<div id="thread"><p><b>Codex</b> ${t.first}</p><p><b>WrongStack</b> ${t.second}</p></div>
<form><input maxlength="240" required aria-label="${t.message}" placeholder="${t.message}"><button class="btn primary">${t.send}</button></form>`;
  }
  function render() {
    many("[data-pane]").forEach((b) =>
      b.setAttribute("aria-pressed", Number(b.dataset.pane) === pane),
    );
    one("#map").hidden = pane !== 4;
    scene.hidden = pane === 4;
    if (pane === 4) return;
    scene.innerHTML =
      `<h2>${views[pane]}</h2>` + [agents, tasks, changes, chat][pane]();
    if (pane === 3) {
      const thread = one("#thread");
      for (const message of notes) {
        const p = document.createElement("p");
        p.textContent = t.self + " · " + message;
        thread.append(p);
      }
      thread.scrollTop = thread.scrollHeight;
    }
  }
  one("#demo").onclick = (e) => {
    const b = e.target.closest("button");
    if (!b || b.closest("form")) return;
    if (b.id === "restart") return reset();
    if (b.dataset.pane) pane = Number(b.dataset.pane);
    if (b.dataset.agent) agent = Number(b.dataset.agent);
    switch (b.dataset.action) {
      case "allow":
        phase = "working";
        timer = setTimeout(() => {
          phase = "passed";
          positions[0] = 2;
          positions[1] = 1;
          if (pane === 0 || pane === 2) render();
        }, 1600);
        break;
      case "deny":
        phase = "denied";
        break;
      case "retry":
        phase = "blocked";
        break;
      case "open":
        pane = agent = 0;
        break;
      case "diff":
        pane = 2;
        break;
      case "tasks":
        pane = 1;
        break;
      case "approve":
        positions[0] = positions[1] = 3;
        break;
    }
    render();
    if (b.dataset.agent)
      one("[data-agent][aria-pressed=true]").focus({ preventScroll: true });
    if (b.dataset.action)
      scene.querySelector("h2").setAttribute("tabindex", "-1");
    if (b.dataset.action)
      scene.querySelector("h2").focus({ preventScroll: true });
  };
  scene.onchange = (e) => {
    if (e.target.matches("select"))
      positions[e.target.dataset.task] = Number(e.target.value);
  };
  scene.onsubmit = (e) => {
    e.preventDefault();
    const value = e.target.querySelector("input").value.trim();
    if (!value) return;
    notes.push(value);
    render();
    one("#scene input").focus({ preventScroll: true });
  };
  reset();
})();
