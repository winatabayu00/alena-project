# 08 — Native macOS application

> Visual direction, layout and tokens: [design/ui-blueprint](design/ui-blueprint/UI_DESIGN_SPEC.md) (owner-selected, 26 Dec 2026). It supersedes any other visual description here; state, approval and service rules in this document and the AI governance docs still apply.
## 8.1 Framework responsibilities
- SwiftUI: navigation, lists, forms, settings, widgets content, accessibility, text and state bindings.
- AppKit: NSApplication lifecycle, NSWindow/NSPanel, hosting views, status item/menu, focus/activation, window level, collectionBehavior, monitor events, custom island.
- UserNotifications native notifications, action opens relevant detail (owner approval done in actual trusted UI).
- ServiceManagement/SMAppService for user opt-in login item/helper subject to OS acceptance; development fallback manually managed user LaunchAgent only after design check.
- Security/Keychain APIs behind secret-store/platform boundary; no plaintext provider keys in config.
- WidgetKit + App Intents optional after MVP: native system refresh is timeline-managed, not fast always-on agent monitor; only lightweight task summary/checklist with proper App Group / service bridge if supported. No bypass of widget refresh budget.

## 8.2 Core UI modules
```text
Sources/
  App/             AlenaApp, AppDelegate, MenuBarController, WindowRouter
  IPC/             RPCClient actor, EventClient actor, DTO, AuthSession
  State/           WorkspaceStore, TaskStore, AgentStore, ApprovalStore, ConnectionStore
  Screens/         Today, Workspace, Agents, Decisions, Reports, Assistant, Settings
  Widgets/         WidgetRegistry, WidgetManager, WidgetHost, LayoutController,
                   TodayWidget, WorkspaceWidget, AgentWidget, ApprovalWidget,
                   ReportWidget, AssistantWidget, FocusWidget (P2)
  Platform/        NativeWindowPolicy, DisplayObserver, Notifications, LoginService,
                   OwnerConfirmation, Keychain bridge
  DesignSystem/    Typography, colors, controls, accessibility
  Tests/           RPC fixtures, store reducer, layout and XCUITest
```
All stores use typed RPC snapshot + events. One central stream, version-based reconcile, @MainActor view-state mutations, async I/O off main. Never use raw strings from terminal as HTML; render literal text or sanitized markdown. Reconnect state and unverified status clearly marked. Sensitive content not displayed on notification center/lock by default. No global accessibility/input capture permission unless later feature genuinely needs it (initial architecture does not).

## 8.3 Widget registry (native)
Each widget type descriptor: type ID, display title, allowed scope, default/min/max size, required capabilities, configuration schema, view builder. Instances with UUID, type, visible, layout_profile, scope, display stable identifier/fallback, anchor normalized coordinates and frame points, locked, mode desktop/floating, config version. Do not add multiple windows per instance. Rehydrate layout after daemon handshake. New widget uses central store, no per-widget DB, no independent polling. Unknown widget type after upgrade kept in config but hidden with message.

### Window behavior
- Desktop mode: AppKit borderless NSWindow/hosting view with level above wallpaper/icons as appropriate and below standard app windows; reference approach CGWindowLevelForKey(.desktopIconWindow) + 1, but verify on supported macOS. Use documented window APIs and test real behavior; position/collection flags may differ for Spaces, Stage Manager and full screen. Provide fallback standard window if not safe.
- Floating mode user opt-in, NSPanel or regular utility window with appropriate level; avoid always-on-top over sensitive dialogs and fullscreen by default.
- Handle focus: interactive controls can become key intentionally, don't become main when unnecessary; no focus steal on status updates. Text entry works copy/paste, undo, focus ring, escape. Drag via header only; lock prevents move/resize, not checklist.
- Collection behavior candidate stationary/canJoinAllSpaces/ignoresCycle where appropriate. User choice “current Space / all Spaces”; test compatibility. Avoid contradictory window behaviors and private APIs.
- Use actual visibleFrame and safe areas; don't draw over menu bar/notch/dock accidentally. Convert coordinates to AppKit logical points, clamp on screen change. Store stable display UUID/public display identity when possible, plus normalized anchor and fallback screen; missing display → main screen, do not silently overwrite saved preferred mapping.
- Multi-monitor reconnect, resolution, scale, desktop visibility, Show Desktop, Mission Control, fullscreen, Stage Manager; design behavior documented in Settings.
- Main app can be regular dock-visible while widgets/menu can stay accessory agent. Menu bar restores any hidden widget. One app instance; explicit Quit UI vs Quit all (daemon stops observers, external sessions unaffected).
- Layout persistence debounce move/resize writes; final write on drag end; store only validated frame values. Native UI shows last layout locally if disconnected but not silently writes tasks.

## 8.4 Widget size and interaction baseline (logical points; adapt to screen)
| Widget | Default WxH | Min behavior | What to show |
|---|---:|---|---|
| Today | 300x340 | compact list 200x160 | count, progress, task checklist, quick add |
| Workspace | 260x260 | summary 180x120 | scope, statuses, switch/detail |
| Agents | 300x250 | 200x140 | actual runtime status+freshness, focus |
| Approval | 380x280 | compact alert only | exact details in popover/inspector; full decision controls |
| Assistant | 360x380 | compose mode 280x180 | pinned mode/scope, chat, proposals |
| Report | 340x300 | last summary 200x150 | summary/verification/links, review |
| Focus | 220x150 | 160x96 | start/pause, actual time |
| Notes | 300x280 | 200x150 | daily notes, quick capture |

Sizes proposals, not measured. Avoid maxed-out dashboard. Long text collapses with explicit detail path, not clipped. List virtualized for long tasks. Scroll inside individual window only if needed, clear indicators, no hidden critical button.

## 8.5 Dynamic Island-style panel (P2)
Custom distinct compact native NSPanel, own design, not a system API. Position near center top of selected monitor within safe area, handle notch/no-notch and multi-display. States: hidden/compact (status count + timer), expanded (requires attention card, summary), focus mode (user opened interactive panel). Transition on meaningful event only; avoid constant animated loop, reduce motion; don't steal focus on event or overlap fullscreen unless opted in. User control from menu bar. Show generic attention on lock/screenshare by default, deep-link exact decision center. No automatic permission clicks. Timer display derived from accurate timestamps; update visible label only. Real window alignment and Mission Control test required on supported hardware.

## 8.6 Design language
Name/branding Alena; calm green accent, native system typography, high contrast light/dark, semantic icon + status text, no clutter/decorative badges. Views adapt to locale EN/ID, relative times and explicit timezone in reports. Native accessibility labels, VoiceOver reading order, keyboard traversal, full keyboard approval confirmation, reduced motion, system font scaling where supported. Approval primary/secondary buttons are distinct, do not preselect approve, Escape cancels dialog without decision. Screen reader announces task updates and errors appropriately, not every runtime event.

## 8.7 Platform proof and packaging
Phase 0 spike: build .app with one native borderless independent checklist window, menu bar hide/show, close/restore, one Swift RPC method roundtrip to Rust daemon, opt-in service registration/unregistration design. Verify Swift/Xcode target versions and entitlement sandbox strategy. For internal developer install use local signed/ad-hoc development build with normal OS workflows; external distribution Developer ID + hardened runtime + notarization of app and helpers. Do not disable Gatekeeper or require root. See docs/11 release test matrix.
