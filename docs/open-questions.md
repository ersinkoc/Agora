# Open questions

Decided questions point to their Accepted ADR.

| ID | Question | Status | Needed by |
| --- | --- | --- | --- |
| Q1 | Product name, domain and visual identity | **Agora Wing** and `agorawing.com` decided ([ADR-0188](adr/0188-agora-wing-the-product-name-and-the-wing.md)). The UI calls a node a wing (Turkish *kanat*). The [repository move](backlog/decisions.md#2026-12-17--agora-wing-q1-t-6658) is planned. Logo and trademark checks remain open. | Before public release |
| Q2 | Schema format and codegen | Decided: ADR-0009 | Phase 1 |
| Q3 | Wire encoding | Decided: ADR-0010 | Phase 1 |
| Q4 | Node ↔ hub transport | Decided: ADR-0011 | Phase 1 |
| Q5 | Terminal emulator backend | Decided: ADR-0012 | Phase 2 |
| Q6 | Async runtime | Decided: ADR-0013 | Phase 2 |
| Q7 | Web client framework | Decided: ADR-0017 | Phase 3 |
| Q8 | Hub storage | Decided: ADR-0014 | Phase 3 |
| Q9 | Identity | Decided: ADR-0015 | Phase 3 |
| Q10 | License, CLA or DCO | Decided: ADR-0016 | Phase 0 |
| Q11 | Adapter registry and signing | Decided: ADR-0018 | Phase 6 |
| Q12 | Model price catalog source for cost estimates | Decided: models.dev (ADR-0021); quotas via quota profiles | — |
| Q13 | Agent sandboxing approach (containers, OS sandbox profiles) | Decided: ADR-0047 | Phase 7 |
| Q14 | Mobile client: native or PWA | Decided: ADR-0046 | Phase 7 |
| Q15 | Documentation site and its translation workflow | Decided: [decisions.md](backlog/decisions.md) 2026-12-13 item 31: the manual is built to a static site per release (`scripts/build-manual-site.mjs`) and attached to the release as `manual-<version>.zip`; Turkish pages are docs/manual/tr/ twins, listed when missing (`scripts/check-manual-twins.sh`) | Before public release |
