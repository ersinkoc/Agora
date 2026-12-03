# The guides tried on Linux by a newcomer, 2026-12-03 (M4.6, t-932)

GMKtec ran Ubuntu 26.04.1 LTS on x86_64. The guides came from `dadf85b0ce5dbeb901b75504dcca9b5158122ca4`. The public installer fetched the signed **0.3.52** release. The product checks used that installed binary and its embedded window.

The installer ran with an empty disposable home. The hub, two node homes, projects and Chromium profile ran in a separate Linux network namespace. The two nodes linked over loopback. The namespace had no non-loopback interface, so automatic discovery on a physical LAN remains untested. I declined the login service. The board used `agora-fake-agent --adapter` and its ordinary mesh tools in place of paid agent sessions.

## Install

| Guide step | Observed on Linux |
| --- | --- |
| [1. Install the program](../guides/install.md#1-install-the-program) | `curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh \| sh` fetched `x86_64-unknown-linux-gnu`, verified the checksum and release signature, and installed 0.3.52. In the empty profile without a configured shell the PATH line went to `~/.profile`. The guide shows `~/.bashrc` as its example. |
| [2. Set up this machine](../guides/install.md#2-set-up-this-machine) | The three choices, network and resume questions, hub and node start, and login question appeared in the documented order. After I declined the login service in the headless trial, bare `agora` opened the terminal client. `agora web` then printed the one-time browser address. |
| [3. First look](../guides/install.md#3-the-first-look-at-the-window) | Chromium rejected the scratch certificate with `net::ERR_CERT_AUTHORITY_INVALID`. In a disposable context for that site, the sign-in link opened the window. The fingerprint on **Confirm your Agora’s address** matched `agora hub fingerprint`. Confirm closed the card. Home displayed “Your machines are ready. Start the first agent.” and both documented actions. |
| Everyday commands | `agora status` showed the local hub and connected node at 0.3.52. The browser closed between steps while both stayed running. The scratch restart was also exercised during the machine guide. |

## Add a machine

| Guide step | Observed on Linux |
| --- | --- |
| [1. Listen on your network](../guides/add-a-machine.md#1-let-the-hubs-machine-listen-on-your-network) | The isolated hub gave its loopback warning and supplied an explicit local join address. Plain `agora --listen 127.0.0.1:17443` printed the saved address and then opened the terminal client. The hub used the new port after `agora down` and restart. The local node still dialled its previous link, as reproduced below with an address change and the original port. |
| [2. Open the hub](../guides/add-a-machine.md#2-open-the-hub-for-new-machines) | After restoring the original address, `agora pair open` printed the 10-minute window, fingerprint, local address and waiting line. I tried the terminal route. |
| [3–4. Join and compare](../guides/add-a-machine.md#3-join-from-the-new-machine) | Bare `agora join` reported that no hub answered in the loopback-only namespace and suggested an explicit address. `agora join 127.0.0.1:7443 --id guide-peer` showed the same number on both terminals. After comparison and approval the second node joined, and `agora pair status` said “Closed to new machines.” The trust prompt offered several devices at once. I declined the batch and selected only the compared browser with `agora node trust --from-hub --yes --fingerprint FP`. |
| [5. Start the new machine](../guides/add-a-machine.md#5-start-the-new-machine) | The headless branch `agora --ui none` asked about resume and started the node. `agora status` showed it connected as `guide-peer`, and the window listed it online. |

The local node retained the old hub address when I changed the listener on the already running first machine. The following commands reproduced the problem in the same scratch configuration at the original port:

```sh
agora --listen 127.0.0.2:7443 --ui none
agora down
agora --ui none
agora status
```

The hub accepted connections on `127.0.0.2:7443` and the old socket refused them. The third command exited 1 with “This machine did not connect to its hub within 20 s.” Status gave `not connected to wss://localhost:7443` and `Connection refused (os error 111)`. I stopped it and restored `127.0.0.1:7443` with the same state. The local node connected again.

## Start an agent

| Guide step | Observed on Linux |
| --- | --- |
| [1–2. Open the start window and choose a folder](../guides/add-an-agent.md#1-open-start-an-agent) | Home opened **Start an agent** with **Working folder**. Choosing the fixture folder on the first attempt showed the documented browser-trust hint. **Settings → This device → Name and fingerprint** displayed the browser fingerprint. |
| Trust the browser | Interactive `agora node trust --from-hub` offered both the terminal client's device, created during first setup, and the Chromium device. The single confirmation covered the whole list. I declined it and used the exact-fingerprint form above. Choosing the folder again reached agent selection. |
| [3. Choose and start](../guides/add-an-agent.md#3-choose-the-agent-and-start) | **Shell** opened in its own tab and showed a live terminal prompt. The selected Shell had no **How it acts** control. `agora agent list` showed it running, and `agora agent stop AGENT_ID` closed it. |

## The task board

The two fake agents had the same checkout identity. Calls to their real mesh sockets stood in for model requests.

- [Steps 1–2](../guides/board.md#1-ask-an-agent-for-tasks) worked. `task_create` made the cards. **Projects → Tasks** displayed **Backlog**, **Doing** and **Done**.
- [Steps 3–4](../guides/board.md#3-give-a-task-to-an-agent) worked across the two scratch nodes. **Give to an agent** listed the peer, and **Give the task** returned **Sent to …**. The card moved to **Doing** and the recipient's `task_complete` moved it to **Done**.
- The start window for the ordinary Git checkout showed no **Project identity** label. The fake agent's `workspace_status` returned the actual project ID for `agora hub task-review enable PROJECT_ID`. This is the same guide gap reported by the [macOS trial](2026-12-03-guides-macos.md).

- In the first attempt just after enabling Review, the column appeared but showed zero reports. The browser check timed out after 15 seconds waiting for **Read report** on the submitted card. On a fresh task with Review already enabled, `task_claim` and `task_complete` returned `{"ok":true}` and `task_list` returned `status: review`. **Read report → Accept** moved that card to **Done**. The first attempt's cause remains unverified.

## Findings sent to Blackview

1. **Install, step 2.** Describe the terminal-client fallback on headless Linux and give `agora web` there. The documented URL appeared after that command in this trial.
2. **Add a machine, step 1.** Plain `agora --listen ADDRESS` opens the selected interface after saving. On headless Linux this was the terminal client. The reader needs to know how to get back to the terminal. The local node held on to the old hub address after the documented restart.
3. **Start an agent, step 2, and Add a machine, step 4.** A single trust prompt can cover several devices. Show how to select only the compared fingerprint when the list includes a device the reader did not verify.
4. **Start an agent, step 3.** Qualify **How it acts** by the selected agent kind. Shell did not offer it.
5. **The task board, Review.** Give a way to find the project ID for an ordinary Git checkout. An agent's `workspace_status` worked in the trial.
