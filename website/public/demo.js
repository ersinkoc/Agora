// A scripted project in memory. Agent actions and shell output never reach a backend.
(() => {
  const t = JSON.parse(one("#words").textContent);
  const names = ["claude-code · mint", "codex · slate", "Antigravity"];
  const machines = t.machineNames.split("|"),
    views = t.views.split("|"),
    states = t.taskStates.split("|");
  const marks = ["claude-acp", "codex-acp", "antigravity"];
  const projects = [
    ["cart", "total * 100", "Math.round(total * 100)", 12, "0.10 × 3 → 0.30"],
    ["shipping", "subtotal", "subtotal + shipping", 18, "free shipping → $0"],
    ["search", "null", 'params.get("filter")', 9, "history.back() → filter"],
  ];
  const scene = one("#scene"),
    box = one("#demo"),
    thread = one("#thread");
  const avatar = (i) =>
    `<span class="avatar av${i}"><img width="17" height="17" src="/${marks[i]}.svg" alt=""></span>`;
  const action = (id, label, primary = false) =>
    `<button class="${primary ? "positive" : ""}" data-action="${id}">${label}</button>`;
  const roster = one("#roster");
  roster.innerHTML = names
    .map(
      (n, i) =>
        `<button data-agent="${i}" title="${n}">${avatar(i)}<span><b>${n}</b><span></span><small>${machines[i]}</small></span></button>`,
    )
    .join("");
  let tick,
    story,
    pane,
    selected,
    paused,
    denied,
    positions,
    timer,
    typingTimer,
    visible = false;
  let motion = root.dataset.animate === "true";
  const speaker = [2, 0, 1, 0, 1, 1, 2, 2, 0];
  const active = () => [0, 0, 0, 0, 1, 1, 1, 2, 2, 0][tick];
  const tasks = () => t["story" + story].split("|");
  const auto = () => !paused && !denied;
  function schedule() {
    clearTimeout(timer);
    clearTimeout(typingTimer);
    const typing = one("#typing");
    typing.textContent = "";
    if (!auto() || !visible || document.hidden) return;
    const delay = tick === 4 ? 6000 : 3200;
    if (tick !== 3 && tick !== 4) {
      const next = tick === 9 ? 0 : tick < 3 ? tick + 1 : tick;
      typingTimer = setTimeout(() => {
        typing.textContent = names[speaker[next]] + " " + t.typing;
      }, delay - 1450);
    }
    timer = setTimeout(advance, delay);
  }
  function pushMessage(who, message) {
    const row = document.createElement("div");
    row.className = "post";
    if (who !== null && who >= 0) row.innerHTML = avatar(who);
    const body = document.createElement("div"),
      author = document.createElement("b"),
      text = document.createElement("p");
    author.textContent =
      who === null ? t.self : who === -1 ? t.sample : names[who];
    text.textContent = message;
    body.append(author, text);
    row.append(body);
    thread.prepend(row);
    if (thread.children.length > 24) thread.lastChild.remove();
    if (thread.scrollTop < 30) thread.scrollTop = 0;
  }
  function event(index) {
    tick = index;
    if (tick === 0) {
      positions = [1, 0, 0];
      pushMessage(2, t["dialogue" + story].split("|")[0]);
    }
    if (tick === 2) positions[1] = 1;
    if (tick === 3) positions[0] = 2;
    if (tick === 5) pushMessage(-1, t.allowed);
    if (tick === 6) positions[1] = 3;
    if (tick === 7) positions[2] = 1;
    if (tick === 8) positions[2] = 2;
    if (tick === 9) positions.fill(3);
    if (tick !== 4 && tick !== 0) {
      const j = tick > 4 ? tick - 1 : tick;
      pushMessage(speaker[j], t["dialogue" + story].split("|")[j]);
    }
    render();
    schedule();
  }
  function advance() {
    if (denied) return;
    if (tick === 9) {
      story = (story + 1) % projects.length;
      event(0);
    } else event(tick + 1);
  }
  function reset() {
    story = 0;
    pane = 0;
    selected = null;
    paused = !motion;
    denied = false;
    thread.replaceChildren();
    one("#chat input").value = "";
    event(0);
    event(1);
  }
  function state(i) {
    if (i === 1 && tick === 4) return denied ? t.denied : t.blocked;
    if (positions[i] === 3) return t.complete;
    if (positions[i] === 0) return t.idle;
    return positions[i] === 2 ? states[2] : t.working;
  }
  function terminal(i) {
    const [file, before, after, count, test] = projects[story];
    const branch = "fix/" + file,
      cmd = "npm test -- " + file;
    const log = [
      `<span>$ git switch ${branch}</span>`,
      `<strong>✓ ${branch}</strong>`,
      `<span>$ git status --short</span>`,
      ` M src/${file}.ts`,
    ];
    if (i === 0) {
      log.push(
        `<b>› ${tasks()[0]}</b>`,
        `<span>$ git diff -- src/${file}.ts</span>`,
      );
      if (tick >= 2)
        log.push(
          `<del>− return ${before}</del>`,
          `<ins>+ return ${after}</ins>`,
        );
      if (tick >= 3) log.push(`<strong>✓ src/${file}.ts</strong>`);
    } else if (i === 1) {
      log.push(`<b>› ${tasks()[1]}</b>`);
      if (tick >= 2) log.push(`<span>+ ${file}.test.ts</span>`, `  ${test}`);
      if (tick >= 5) log.push(`$ ${cmd}`, `<b>RUN  ${file}.test.ts</b>`);
    } else {
      log.push(
        `<b>› ${tasks()[2]}</b>`,
        `$ git diff --stat main`,
        ` src/${file}.ts      | 2 <ins>+</ins><del>−</del>`,
        ` ${file}.test.ts     | 8 <ins>++++++++</ins>`,
      );
    }
    if (tick >= 6)
      log.push(`<strong>✓ ${count} / ${count}  ${t.passed}</strong>`);
    if (tick >= 8) log.push(`<strong>✓ ${tasks()[2]}</strong>`);
    if (tick === 9)
      log.push(`$ git merge ${branch}`, `<strong>✓ main</strong>`);
    const ok =
      tick === 4
        ? `<div class="approval"><b>${denied ? t.denied : t.request}</b><code>${cmd}</code><div>${denied ? action("retry", t.retry) : action("deny", t.deny) + action("allow", t.approve, true)}</div></div>`
        : "";
    return `<div class="tabline">${avatar(i)}<b>${names[i]}</b><span>${machines[i]}</span>${selected !== null ? action("follow", t.follow) : ""}</div>
 <div class="subline">▣ ${t.terminal} <span>⑂ ${branch}</span> ${action("diff", views[2])}</div>
 <pre>${log.join("\n")}\n<span class="cursor">▍</span></pre>${ok}`;
  }
  function board() {
    return `<h2>${views[1]}</h2>${tasks()
      .map(
        (task, i) =>
          `<div class="ticket">${avatar(i)}<div><b>${task}</b><p>${names[i]}</p></div><select aria-label="${t.move} · ${task}" data-task="${i}">${states.map((s, j) => `<option value="${j}" ${positions[i] === j ? "selected" : ""}>${s}</option>`).join("")}</select></div>`,
      )
      .join("")}`;
  }
  function changes() {
    const [file, before, after] = projects[story];
    return `<h2>${views[2]}</h2><pre>src/${file}.ts  +1 −1\n\n<del>− return ${before}</del>\n<ins>+ return ${after}</ins></pre>
 <div class="approval">${tick === 9 ? t.complete : tick >= 6 ? action("approve", t.approveChange, true) : action("open", t.terminal)}</div>`;
  }
  function render() {
    const i = selected ?? active();
    box.dataset.pane = pane;
    one("#crumb").textContent = views[pane];
    one("#autoplay").textContent = auto() ? "Ⅱ " + t.pause : "▷ " + t.play;
    one("#step").disabled = denied;
    many("button[data-pane]").forEach((b) =>
      b.setAttribute("aria-pressed", Number(b.dataset.pane) === pane),
    );
    many("[data-agent]").forEach((b, j) => {
      b.setAttribute("aria-pressed", i === j && pane === 0);
      b.dataset.state = j === 1 && tick === 4 ? "blocked" : positions[j];
      b.querySelector("span span:not(.avatar)").textContent = state(j);
    });
    one("#summary").innerHTML =
      `<b>${views[1]} <span>${positions.filter((p) => p === 3).length}/3</span></b>${tasks()
        .map(
          (s, j) =>
            `<span><em data-state="${positions[j]}">${["○", "◐", "◉", "✓"][positions[j]]}</em> ${s}</span>`,
        )
        .join("")}`;
    one("#counts").textContent =
      `● 3 ${t.machinesOnline}　·　${t.demoProject} / ${projects[story][0]}　·　${states[positions[active()]]}`;
    one("#map").hidden = pane !== 4;
    scene.hidden = pane === 4;

    const focus = document.activeElement;
    // Keep focus and open task menus stable while agent messages arrive.
    if (pane === 1 && scene.contains(focus) && focus.matches("select")) return;
    const id = scene.contains(focus) ? focus.dataset.action : null;
    scene.innerHTML =
      pane === 1
        ? board()
        : pane === 2
          ? changes()
          : pane === 0
            ? terminal(i)
            : "";
    if (id)
      (
        scene.querySelector('[data-action="' + id + '"]') || one("#autoplay")
      ).focus({ preventScroll: true });
  }
  box.onclick = (e) => {
    const b = e.target.closest("button");
    if (!b || b.closest("form")) return;
    if (b.id === "restart") {
      one("#restart").focus({ preventScroll: true });
      return reset();
    }
    if (b.id === "step") return advance();
    if (b.id === "autoplay") {
      if (denied) {
        denied = false;
        paused = true;
      }
      paused = !paused;
    }
    if (b.id === "summary") pane = 1;
    if (b.dataset.pane !== undefined) pane = Number(b.dataset.pane);
    if (b.dataset.agent !== undefined) {
      selected = Number(b.dataset.agent);
      pane = 0;
    }
    switch (b.dataset.action) {
      case "follow":
        selected = null;
        break;
      case "deny":
        denied = true;
        paused = true;
        break;
      case "retry":
        denied = false;
        break;
      case "allow":
        selected = null;
        return event(5);
      case "approve":
        return event(9);
      case "open":
        pane = 0;
        selected = null;
        break;
      case "diff":
        pane = 2;
        break;
    }
    render();
    schedule();
  };
  scene.onchange = (e) => {
    if (e.target.matches("select")) {
      positions[e.target.dataset.task] = Number(e.target.value);
      paused = true;
      render();
      schedule();
    }
  };
  scene.addEventListener("focusout", (e) => {
    if (e.target.matches("select"))
      setTimeout(() => {
        if (pane === 1) render();
      }, 0);
  });
  one("#chat form").onsubmit = (e) => {
    e.preventDefault();
    const input = one("#chat input"),
      value = input.value.trim();
    if (value) {
      pushMessage(null, value);
      input.value = "";
      thread.scrollTop = 0;
    }
  };
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    schedule();
  }).observe(box);
  document.addEventListener("visibilitychange", schedule);
  new MutationObserver(() => {
    const enabled = root.dataset.animate === "true";
    if (enabled !== motion) {
      motion = enabled;
      paused = !enabled;
      render();
      schedule();
    }
  }).observe(root, { attributes: true, attributeFilter: ["data-animate"] });
  reset();
})();
