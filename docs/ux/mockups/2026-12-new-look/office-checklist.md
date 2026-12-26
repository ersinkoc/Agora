# The Office: what today has, and where the new menus put it

The check list of slice 11 (`plan.md`), read by agent-205 on 2026-12-26 against `main` at 5c572e650. No code of these menus before the
maintainer has chosen the look.

## Decided (2026-12-26)

**The maintainer, to agent-205:** one view selector; the desktop opens in 3D, the phone in Plan; search and filters stand on one line.

The rest is agent-305's, by the numbers of "Missing or ambiguous" below. Where a table row says something else, this holds.

1. With an empty search the machine list stands; both selectors are in the details; every cap has "Show all".
2. Messages between buildings also in Plan, on the phone and without 3D.
3. The one selector has three choices: 3D, Plan, Map. "Top view" stays a camera view. The old address and every saved choice stay valid.
4. The phone's folded row always shows who waits, and opens by itself on a visit.
5. All that the drawing left out stays: the walk pad, helper links, the agent's menu, hidden projects, the project menu, the board, GitHub,
   the local history.
6. The directory is called Plan, never "Machines". A colour the person chose for a machine is never changed; only shape tells the request
   light from it.
7. The project select does NOT go behind a filter button: it stands open in the one line, 2 presses as today. Only the state filters may fold, with a
   one-press clear. If the line does not fit on a phone, a picture comes before anything folds.
8. As written.

And one more: the phone remembers the last choice (3D is one press there the first time; today it opens in it).

---

# The list · t-15606

Read against 5c572e650. Scene 07dffbe1e763 changes no navigation. The following is the proposed menu work after the decision on the window. The screenshots are prototypes. The single filter button and the phone summary are proposed refinements. The counts for the proposal are targets. Count from the containing screen with a visible panel. A select costs two presses, a typed query adds typing, a drag is one gesture. Never count an answer as permission granted. A plus before a check means a proposed scripts/reachable.json id. Keep every current id.

## Missing or ambiguous in the drawing first

1. A direct replacement of Places by search loses browsing without a query, the two location selectors, break filter and overflow path. Keep a machine list when search is empty, both selectors in details and a Show all result from every cap. A project may span machines.
2. A switch on the canvas alone loses messages without WebGL, on Plan, on the phone and in a narrow pane. Provide the same feed under Between buildings. Keep selection, channel, endpoint actions, unread count and a way back. A route needs a scene. Opening it from Plan should switch to 3D only on request, with a way back. Keep the existing non-3D fallback.
3. Plan is a directory. Top view still means looking straight down in 3D. Map still opens the radial Fleet and Team views. Keep the direct flat address. Do not silently drop automatic layout, saved choices, remembered label mode or device time.
4. Collapsing the phone panel can strand the only Answer, the list of machines without labels and requests on a lower floor. Keep the summary visible, expand on visits, and hand off to the phone agent screen. Preserve desktop sidebar deduplication and the visible-request guard.
5. The drawing omits the keyboard and touch walk pad, helper links, agent context menu, hidden projects, project menu, project board, GitHub investigations, local history and board return focus. All stay in the paths below.
6. A second page called Machines would compete with Machines on the left. The directory is Plan. Entry label Map → Office. A compact colour square identifies the machine, state marks keep their shapes. Do not let a custom amber machine look like the request light.
7. Project and status filters behind one button add a press to the project select. Show an active filter with a one-press clear. Keep search, filters and active choices accessible by keyboard, including when a list is empty.
8. The scene and its panel scroll differently today. Keep the answer target steady during updates, the phone sticky action and safe area, the panel and camera controls within reach at large type. Preserve the tour escape, dialog escape and full-window escape order.

## Entry and layout

| Today | Proposed place | Presses today → proposed | Check |
| --- | --- | --- | --- |
| Left bar Map | Office, same address | 1 → 1 | place.map |
| Top tools Map and command palette Map pane | Office by name, retain Map search terms | 2 → 2 | top.tools-panes, palette.pane-map |
| Map, 3D on desktop | One segmented choice 3D, Plan, Map with selected state and saved preference | 1 → 1 | place.map.3d, +place.map.plan |
| Whole window and Back to the window | Keep upper right and Escape when no child owns it | 1 → 1 | +place.map.back |
| More → Map, phone Back | More → Office, same trail and Back | 2 / 1 → 2 / 1 | phone.more.map, phone.map |
| Phone opens 3D | Plan first, 3D and Map one tap away. Preserve direct flat deep link | 0 → 1 for 3D, 1 → 1 for Map | phone.map.switch, phone.map-flat, +phone.map.3d |
| Hide panel / Show panel, automatic narrow fold | Panel edge and scene corner, saved per device | 1 → 1 | +place.map.panel |
| Phone stacked directory | Plan always open, 3D at least 60 percent of view with folded count row | 0 → 1 in 3D, 0 → 0 on Plan | +phone.map.summary |
| No graphics, loading, no machines | Directory and error text stay available while 3D fails. Keep empty screen when no machines | 0 → 0 | +place.map.fallback |
| Campus tab | Default overview and Campus breadcrumb from details | 1 → 1 | +place.map.campus |
| Places tab | Visible search and unfiltered machine rows | 1 → 0 | +place.map.directory |
| Traffic tab | Show messages beside scene tools and in Plan under Between buildings | 1 → 1 | place.map.traffic, +place.map.plan-traffic |

## Discovery, attention and projects

| Today | Proposed place | Presses today → proposed | Check |
| --- | --- | --- | --- |
| Online, working, idle, waiting counts | Machines heading and request count, preserve denominator and stale states | 0 → 0 | place.map.campus-working |
| Project across machines, All projects | Filter button then project select, clear active project | 2 → 3, clear 2 → 1 | +place.map.filter-project |
| Places search, Enter first match, visit result | Search at the top, same keyboard and result actions | 3 → 2 plus typing | +place.map.find |
| Needs you / On a break filters | Filters next to search, active chip clears | 2 → 2, clear 1 → 1 | +place.map.filter-state |
| No matches, result count and Show more | Search results, same pagination | 0 / 1 → 0 / 1 | +place.map.results |
| Needs you request name, action, machine, project, wait | First section after search. First rows stay steady, Show more remains | 0 / 1 → 0 / 1 | +place.map.needs |
| Open station by waiting name, or focus waiting roof/floor chip | Card title or the same chip | 1 → 1 | +place.map.waiting-agent |
| Answer, Review for a viewer, close request, refusal notice | Same request card, read-only path and focus return. Never duplicate a request already open beside it | 1 → 1 to inspect | +place.map.answer, +place.map.review |
| Sidebar already on Needs you | Keep one named link to that sidebar, no second approval | 1 → 1 | +place.map.needs-sidebar |
| Phone Answer or sticky agent Answer | Agent screen, existing guards and confirmations | 1 → 1 | +phone.map.answer |
| Stalled and ended task rows, timer, task name | Under requests, visit agent or former floor | 1 → 1 | +place.map.stalled |
| Just now rows, older time, change or message route | After Machines, same visit when a place exists | 1 → 1 | +place.map.recent |
| Project work, task totals, progress, empty state | Under Just now, select project and scope campus | 1 → 1 | +place.map.project-work |
| Project menu and removal, removed list, restore | Beside project and under Removed projects, same confirmation and running-agent restriction | menu 1 → 1, restore 2 → 2 | +place.map.project-menu, +place.map.restore |
| Project locations and board | Scoped machine row, project button and board link with return focus | 1 → 1 | +place.map.locations, +place.map.board |
| Between buildings, totals, latest route, no messages | Between buildings with feed switch and selected route | 1 → 1 | +place.map.between |
| Returning agent, going to board, at board | Keep both moving tag and directory row with task | 1 → 1 | +place.map.recall |

## Scene, details and movement

| Today | Proposed place | Presses today → proposed | Check |
| --- | --- | --- | --- |
| Title, building and agent count, selected project | Scene head and Plan heading | 0 → 0 | +place.map.title |
| Legend and keyboard hints | Named help or accessible question button, scroll inside narrow scene | 1 → 1 | +place.map.legend |
| Machine tag and building, online or last seen | Same target, plus machine row. A single floor opens directly | 1 → 1 | place.map.machine-colour, +place.map.machine |
| Select building, floor, all floors | Keep selects in details. List machines, project chips and floor rows in Plan | 2 → 2 via select, 2 → 1 via project | +place.map.floor |
| Open machine page | In machine details, same link | 1 → 1 | +place.map.open-machine |
| Campus / building / floor breadcrumb | Above scene and details. Keep current item and back to floor | 1 → 1 | +place.map.crumbs |
| Desk tag, character, agent list, Open agent | Select and inspect. Open from selected tag or details | 2 → 2 | +place.map.desk, +place.map.open-agent |
| Agent context menu | Keep the same pointer and keyboard menu on supported agent targets | 1 → 1 | +place.map.agent-menu |
| State, duration, current work, offline last known, branch, workspace, model, parent, assigned tasks, checkpoint, held paths | Agent detail, preserve each condition and empty or missing data | 0 → 0 | +place.map.agent-detail |
| Open changes and unread chat | Existing actions in agent detail, chat stays separate from Needs you | 1 → 1 | +place.map.changes, +place.map.chat |
| Floor board tag, columns, file totals, leases, open board | Task wall and details including hidden counts and empty state | 1 → 1 | +place.map.task-wall |
| Overflow machines, floors and agents, +N | Show all opens complete directory in context, never a capped set | 1 → 1 | +place.map.overflow |
| Inspect, orbit, pinch, wheel, arrows, plus and minus | Preserve canvas focus and gesture help | 1 → 1 | +place.map.camera |
| Reset camera, Top view, Perspective, Full screen, Exit full screen | Camera controls, narrow Camera menu. Full screen only if available | wide 1 → 1, narrow 2 → 2 | +place.map.view |
| Tour, Stop tour, stop counter, overflow, Escape | Same actions and interruption on camera input | 1 → 1 | +place.map.tour |
| Pause and resume motion | Same control. Reduced motion keeps indicators steady | 1 → 1 | +place.map.motion |
| Time, local time, day, evening, night | Time with visible value. Keep narrow Time and labels disclosure | 2 → 2, narrow 3 → 3 | +place.map.time |
| Labels on campus and building, compact, full, needs only | Labels with value, same saved mode | 2 → 2, narrow 3 → 3 | +place.map.labels |
| Floor labels, busiest, all, needs only, none | Same field with floor-specific choices | 2 → 2 | +place.map.floor-labels |
| Enter walk, exit, return to entrance | Camera actions on a floor. Hide incompatible tour or route actions | 1 → 1, narrow 2 → 2 | +place.map.walk |
| Forward, back, left, right, turn left/right, E to inspect or open board | Walk pad, pointer capture and keyboard, reticle with target name | 1 → 1 | +place.map.walk-target |

## Messages, repository and flat views

| Today | Proposed place | Presses today → proposed | Check |
| --- | --- | --- | --- |
| Here / all messages, newest changes, channel, empty state | Same scope control inside messages | 1 → 1 | +place.map.messages-scope |
| Show route, close route, sender and recipient | Message row and route caption, preserve named endpoints | 1 → 1 | +place.map.route, +place.map.endpoints |
| GitHub building or panel row | Both entries remain, including a crowded phone with no building tag | 1 → 1 | +place.map.github |
| Repository project, existing GitHub controls, drafts, investigate and board receipt | Keep ProjectGitHub, project selector and return destination | selector 2 → 2, board 1 → 1 | +place.map.github-project |
| Local history, workspace selector, Check now, no history and errors | Keep workspace and refresh in GitHub details | 2 / 1 → 2 / 1 | +place.map.history |
| Fleet / Team, Projects / Machines, labels | Map tools, all existing choices and saved settings | segment 1 → 1, select 2 → 2 | machines.map.canvas, +place.map.fleet |
| Machine link, project board or list, agent marker, helpers, folded list and numbered key | Same flat map, keyboard actions and tooltips | 1 → 1 per visible target | +place.map.marker |
| Quiet and removed projects, removal prompt, put back | Map footer and existing safety checks | 2 → 2 before confirmation | +place.map.quiet |
| Team project, machine, running only | Team tools including all machines and no role | 2 / 1 → 2 / 1 | +place.map.team |
| Team card, task and keyboard navigation | Open agent or board task, preserve focus and disabled actions | 1 → 1 | +place.map.team-task |

## Coverage boundaries

Keep the existing eight Office and phone row ids. The colour row arrives with the separate scene change. New ids above are proposed for the navigation change. Use deterministic demo states for the offline, WebGL failure, viewer, request, caps, walking and route checks. Never grant a live request to exercise a control. Test both languages, both schemes, large text, keyboard and touch. scripts/e2e-frame.mjs, phone tests, the tools menu and palette assertions must change together with entry names.

## Word inventory

English and Turkish source from the two office.ftl and web.ftl pairs. Keep the current wording unless a replacement is proposed in the last column. Preserve variable and plural behaviour. Shared dialogs, board, agent menu and GitHub retain their own copy. Plan is a new choice in both languages.

| Key | English now | Turkish now | Proposed destination or wording |
| --- | --- | --- | --- |
| approval-review | Review | İncele | State and request cards |
| machine-offline | Offline | Çevrimdışı | State and request cards |
| machine-online | Online | Çevrimiçi | State and request cards |
| map-agent | { $name }, { $state } | { $name }, { $state } | Map · Fleet |
| map-hub | Your Agora | Agora'nız | Map · Fleet |
| map-label | A map of { $machines -> [one] 1 machine *[other] { $machines } machines } and { $agents -> [one] 1 agent *[other] { $agents } agents } | { $machines } makine ve { $agents } ajanın haritası | Map · Fleet |
| map-labels-busiest | Busiest | En meşgul | Map · Fleet |
| map-labels-more | +{ $count } | +{ $count } | Map · Fleet |
| map-labels-more-title | { $count -> [one] 1 more agent *[other] { $count } more agents } | { $count } ajan daha | Map · Fleet |
| map-legend | How to read the map | Harita nasıl okunur | Map · Fleet |
| map-legend-line | Belongs to | Bağlı olduğu yer | Map · Fleet |
| map-legend-message | Message in flight | Yoldaki mesaj | Map · Fleet |
| map-link | Map | Harita | Map · Fleet |
| map-machine-offline | { $name } (offline) | { $name } (çevrimdışı) | Map · Fleet |
| map-message | { $from } to { $to }: { $text } | { $from } → { $to }: { $text } | Map · Fleet |
| map-other | Other | Diğer | Map · Fleet |
| map-panel | Map | Harita | Map · Fleet |
| map-tab-fleet | Overview | Genel bakış | Map · Fleet |
| map-tab-team | Team | Ekip | Map · Fleet |
| map-tabs | What the map shows | Haritanın gösterdiği | Map · Fleet |
| map-task | Task: { $text } | Görev: { $text } | Map · Fleet |
| map-window-back | Back to the window | Pencereye dön | Map · Fleet |
| office-activity | Traffic | Trafik | Show messages / Mesajları göster |
| office-agent | Agent | Ajan | Directory |
| office-agent-branch | Branch | Dal | Agent detail |
| office-agent-changes | { $count -> [one] 1 file changed in its workspace *[other] { $count } files changed in its workspace } | { $count -> [one] Çalışma alanında 1 dosya değişti *[other] Çalışma alanında { $count } dosya değişti } | Agent detail |
| office-agent-checkpoint | Checkpoint: | Ara kayıt: | Agent detail |
| office-agent-checkpoint-at | Checkpoint ({ $time }): | Ara kayıt ({ $time }): | Agent detail |
| office-agent-model | Model | Model | Agent detail |
| office-agent-parent | Started by | Başlatan | Agent detail |
| office-agent-tasks | Assigned tasks | Atanmış görevler | Agent detail |
| office-agent-workspace | Workspace | Çalışma alanı | Agent detail |
| office-agents | { $count -> [one] One agent *[other] { $count } agents } | { $count } ajan | Directory |
| office-all-floors | All floors | Tüm katlar | Directory |
| office-answer | Answer | Yanıtla | Request card |
| office-answer-for | Answer { $name }'s request | { $name } isteğini yanıtla | Request card |
| office-asked-earlier | Asked earlier | Daha önce sordu | Request card |
| office-asked-now | Asked just now | Az önce sordu | Request card |
| office-asks-delete | wants to delete something | bir şey silmek istiyor | Request card |
| office-asks-edit | wants to change a file | bir dosyayı değiştirmek istiyor | Request card |
| office-asks-fetch | wants to open a web address | bir web adresini açmak istiyor | Request card |
| office-asks-other | asks your permission | iznini istiyor | Request card |
| office-asks-read | wants to read a file | bir dosyayı okumak istiyor | Request card |
| office-asks-run | wants to run a command | bir komut çalıştırmak istiyor | Request card |
| office-asks-skip | wants to stop asking you | size sormayı bırakmak istiyor | Request card |
| office-asks-start | wants to start another agent | başka bir ajan başlatmak istiyor | Request card |
| office-back-floor | Back to { $name } | { $name } katına dön | Agent detail |
| office-board | Project board | Proje görevleri | Floor board |
| office-board-count-claimed | { $count } in progress | { $count } devam ediyor | Floor board |
| office-board-count-done | { $count } done | { $count } bitti | Floor board |
| office-board-count-open | { $count } in backlog | { $count } yapılacak | Floor board |
| office-board-count-review | { $count } in review | { $count } incelemede | Floor board |
| office-breadcrumb | Current location | Şu anki konum | Office navigation and scene |
| office-breaks | On a break | Molada | Search and filters |
| office-camera-perspective | Perspective | Perspektif | Scene controls |
| office-camera-plan | Top view | Tepeden görünüm | Scene controls |
| office-campus | Campus | Kampüs | Overview |
| office-campus-all-projects | All projects | Tüm projeler | Overview |
| office-campus-buildings | { $count -> [one] One building online *[other] { $count } buildings online } | { $count -> [one] Bir bina çevrimiçi *[other] { $count } bina çevrimiçi } | Overview |
| office-campus-buildings-some | { $online } of { $count -> [one] 1 building *[other] { $count } buildings } online | { $count } binadan { $online } tanesi çevrimiçi | Overview |
| office-campus-idle | { $count } idle | { $count } boşta | Overview |
| office-campus-locations | Project locations | Projenin bulunduğu binalar | Overview |
| office-campus-no-locations | No machines have this project open | Bu proje hiçbir makinede açık değil | Overview |
| office-campus-no-routes | No recent messages between buildings | Binalar arasında yakın zamanda mesaj yok | Overview |
| office-campus-no-work | No active tasks | Etkin görev yok | Overview |
| office-campus-project | Project across machines | Makineler arası proje görünümü | Filter by project / Projeye göre filtrele |
| office-campus-route-count | { $count -> [one] One recent delivery *[other] { $count } recent deliveries } | Son teslimatlar ({ $count }) | Overview |
| office-campus-routes | Between buildings | Binalar arası trafik | Overview |
| office-campus-task-count | { $count -> [one] One active task *[other] { $count } active tasks } | { $count } etkin görev | Overview |
| office-campus-work | Project work | Proje işleri | Overview |
| office-campus-working | { $count } working | { $count } çalışıyor | Overview |
| office-changed-now | just now | az önce | Recent activity |
| office-close-route | Close route | Rotayı kapat | Messages |
| office-controls | Click to inspect · Drag to orbit · Scroll or pinch to zoom | İncelemek için tıklayın · Döndürmek için sürükleyin · Yakınlaşmak için kaydırın veya iki parmak kullanın | Office navigation and scene |
| office-controls-touch | Tap to inspect · Drag to orbit · Pinch to zoom | İncelemek için dokunun · Döndürmek için sürükleyin · Yakınlaşmak için iki parmak kullanın | Office navigation and scene |
| office-count | { $count -> [one] One building *[other] { $count } buildings } · { $agents -> [one] One agent *[other] { $agents } agents } | { $count } bina · { $agents } ajan | Office navigation and scene |
| office-directory | Directory | Rehber | Search and filters |
| office-empty-building | No project floors on this machine | Bu makinede proje katı yok | Directory |
| office-empty-floor | No agents on this floor | Bu katta ajan yok | Directory |
| office-exit-fullscreen | Exit full screen | Tam ekrandan çık | Scene controls |
| office-fields | Time and labels | Zaman ve etiketler | Scene controls |
| office-files-short | { $count -> [one] 1 file *[other] { $count } files } | { $count -> [one] 1 dosya *[other] { $count } dosya } | Agent detail |
| office-floor | Floor | Kat | Directory |
| office-floor-files | { $count -> [one] 1 file changed in the workspace its agents share *[other] { $count } files changed in the workspace its agents share } | { $count -> [one] Ajanlarının paylaştığı çalışma alanında 1 dosya değişti *[other] Ajanlarının paylaştığı çalışma alanında { $count } dosya değişti } | Floor board |
| office-floors | { $count -> [one] One floor *[other] { $count } floors } | { $count } kat | Directory |
| office-fullscreen | Full screen | Tam ekran | Scene controls |
| office-just-now | Just now | Az önce | Recent activity |
| office-labels | Labels | Etiketler | Scene controls |
| office-labels-all | All | Tümü | Scene controls |
| office-labels-busiest | Busiest { $count } | En meşgul { $count } | Scene controls |
| office-labels-compact | Compact | Kısa | Scene controls |
| office-labels-full | Full | Tam | Scene controls |
| office-labels-more | { $count -> [one] One more agent: show it in Places *[other] { $count } more agents: show them in Places } | { $count -> [one] Bir ajan daha: Rehber'de göster *[other] { $count } ajan daha: Rehber'de göster } | Scene controls |
| office-labels-needs-only | Needs you only | Yalnızca sizi bekleyenler | Scene controls |
| office-labels-none | None | Hiçbiri | Scene controls |
| office-last-change | Last change | Son değişiklik | Scene label |
| office-last-known | Last known: { $state } | Son bilinen: { $state } | Agent detail |
| office-leases-more | { $count -> [one] and one more *[other] and { $count } more } | { $count -> [one] ve bir tane daha *[other] ve { $count } tane daha } | Floor board |
| office-legend | How to read the map | Haritayı okuma | Map key and controls / Simgeler ve kontroller |
| office-legend-board | The task wall | Görev duvarı | Help |
| office-legend-board-means | The project's tasks, with how many are in Backlog, In progress, Review and Done; its label opens the project's tasks | Projenin görevleri: Yapılacak, Devam ediyor, İnceleme ve Bitti sütunlarında kaç görev olduğu; etiketi projenin görevlerini açar | Help |
| office-legend-building | A building | Bina | Help |
| office-legend-building-means | One of your machines | Makinelerinden biri | Help |
| office-legend-desk | A desk | Masa | Help |
| office-legend-desk-means | An agent working on that project | O projede çalışan bir ajan | Help |
| office-legend-floor | A floor | Kat | Help |
| office-legend-floor-means | A project open on that machine | O makinede açık bir proje | Help |
| office-legend-garden | The garden | Bahçe | Help |
| office-legend-garden-means | Agents with nothing to do take a break here | İşi olmayan ajanlar burada mola verir | Help |
| office-legend-github-means | Your projects' pull requests and issues | Projelerinin pull request ve issue'ları | Help |
| office-legend-hub-means | Where your machines meet: messages between machines go through it | Makinelerinin buluştuğu yer: makineler arası mesajlar oradan geçer | Help |
| office-legend-keys | Camera keys | Kamera tuşları | Help |
| office-legend-keys-means | With the scene focused: the arrows move the view, Shift with an arrow turns it, and + and − (or Page Up and Page Down) zoom. | Sahne seçiliyken: ok tuşları görünümü kaydırır, Shift ile ok tuşu döndürür, + ve − (ya da Page Up ve Page Down) yakınlaştırıp uzaklaştırır. | Help |
| office-legend-lights | Floor lights | Kat ışıkları | Help |
| office-legend-lights-means | Amber when an agent on that floor needs you, the working colour while one works | O katta sizi bekleyen bir ajan varsa kehribar rengi, çalışan varsa çalışma rengi | Help |
| office-legend-offline | Offline machine | Çevrimdışı makine | Help |
| office-loading | Opening the map… | Harita açılıyor… | Office navigation and scene |
| office-machine | Building | Bina | Directory |
| office-message-empty | No recent messages here | Burada yakın zamanda mesaj yok | Messages |
| office-message-route | { $from } → { $to } | { $from } → { $to } | Messages |
| office-messages-all | All messages | Tüm mesajlar | Messages |
| office-messages-here | At this location | Bu konumdakiler | Messages |
| office-more-agents | { $count -> [one] One more agent here has no desk on the map. *[other] { $count } more agents here have no desk on the map. } | { $count -> [one] Buradaki bir ajanın daha haritada masası yok. *[other] Buradaki { $count } ajanın daha haritada masası yok. } | Search and filters |
| office-more-buildings | { $count -> [one] One more machine is not on the map. *[other] { $count } more machines are not on the map. } | { $count -> [one] Bir makine daha haritada yok. *[other] { $count } makine daha haritada yok. } | Search and filters |
| office-more-floors | { $count -> [one] One more project of this machine is not shown. *[other] { $count } more projects of this machine are not shown. } | { $count -> [one] Bu makinenin bir projesi daha gösterilmiyor. *[other] Bu makinenin { $count } projesi daha gösterilmiyor. } | Search and filters |
| office-more-show | Show in Places | Rehber'de göster | Show all / Tümünü gör |
| office-more-tags | { $count -> [one] One more machine *[other] { $count } more machines } | { $count -> [one] Bir makine daha *[other] { $count } makine daha } | Search and filters |
| office-navigation | Map navigation | Haritada gezinme | Office navigation and scene |
| office-needs-open-sidebar | Open Needs you in the sidebar | Sizi bekleyenleri kenar çubuğunda aç | Request card |
| office-needs-wait | { $count } agents wait: { $names } | { $count } ajan bekliyor: { $names } | Request card |
| office-needs-wait-more | { $count } agents wait: { $names } and { $left } more | { $count } ajan bekliyor: { $names } ve { $left } ajan daha | Request card |
| office-offline-agents | { $count -> [0] Offline [one] Offline · one agent *[other] Offline · { $count } agents } | { $count -> [0] Çevrimdışı [one] Çevrimdışı · bir ajan *[other] Çevrimdışı · { $count } ajan } | Scene label |
| office-on-break | on a break in the garden | bahçede mola veriyor | Agent detail |
| office-open-agent | Open agent | Ajanı aç | Agent detail |
| office-open-board | Open project board | Proje görevlerini aç | Floor board |
| office-open-changes | Open changes | Değişiklikleri aç | Agent detail |
| office-open-machine | Open machine | Makineyi aç | Directory |
| office-panel-hide | Hide the panel | Paneli gizle | Office navigation and scene |
| office-panel-show | Show the panel | Paneli göster | Office navigation and scene |
| office-pause | Pause motion | Hareketi duraklat | Scene controls |
| office-places | Places | Rehber | Search and machine list / Arama ve makine listesi |
| office-play | Resume motion | Hareketi sürdür | Scene controls |
| office-recall-board | At the project board | Görev tahtasında | Agent recall |
| office-recall-returning | Coming in from the garden | Bahçeden dönüyor | Agent recall |
| office-recall-to-board | Walking to the board | Görev tahtasına gidiyor | Agent recall |
| office-recalls | Returning to work | İşe dönen ajanlar | Agent recall |
| office-recent | Recent messages | Son mesajlar | Recent activity |
| office-reset | Reset camera | Kamerayı sıfırla | Scene controls |
| office-result-count | Showing { $count } of { $total } results | { $total } sonuçtan { $count } tanesi gösteriliyor | Search and filters |
| office-route-arrow | → | → | Messages |
| office-route-between | { $from } → { $to } | { $from } → { $to } | Messages |
| office-route-caption | Message route | Mesaj rotası | Messages |
| office-route-channel | Channel | Kanal | Messages |
| office-route-in | In { $machine } | { $machine } içinde | Messages |
| office-route-recipient | Recipient | Alıcı | Messages |
| office-route-sender | Sender | Gönderen | Messages |
| office-scene | 3D map. Drag to orbit, scroll or pinch to zoom, use arrow keys to move, and + and − to zoom. | 3B harita. Döndürmek için sürükleyin, yakınlaşmak için kaydırın veya iki parmak kullanın, hareket etmek için ok tuşlarına, yakınlaşıp uzaklaşmak için + ve − tuşlarına basın. | Office navigation and scene |
| office-search | Find a building, floor, or agent | Bina, kat veya ajan bulun | Find machine, project or agent / Makine, proje veya ajan ara |
| office-search-empty | No matching places | Eşleşen konum yok | Search and filters |
| office-show-more | Show more | Daha fazla göster | Search and filters |
| office-show-route | Show route | Rotayı göster | Messages |
| office-stalled | Stalled | Durdu | Stalled work |
| office-stalled-ended | ended { $when } | { $when } bitti | Stalled work |
| office-stalled-ended-unknown | ended | bitti | Stalled work |
| office-stalled-for | Idle for { $time } while a task it holds is in progress | Üzerindeki görev sürerken { $time } boyunca boşta | Stalled work |
| office-stalled-note | Idle while a task it holds is in progress | Üzerindeki görev sürerken boşta | Stalled work |
| office-stalled-time | idle { $time } | { $time } boşta | Stalled work |
| office-tally-finished | { $count -> [one] One agent has finished *[other] { $count } agents have finished } | { $count -> [one] Bir ajan bitirdi *[other] { $count } ajan bitirdi } | Scene label |
| office-tally-idle | { $count -> [one] One agent is idle *[other] { $count } agents are idle } | { $count -> [one] Bir ajan boşta *[other] { $count } ajan boşta } | Scene label |
| office-tally-needs-you | { $count -> [one] One agent needs you *[other] { $count } agents need you } | { $count -> [one] Bir ajan sizi bekliyor *[other] { $count } ajan sizi bekliyor } | Scene label |
| office-tally-working | { $count -> [one] One agent is working *[other] { $count } agents are working } | { $count -> [one] Bir ajan çalışıyor *[other] { $count } ajan çalışıyor } | Scene label |
| office-task-claimed | In progress | Devam ediyor | Floor board |
| office-task-done | Done | Bitti | Floor board |
| office-task-open | Backlog | Yapılacak | Floor board |
| office-task-review | Review | İnceleme | Floor board |
| office-tasks-empty | No tasks on this project board | Bu projede görev yok | Floor board |
| office-time-auto | Follow my local time | Yerel saatime uy | Local time / Yerel saat |
| office-time-day | Day | Gündüz | Scene controls |
| office-time-evening | Evening | Akşam | Scene controls |
| office-time-label | Time | Zaman | Scene controls |
| office-time-night | Night | Gece | Scene controls |
| office-title | Map | Harita | 3D office / 3B ofis |
| office-tour | Tour | Tur | Scene controls |
| office-tour-more | { $count } more in Places | Yerler'de { $count } tane daha | Scene controls |
| office-tour-stop | Stop tour | Turu durdur | Scene controls |
| office-tour-stop-label | { $step }/{ $total } · { $title } | { $step }/{ $total } · { $title } | Scene controls |
| office-unavailable | 3D is unavailable on this device. You can still use the list beside it. | Bu cihazda 3B görüntü kullanılamıyor. Yanındaki listeyi kullanabilirsiniz. | Office navigation and scene |
| office-unread-agents | { $count -> [one] One agent has Team chat messages it has not read *[other] { $count } agents have Team chat messages they have not read } | { $count -> [one] Bir ajanın okumadığı Ekip sohbeti mesajı var *[other] { $count } ajanın okumadığı Ekip sohbeti mesajı var } | Agent detail |
| office-view | 3D | 3B | Office navigation and scene |
| office-view-menu | Camera views | Kamera görünümleri | Camera / Kamera |
| office-visit-recipient | Recipient | Alıcı | Messages |
| office-visit-recipient-for | Visit the recipient, { $name } | Alıcıya git: { $name } | Messages |
| office-visit-sender | Sender | Gönderen | Messages |
| office-visit-sender-for | Visit the sender, { $name } | Gönderene git: { $name } | Messages |
| office-waiting | Needs you ({ $count }) | Sizi bekliyor ({ $count }) | Search and filters |
| office-waiting-for | Waiting { $time } | { $time } bekliyor | Request card |
| office-walk-back | Move back | Geri git | Walk |
| office-walk-enter | Walk inside | İçeride yürü | Walk |
| office-walk-exit | Leave walk | Yürüyüşten çık | Walk |
| office-walk-forward | Move forward | İleri git | Walk |
| office-walk-help | WASD to move · Drag to look · E to inspect · Esc to leave | WASD: yürü · Sürükle: etrafa bak · E: incele · Esc: çık | Walk |
| office-walk-inspect-agent | Inspect { $name } | { $name } adlı ajanı incele | Walk |
| office-walk-left | Move left | Sola git | Walk |
| office-walk-pad | Walk controls | Yürüyüş kontrolleri | Walk |
| office-walk-reset | Return to entrance | Girişe dön | Walk |
| office-walk-right | Move right | Sağa git | Walk |
| office-walk-scene | Walking view. Use WASD to move or the arrow keys to walk and turn. Drag to look. Press E or Enter to inspect, and Escape to leave walking view. | Yürüyüş görünümü. WASD ile ilerleyin ya da ok tuşlarıyla yürüyün ve dönün. Bakmak için sürükleyin. İncelemek için E veya Enter, yürüyüşten çıkmak için Esc tuşuna basın. | Walk |
| office-walk-turn-left | Turn left | Sola dön | Walk |
| office-walk-turn-right | Turn right | Sağa dön | Walk |
| office-workspace | Workspace | Çalışma alanı | Directory |
| shell-place-office | Map | Harita | Office / Ofis |
| state-finished | Finished | Bitti | State and request cards |
| state-idle | Idle | Boşta | State and request cards |
| state-needs-you | Needs you | Sizi bekliyor | State and request cards |
| state-working | Working | Çalışıyor | State and request cards |
| team-map-all-machines | All machines | Tüm makineler | Map · Team |
| team-map-bound | This run | Bu çalışma | Map · Team |
| team-map-bound-hint | Its role belongs to the run you see now. | Rolü şu anda gördüğünüz çalışmaya ait. | Map · Team |
| team-map-empty | No agent works on this project yet. | Bu projede henüz çalışan bir ajan yok. | Map · Team |
| team-map-label | The project's team | Projenin ekibi | Map · Team |
| team-map-machine | Machine | Makine | Map · Team |
| team-map-no-leader | No leader yet. Roles are given in the board's Team tab. | Henüz lider yok. Rolleri Projeler bölümündeki Ekip sekmesinde belirleyebilirsiniz. | Map · Team |
| team-map-no-project | No project yet. | Henüz proje yok. | Map · Team |
| team-map-no-role | No role | Rolü yok | Map · Team |
| team-map-open | Open { $name } | { $name } ajanını aç | Map · Team |
| team-map-owner | Owner | Sahip | Map · Team |
| team-map-owner-you | You · owner | Siz · sahip | Map · Team |
| team-map-project | Project | Proje | Map · Team |
| team-map-running-only | Running only | Yalnızca çalışanlar | Map · Team |
| team-map-stale | This team may be out of date until the window catches up. | Pencere yetişene kadar bu ekip güncel olmayabilir. | Map · Team |
| team-map-stopped | Stopped | Durdu | Map · Team |
