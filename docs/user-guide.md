# Alena user guide

## Install
1. Build: `scripts/package.sh` creates `dist/Alena-<version>.dmg` and its `.sha256`.
2. Verify: `cd dist && shasum -a 256 -c Alena-<version>.dmg.sha256`.
3. Drag `Alena.app` to Applications.

The build is ad-hoc signed and not notarized. Gatekeeper will refuse a copy downloaded from the internet. Build it on the Mac that runs it.

Command line, optional and manual: `ln -s /Applications/Alena.app/Contents/Resources/alena ~/bin/alena`.

## First run
Choose starter widgets or **Try the demo**. The demo uses a separate data folder. Agents, the assistant and notifications stay off until you turn them on.

## Daily use
- **Today / Inbox / Workspaces**: add, check off and edit tasks. Agent "idle" or "done" never completes a task; you review the report.
- **Write to an agent**: the bottom of the assistant widget. Run `herdr`, start `claude` inside it, press *Connect Herdr*, type and press *Send*. The text goes into that terminal; the widget shows the agent's recent screen, refreshed every two seconds and never stored. Permission prompts are answered in the terminal. The assistant mode stays as you set it.
- **One widget**: the six menus, the current view and the message box are in a single translucent window.
- **Projects**: the folder menu in the widget header. *Add project…* asks for a folder, creates its workspace and starts `claude` there in Herdr (run `herdr` first; answer Claude's trust prompt in the terminal). With a project picked, the task list, delegation and the message box show only that project. Only one Alena app runs per data folder.
- **Six menus** at the top of the widget: Plan, Delegate, Monitor, Approve, Review, Report. Each only changes the view below; nothing is sent or approved by opening one.
- **Settings** has eight groups: General, Workspaces, Widget, Assistant, Voice, Agents, iPhone and Data. While Alena is disconnected they are shown but cannot be changed.
- **Widget**: turn on in Settings → Widget. Drag by the header. Lock it or keep it above other windows there.
- **Agents**: connect a Herdr session, a file inbox or tmux, link it to a workspace, then dispatch with a confirmation.
- **Decisions**: agent requests appear here. Approving needs Touch ID or your password and must be enabled in Settings. Otherwise answer in the agent's own terminal.
- **Assistant**: off by default. *External PM* sends to a coding-agent session you pick. *Internal* uses the Anthropic API with your key, billed by Anthropic. The default model keeps data for 30 days, and server-side model fallback is enabled, so a declined request may be answered by another Claude model. Alena never switches to another model by itself: if the chosen one is unavailable or rate limited, the message fails with the reason and you decide whether to try again. **Check connection** in Settings looks the model up without generating anything.

## Wide view
Drag the widget wider than about 1100 points to get Today and Workspaces on the left, and agents, what needs you and recent runs on the right.

## Brainstorm
Pick a project, then **Brainstorm** in the widget header. Talk the idea through, press **Make tasks**, then tick, rename and assign the proposals to **Agent** or **Me**. The first time, press **Allow**: your messages and what Claude reads go to Anthropic (turn it off again in Settings). Tasks exist only after you press **Create**. This uses your own Claude Code (`claude -p`) in the project folder with read-only tools, so it can read files there but not change them, and what it reads goes to Anthropic as with any Claude Code session. The widget forgets the chat when you quit Alena, and **New chat** starts over. Claude Code itself keeps the session on disk like any other, so `claude -c` in that folder may resume the brainstorm. Assume the project's `CLAUDE.md` is read too.

## Assistant with ChatGPT
Settings → Assistant: set Mode to *Internal* and *Model from* to ChatGPT, press **Sign in with ChatGPT**, then finish in the browser. Messages and selected task titles go to OpenAI. The sign-in imitates the Codex CLI: it is unofficial, can stop working, and OpenAI may restrict the account. **Sign out** removes the tokens from the Keychain. Another app using port 1455 (a Codex sign-in) must be closed first.

### Audit a project
Pick the project in the widget, open the assistant (**Talk** or **Ask Alena…**) and switch on **Let the assistant read this project's files**. Then ask, for example "audit the login flow". Each step appears under your message and is announced in voice mode. The assistant can only read: files Git ignores and files that usually hold credentials (`.env`, keys) are refused, and token-like text is masked. What it reads goes to the model provider, so check that you may send that code. The project must be a Git repository.

### iPhone
The iPhone app (`apps/ios`) shows today's tasks, a calendar, the daily report and lets you talk to the built-in assistant. You build and install it yourself:

1. `brew install xcodegen` (once), then `cd apps/ios && xcodegen generate && open AlenaPhone.xcodeproj`.
2. In Xcode, select the target **AlenaPhone**, then **Signing & Capabilities** and choose your team (your Apple ID). Connect the iPhone, pick it as the destination and press Run. With a free Apple ID the app must be installed again every 7 days.
3. Install Tailscale on the Mac and the iPhone, signed in to the same network, and turn it on.
4. On the Mac: **Settings → iPhone → Allow**, then **Pair a phone**. On the iPhone: **Scan the QR code**.

**Talking hands-free:** open **Talk**, tap the microphone once and speak Indonesian. A pause sends the sentence, the answer is read aloud while the Mac writes it, then the phone listens again. The first time, Apple's Indonesian dictation is downloaded after you agree. **Interrupt** stops the reading. The line under the status names the microphone in use; with a Bluetooth headset connected you can switch to the iPhone's own. Under **Options** you choose the project, **Check before sending** (each sentence waits in the message box) **Talk over answers** (on; turn it off if the phone interrupts itself) and **Type a message**. A sentence whose sound was partly lost, or that the Mac did not confirm, is not sent again by itself: it waits in the message box. Locking the phone, leaving the app or the Talk tab, a phone call, or five minutes without speech closes the microphone; the screen stays on while it listens.

**Better recognition and your chosen voice:** on the Mac, install **Whisper** (574 MB) in **Settings → Voice**. In a talk the sound then goes to the Mac over Tailscale, is turned into text there and is thrown away. If a local voice such as Nina is on, the phone speaks with it. The first sentence of a call may take some ten seconds while the Mac loads Whisper; it uses about 750 MB of memory and is unloaded about two minutes after the last sentence. A talk goes on where it ended, also after closing the app; **Options → New topic** starts afresh.

**Letting Claude do the work:** turn on **Settings → iPhone → The phone may send plans to Claude**, and trust the project's folder once in **Chat**. Talk the change through and say "gas". The assistant shows a plan; tap **Do it (Kerjakan)** to start Claude on the Mac. Saying it is never enough. The card shows the current step, the uncommitted files of the project and **Stop Claude**. When Claude needs a permission, the phone says so and you answer on the Mac. When it is finished, the assistant tells you the result; ask "sampai mana?" at any time. The phone follows only while the app is open; there are no notifications.

The iPhone needs iOS 26 or later, and the Mac needs the same version of Alena.

The phone can add and finish your own tasks and tick their steps. It cannot approve permissions, open Claude chats started on the Mac, or change settings. To ask about code from the phone, turn on **Settings → iPhone → The phone may ask about project files** on the Mac; it only reads, and only projects you allowed there. If the Mac continues a conversation the phone started, the phone's later messages are answered without what was said on the Mac. **Remove** next to a device on the Mac cuts it off at once.

### Look and profile
In Settings, **Profile** changes what is shown first: marketing and design hide the Delegate and Monitor menus and order the tools for that work; nothing is turned off. **Theme** is dark, light, pastel, anime or comic. **Wallpaper** puts your own picture behind the windows, dimmed so text stays readable; the file stays on this Mac.

### Tools menu
**Tools** in the widget holds a month calendar (tasks on their due or planned day, and time blocks) and **Quick links**: web addresses, or files and apps picked with **File or app…**. **Targets** show achieved against target; type the new figure and press Return. **Palettes** hold colours: pick one, **Add colour**, click a swatch to copy its code, right-click to remove it. **Moodboard** shows the pictures of a folder you choose; they are not copied or sent anywhere. With a project selected the tools show that project's items and the ones for all projects.

**MCP** (developer profile) lists the user-wide MCP servers of Claude Code and Codex without starting them; secret values are never shown. To add or remove one, press **Preview**, check the command and the file it changes, then **Apply**. The file is copied to the `mcp-backups` folder in Alena's data folder first. Alena removes the copy after a week.

### Send a plan to Claude
When you have settled what to do, say so ("fix, kerjakan"). The assistant writes a plan card you can edit; **Send to Claude** starts a Claude chat in that project with it. Nothing is sent without the click, and the project folder must already be trusted in **Chat**. While the card is open, Alena says when Claude needs your permission and when it has finished.

### Voice mode
On the Assistant screen (Mode *Internal*, macOS 26 or later), click **Talk** or press ⇧⌘M. In the widget, **Talk** in the header opens the assistant and starts listening. Speech is turned into text on this Mac; only the text goes to the model. The first time, allow the microphone and download Apple's dictation model. The microphone is off outside voice mode; sleep, screen lock and a changed audio device close it.

**Conversation mode** (Settings > Voice):

- **Push to talk** (default): speak, press **Done**, correct the text in the message box, press **Send**. One turn lasts at most 30 seconds.
- **Review first**: a pause ends the turn by itself; the text appears in the message box for you to send.
- **Hands-free**: a pause sends the turn, the answer is read aloud, and it listens again. A turn that was cut at the 30 second limit, lost audio or stops on a word like "dan" or "karena" waits in the message box instead.

A pause of about 1.5 seconds ends a turn: sooner after a plain "iya", later after "eee" or "dan", or if you paused longer before in the same turn; never more than 3 seconds. **Judge pauses with Smart Turn (experimental)** also listens for whether you have finished (install its 9 MB model first).

Without **Talk over the voice to stop it** (Hands-free only), the microphone is shut while a reply plays; press **Interrupt** (⌘.) to stop it. Talking over works only with built-in, USB or Bluetooth sound output; say "stop" or at least two words of your own, "iya" does not interrupt. It stops the voice, not the assistant. The microphone also turns off after 8 seconds without a word (5 minutes in hands-free).

**Voice that speaks** in Settings > Voice changes the voice: the Apple voice, Nina, or one of the 10 voices of Supertonic 3 (5 female, 5 male) after you install it there (129 MB). Supertonic 3 starts speaking later than Nina, because it needs more time per sentence. The choice applies from the next sentence; **Play sample** lets you hear it.

**Style** changes how the assistant words its answers as well as speed and pauses. **Check and repair** beside a model checks its files and downloads them again only if they are damaged.

**Read the answer aloud as it arrives** reads answers to typed messages too. Only one voice plays at a time: a newer answer or the speaker button replaces what is playing. If the local voice fails you see a message; the Apple voice takes over only if you turned on **If the local voice fails, read with the Apple voice**. For a more natural Apple voice, download the Enhanced Indonesian voice in System Settings → Accessibility → Spoken Content → System voice → Manage voices; Alena uses the best one installed. **Diagnostics** in Settings > Voice lists timings only, never what was said.

## Claude chat
Open **Agents → Claude chat**, or press **Chat** in the widget with a project selected. Claude Code must be installed and signed in.

1. Trust the project folder once. Settings and hooks in that folder can run programs without asking.
2. **New chat**, write, press Return. Replies appear as they are written; **Stop** (⌘.) ends the turn.
3. Claude runs in **auto mode**: most commands run at once and only appear as a line in the chat. When Claude Code still asks, a card shows the exact command or change: **Allow once** or **Deny**, and no answer in 10 minutes means denied. With notifications on, Alena tells you when a chat waits; a click opens that chat.
4. Attach files with the paperclip, by dragging them onto the chat, or with ⌘V (copied files or a screenshot) while the message box is active. Up to 10 files of 20 MB; Alena keeps copies in a temporary folder until you delete the chat.
5. **Task** puts a task into the message. A delegated task sent this way is tracked: Claude reports on it (each report command asks permission) and you review it under Agents.
6. Claude keeps the tracker for you: it records real work as tasks with a description and checklist, ticks steps, comments, and marks a task done when verified. You can add, edit and comment on tasks yourself. Delegated tasks still need your review.
7. **Changes** shows uncommitted Git changes in the folder.

Alena keeps your messages, Claude's replies and one line per tool call, not tool output. Right-click a chat to delete it. Alena's sign-in token is a file any process of your user can read, so do not allow a command that touches Alena's data folder unless you mean it; the card warns about it but cannot stop a disguised one.

## Connect Claude Code
A `claude` that Alena starts (**Add project…**, **Start Claude here**) is already connected to that project over MCP for 30 days: no token or command to copy, and your Claude configuration is not changed. Revoke it in Settings. The steps below are only for a `claude` you started yourself.

Two independent links. Use either or both.

- **Alena sends work to Claude** (Herdr): run Claude Code in a Herdr pane, connect the session under Settings, link it to a workspace, then dispatch. The prompt tells Claude which `alena` binary to report with.
- **Claude reads and writes Alena** (MCP): in Settings, choose a workspace and a lifetime, create a token, and run the printed `claude mcp add alena …` command in the project folder where you want it. Add `--scope user` after `add` for every project. If the name already exists, run `claude mcp remove alena` first.

Through MCP, Claude can list workspaces, tasks and agents, create and edit tasks, propose a dispatch, list approval requests and read the daily report. It cannot approve anything or dispatch by itself.

The token is in a file only your account can read, under `grants/` in the data folder. Programs running as you can read it. **Revoke** in Settings ends the access and deletes the file.

## Data
Everything is in `~/Library/Application Support/Alena`. Settings offers backup, restore, export, encrypted export, folder sync and erase. Daily backups keep the last seven.

## Troubleshooting
| Symptom | Check |
|---|---|
| "Disconnected" | `alena status`. Quit and reopen the app; it starts `alenad`. Only one daemon runs per data folder. |
| Widgets missing | **Show widget** in the main window toolbar, or menu bar → Show widgets. |
| Dispatch refused | The agent or its pane changed. Refresh and confirm again. |
| Delivery "unknown" | Alena will not resend. Look at the terminal, then reconcile the run. |
| Approve button absent | Direct approval is off, or this request only supports answering in the terminal. |
| No notifications | Allow Alena in System Settings → Notifications; check quiet hours. |
| Problem report | Settings → Export diagnostics. It contains counts and states, not task text. |

## Upgrade and rollback
- Quit all from the menu bar, then replace the app. The database migrates on start and keeps `alena.pre-migration.db`.
- An older version cannot open a newer database. To roll back: quit all, restore the old app, then copy `alena.pre-migration.db` over `alena.db` and delete `alena.db-wal` and `alena.db-shm`. Changes made after the upgrade are lost.

## Uninstall
Turn off "Open at login", quit all, delete the app, then delete the data folder if you no longer need it. The API key is in Keychain under `app.alena.anthropic`.

## What backups contain
Backups, encrypted exports and folder sync contain the database **and** attached files. Restoring puts missing files back; it never overwrites one that is there. Encrypted copies are limited to 512 MiB.

Restoring keeps this Mac's approval key and the assistant permissions as they are now, asks again before Claude chat uses a project folder, revokes agent and client tokens, and closes pending requests.

## Agent access

An agent Alena starts can see and edit tasks of that project only. In Settings you choose how long that lasts (1, 7 or 30 days), renew or revoke each access, and remove the inactive ones. Alena revokes it if the agent fails to start, and deletes the credential files of revoked or expired access.
