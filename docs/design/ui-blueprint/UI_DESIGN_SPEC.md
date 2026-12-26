# Alena UI Design Specification — desktop-first
**Status:** visual direction selected; exact sizing, light mode and OS behavior require validation on the target Mac. The reference image is the normative visual inspiration for the default dark theme, rather than a generic dashboard.

## 1. Design intent
Alena should feel like a small, quiet productivity command center that is already present on the user's macOS desktop. Keep task, assistant, agents and activity in view simultaneously. Prioritize information and action, not ornamental text. Do not replace the reference with a full-screen sidebar-first admin dashboard, generic white card dashboard, or purple gradient UI. Provide a separate optional main window for management/settings, but desktop widgets are the principal interaction.

## 2. Reference interpretation
| Reference element | Production interpretation |
|---|---|
| el-manuk logo/name and Manuk response label | Alena brand and Alena assistant name; do not retain old codename |
| Six navigation cards at top | Fixed, clickable Alena navigation: Plan, Delegate, Monitor, Approve, Review, Report. Always present while workspace visible. Each is an independent view; Previous/Next walkthrough controls are not part of production UI. |
| dark teal wallpaper/background | user desktop background belongs to macOS; use matching dark teal surfaces regardless of wallpaper; optional preview background uses gradient tokens |
| menubar and dock | use genuine system menubar, status item and installed app dock icon; do not draw replicas |
| island-like status bar at top center | separate compact Alena status panel; phase later per master roadmap, custom status panel not OS Dynamic Island; when hidden, core widgets still work |
| left column Today + Workspaces | two individually manageable native widgets |
| center column Personal assistant | primary interaction/composition card, with state-specific content |
| right column Agents + Activity | two independently manageable native widgets |
| Demo/Simulasi | display only in explicit demo environment; otherwise truthful current connection state |
| mint “Siapkan delegasi” | primary preview action; actual send requires owner confirmation according to policy |

## 2.1 Persistent workflow navigation (owner decision v1.1 — mandatory)
- Place the six menu cards in one horizontal row along the top of the Alena workspace, below the app header and above the status pill / widget content; dark surfaces, icon, title, brief description; active menu mint outline + subtle fill. Match the selected navigation reference. At narrow widths use a two-row grid without hiding any menu.
- This is production navigation, not a demo wizard or sequential progress stepper. All six destinations are clickable regardless of which task or agent is selected. Opening a menu does not dispatch work, create a task, change task status or grant permission. Previous/Next buttons are removed.
- Maintain one active route; change the central assistant/content view while Today, Workspaces, Agents and Activity remain present independently. Preserve unsent drafts, selected workspace and filters while switching. Keep latest authoritative task/run state independent of route. Badge counts for actionable approvals and pending reviews must come from Rust; no fabricated counters.
- Anchor the navigation in the Alena desktop workspace / native header panel, independent of central content scroll; when practical retain placement on the active desktop and after relaunch. It stays available while the workspace is shown, not forced always-on-top of other macOS applications or fullscreen windows. Respect workspace show/hide, Spaces, display safe area, Dock, camera and owner settings. Provide a native main-window equivalent if desktop anchoring is unsupported.
- Keyboard and VoiceOver access: each destination is a real button with selected state and descriptive accessible label; badge count readable. Track selection separately from workflow state. If there are no actionable requests or no report, show an empty state while keeping the menu usable.
- Approval and review remain explicit owner-confirmed actions through the trusted Rust path, never triggered by selecting a menu. Users can inspect approvals, reports or tasks at any time and handle multiple concurrent runs independently.

## 3. Default desktop composition (points, not physical pixels)
Reference image is 1266 × 1394, with desktop area about 1218 × 1015 pixels. Its proportions guide layout; screenshot coordinates do not directly determine system window points. Baseline design at ~1200 × 900 pt usable desktop; measure actual visible screen rect, Dock, menu bar, safe areas and titlebar on the Mac.
- Grid ratio approximately 27% : 41% : 27%; left/right equal widths and center wider. 16–24 pt gaps.
- Reference-inspired widget widths: side 290–320 pt, center 420–480 pt; allow independent user resizing; at narrower widths reduce to 250 pt side and 350 pt center if content allows.
- Fixed six-menu top navigation, then compact status pill centered if enabled; reserve their height before arranging widgets. Top edges aligned; left stack Today then Workspaces; right stack Agents then Activity; center assistant above empty desktop area. Respect system menubar/camera.
- Suggested widget starting heights: Today ~360–420 pt; Workspaces ~220–260 pt; assistant ~640–700 pt; Agents ~400–470 pt; Activity ~150–200 pt. Size to actual text and row content; no clipped content or forced empty padding simply to satisfy numeric target.
- Outer margins around 20–28 pt. Internal padding 18–20 pt. Headers ~52–58 pt including separators; title labels >= 15 pt. Visual hierarchy: one large greeting/heading in assistant, short descriptive body, inset recommendation panel, one prominent CTA.
- Use independent, persistent AppKit window layout (SwiftUI content via hosting view/controller as appropriate); default composition only, not a permanently locked grid. Drag, resize, lock, hide, reset, restore multi-display normalized placement. Widget visibility is owner controlled and persisted.
- When usable width is insufficient, apply two-column arrangement then single-column/scrollable management view; avoid shrinking text below readable size. Preserve Today + assistant most prominently. Move optional Activity/Agents to other display or collapsed status; never hide a real pending decision without alert/access path.
- Standard utility-window fallback when desktop-level native behavior is unsupported. Validate screen changes, Spaces, fullscreen, focus, sleep and resume. Widgets must not steal focus or cover active applications by default.

## 4. Visual system
Color tokens in design-tokens.json are sampled/estimated from the supplied image, standardized for use as named theme colors rather than hardcoded per view. Sampled primary mint #ABE9C9, panel #13292D, inset #1D333C, menubar context #111E25. Gradient preview only: #244752 → #17363C → #1E4B4E.
- Keep dark teal surfaces, thin subdued blue-teal borders, pale text and secondary muted gray-green. Use mint as active, success/checklist and primary CTA; no neon accent.
- Warning/attention amber, error red, neutral unknown/idle slate. Secondary status colors are proposed, not sampled exactly. Pair badges and icon/text; never rely on color alone.
- Typography: system SF family as native system font, regular 15–16 pt body at comfortable sizes; header 15–17 pt semibold; dominant assistant 25–29 pt semibold; secondary 12–14 pt. Use native text styles/scaling where possible. Numeric counters support monospaced digits.
- Rounded corners: widget ~18–20 pt, inset panels ~12–14 pt, buttons ~10–12 pt, status pills rounded. 1 pt low-contrast outline with sufficiently visible separators; no heavy shadows, gradients inside all panels, excessive blur or ornamental borders.
- Icons: clean consistent native system symbols, e.g. checklist, folder, terminal, person, waveform, shield, document. Use real symbol names verified in Xcode for target OS. Use a custom Alena identity asset separately; screenshot owl/bird is prior codename motif and not yet final brand asset. No need to add decorative icons to every sentence.
- Native material effects are optional subtle enhancement after verifying contrast on actual wallpaper. Use opaque dark surface fallback with Reduce Transparency. Optional light appearance must be coherent and tested later rather than simply invert theme; dark default matches owner visual.

## 5. Widget contracts and content
### Today (left, P0)
Header icon + Today + completed/total count. Thin mint completion bar. Row = checkbox, task title, workspace label, secondary status if needed. Checked rows show strike-through and muted title. Task order according to domain priority/plan dates; don't create duplicate tasks. Manual task click/checkbox sends Rust mutation with version; pending shows non-blocking pending state, commits on ack or restores with error. Delegated task checkbox is not a bypass: review affordance when awaiting_review, no check until owner acceptance. Empty: concise “No tasks today” + Add task. Disconnected: last snapshot explicitly stale, no unsupported write.

### Workspaces (left, P0)
Header folder + Workspaces. Each row folder/name or personal icon and actual relevant task count, clear count definition (today tasks by default). Click opens native workspace detail/settings or contextual popover; not destructive. Workspace names and counts sourced from Rust. Long name truncation + full accessible label. Scroll or expand when many.

### Personal assistant (center)
Header Alena identity + Personal assistant + true connection state. Greeting or current task headline, concise contextual message with source when necessary. Inset conversation/context card and distinct next-priority/task proposition. Single primary action where appropriate; secondary action as text or menu. Input composer accessible from assistant view, not cluttering every compact state. AI off: deterministic daily overview + explicit Enable Assistant only if user requests; no fake conversation.
- Plan: greeting, current counts, recommended priority, “Siapkan delegasi” when eligible.
- Delegate: exact task, workspace, target agent/session, instructions, acceptance criteria, context to send, “Review & confirm” and cancel. Proposal-only AI; trusted owner UI confirmation before Rust dispatch.
- Monitor: current task/runs, latest verified report, timestamp, actual progress only; do not show fake percentages. May show waiting, blocked, unknown or stale.
- Approve: show action, exact target, risk, expiry and options clearly; details and decision controls in Decision Center. Unknown/unsupported/high-risk target opens origin rather than sending. UI state distinguishes recorded decision, pending/sent/failed/unknown delivery. No bulk approve.
- Review: final report, evidence references, tests actual results, limitations and checklist. Owner accept or request revision. Worker done ≠ business completion.
- Report: daily deterministic counts and narrative (completed/open/blocked/review); distinguish AI summary vs raw facts, export if feature enabled.
Footer context / daemon status may remain subdued; only meaningful operational state.

### Agents (right, P1)
Header agent icon, Agents, actual runtime source (Herdr if connected). One row with terminal icon, verified session/agent name, workspace, textual state pill. Distinguish idle, working, needs approval, blocked, disconnected, unknown, stale. Idle isn't done. Focus origin action if supported; don't silently send input. Click shows agent details/run report, not blanket permission. If Herdr off/unavailable, show status + manual connect action in main app, no synthetic agent data.

### Activity (right, P1)
Compact event timeline from committed domain events, with time and human-readable content. New events appended, no fake “real-time” when stale. Mark attention when approval/review relevant, no raw terminal transcript/secret. Open report or origin when user clicks. Empty: no recent activity. History lives in management view.

### Compact status pill (optional)
User-selectable top-center status panel inspired by screenshot, not a replacement for system menu bar or system notch. Display useful short status “1 dari 3 task selesai · Daily plan”, dot + text/accessible label; if attention required expose explicit summary link. No fake live state. Hide/pause controls, avoid system notch/menu conflict and fullscreen focus. Defer advanced implementation until desktop slice stable.

## 6. Main app and native menu bar
Main window is complementary, not new primary visual direction. Reuse dark teal/mint tokens. Native settings and workspace/task details, agent connection, reports, decision inspector, widget manager, diagnostics and backup. Sidebar optional only for this management view; default launch restores desktop widgets and exposes menu bar shortcuts. Menu bar shows task count/attention indicator only if enabled, quick add, show/hide widgets, open Alena, settings/quit. Use native macOS conventions rather than imitate Dock or menu bar artwork. No custom browser-based shell as production frontend.

## 7. Motion and interaction
- Checkbox acknowledges real state; subtle 120–160 ms check/fade; pending until response.
- Widget hover/focus border changes subtle (~120 ms). Do not float or continuously pulse simultaneously.
- Central route transition fade/slide ~180–240 ms; preserve navigation and side widgets, layout stability, draft and focus. Scroll central content if necessary without moving the header.
- Status pill expand/collapse ~180 ms; avoid springs causing jitter, repeated background animation and performance overhead.
- Prefer OS-native alerts/notifications with explicit privacy settings; don't show secrets/raw output in previews; avoid click-through actions that cannot authenticate owner confirmation.
- Reduce Motion disables optional position/scale animations; keep state changes immediately understandable. Maintain focus and keyboard navigation, VoiceOver labels, minimum comfortably clickable target ~32 pt desktop depending on control, contrast review. Two modes for widget edit lock versus interactive task controls; drag only on designated region, no accidental move while checking items.

## 8. Truthful state matrix
| State | UI | Allowed action |
|---|---|---|
| loading | short skeleton or spinner; prior data if available | cancel/retry if appropriate |
| empty | specific empty message | add/enable explicit action |
| connected | fresh status incl. timestamp | authorized feature actions |
| disconnected/stale | last-known data + freshness warning | refresh/open settings; no unsafe actions |
| pending mutation | row/button pending | avoid duplicate submit |
| conflict/error | preserve previous committed state + explain | refresh/reconcile |
| approval needed | attention with target and scope | inspect/request native confirmation |
| expired/target changed | not actionable | open origin, refresh |
| delivery unknown | explicit unknown state | reconcile; no blind retry |
| review pending | evidence and required review | explicit accept/revise by owner |
| AI disabled | manual mode/deterministic report | manual task/workspace flow |
| demo | distinct Demo/Simulasi label | fixture-only, never real terminal send |

## 9. Implementation sequence and acceptance
1. Phase 0: real Mac SwiftUI/AppKit proof of concept; compare default placement and dark palette to reference. Verify click, move, resize, focus, screen changes and fallback. No assumption of unsupported private APIs.
2. Phase 1–2: design tokens, Today and Workspaces widgets plus settings/widget manager; commit checklist through real Rust services; persist layout, keyboard/VoiceOver, true offline operation.
3. Phase 3: Agents and Activity real IPC/capability state; assistant Plan/Delegate/Monitor native flows and preview only before trusted send.
4. Phase 4: Approval and Review states and report; no unsafe delivery defaults; real adapter fixture and native authorization gate.
5. Phase 5: actual app install, restart and multi-display check, screenshot acceptance with real states. Target comfortable idle performance as previously specified.
6. Phase 6: built-in assistant provider and optional top-center status panel; respect opt-in data policy.

### Visual review checklist
- [ ] All labels use Alena, no previous codename in production.
- [ ] Default three-column hierarchy and dark teal/mint match owner image; native widgets individually manageable.
- [ ] All six top navigation cards always present and click directly in any order; active route highlighted; route switching never mutates task/run or grants permission. Central content changes, side widgets and draft persist. Previous/Next absent. Verify anchored position, narrow widths, keyboard and no global overlay interference.
- [ ] Primary CTA and status design consistent; no unrelated sidebar-first default screen.
- [ ] No duplicated fabricated macOS chrome, demo labels only when truly simulating.
- [ ] No unreadable truncation, clipping, overlap, focus theft or controls hidden by Dock/notch.
- [ ] Every state above legible, keyboard/VoiceOver and Reduce Motion verified.
- [ ] Native behavior and contrast tested on the target Mac; screenshots compared side by side.
- [ ] Actual data and permission flow enforced by Rust; no UI-only approval or fake completion.
- [ ] Record OS/version, display resolution, theme and any intentional deviations; owner reviews visual changes before replacing this direction.

This is a design contract with approximate point values, not proof of actual macOS behavior. Existing master implementation and AI governance remain authoritative on application service, approval and state rules.
