// The same isometric plane carries the traces, the hub and the three computers.
export function diagram(t) {
  const paths = [
    "M95 134v44q0 12 12 18l110 55 93-47",
    "M525 134v44q0 12-12 18l-110 55-93-47",
    "M310 420l-85-43q-12-6 0-12l85-43 85 43q12 6 0 12z",
  ];
  const tile =
    "M-102 -6 Q-114 0 -102 6 L-12 53 Q0 59 12 53 L102 6 Q114 0 102 -6 L12 -53 Q0 -59 -12 -53Z";
  function layer(y, fill, edge) {
    return `<g transform="translate(0 ${y})"><path d="M-108 0v15q0 4 6 7l90 47q12 6 24 0l90-47q6-3 6-7V0" fill="url(#side)" stroke="${edge}"/><path d="${tile}" fill="${fill}" stroke="${edge}" stroke-width="1.6"/></g>`;
  }
  const glyphs = [
    "M-26 10v-29q0-4 4-4h44q4 0 4 4v29M-26 10h52l7 7h-66zM-10-12l6 5-6 5m10 0h9",
    "M-24-21h48v16h-48zM-24 3h48v16h-48zM-15-13h1m6 0h1m-8 24h1m6 0h1M6-13h10M6 11h10",
    "M-27-23h54v35h-54zM0 12v9m-12 0h24M-10-12l-7 6 7 6m20-12 7 6-7 6",
  ];
  return `<svg class="network" role="img" aria-label="${t.network}" viewBox="0 0 620 510" fill="none">
<defs>
<pattern id="grid" width="72" height="36" patternUnits="userSpaceOnUse"><path d="M0 0 72 36M0 36 72 0" stroke="var(--trace)" stroke-width=".7"/><circle cx="36" cy="18" r="1.4" fill="var(--trace)"/></pattern>
<radialGradient id="fade"><stop stop-color="white"/><stop offset="1" stop-color="white" stop-opacity="0"/></radialGradient>
<mask id="vignette"><rect width="620" height="510" fill="url(#fade)"/></mask>
<linearGradient id="side"><stop stop-color="#34317f"/><stop offset=".49" stop-color="#5651ce"/><stop offset=".51" stop-color="#322e88"/><stop offset="1" stop-color="#17184a"/></linearGradient>
<linearGradient id="top" x2="1" y2="1"><stop stop-color="#88caff"/><stop offset=".42" stop-color="#5964fc"/><stop offset="1" stop-color="#af45fc"/></linearGradient>
</defs>
<rect width="620" height="510" fill="url(#grid)" mask="url(#vignette)"/>
${paths.map((d) => `<path d="${d}" stroke="var(--trace)" stroke-width="9"/><path d="${d}" stroke="var(--accent)" stroke-width="1.8"/><path class="pulse" d="${d}" stroke="var(--spark)" stroke-linecap="round" stroke-width="4" stroke-dasharray="14 145"/>`).join("")}
<g transform="translate(310 174)">
<path d="${tile}" transform="translate(0 90) scale(1.28)" stroke="var(--accent)" stroke-dasharray="4 5"/>
${layer(78, "#25235a", "#7268f7")}${layer(52, "#413889", "#81caff")}${layer(26, "#5044bc", "#b4a1ff")}${layer(0, "url(#top)", "#cddaff")}
<path d="M-38 15 0-24 38 15 M-26 3Q0-8 26 3" stroke="#fff" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/>
${[0, 26, 52, 78].map((y) => `<path d="M-86 ${y + 22}l10 5m6 3 4 2" stroke="#84ffed" stroke-width="3" stroke-linecap="round"/>`).join("")}
</g>
${[
  [95, 121],
  [525, 121],
  [310, 420],
]
  .map(
    (
      [x, y],
      i,
    ) => `<g transform="translate(${x} ${y})"><g transform="scale(.67)">${layer(0, "var(--plate)", "#898afa")}</g>
<path d="${glyphs[i]}" transform="translate(0 -14)" fill="var(--plate)" stroke="var(--ink)" stroke-width="2.8" stroke-linejoin="round" stroke-linecap="round"/>
<circle cx="40" cy="33" r="4" fill="#40e7b0"/></g>`,
  )
  .join("")}
${[...t.machines.split("|"), t.hub].map((s, i) => `<text x="${[95, 525, 310, 310][i]}" y="${[60, 60, 499, 95][i]}" text-anchor="middle" fill="var(--ink)">${s}</text>`).join("")}
</svg>`;
}
