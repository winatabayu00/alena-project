# Coding-agent prompt: Alena visual implementation

Implement Alena's native macOS UI following the owner-approved image in reference/Alena_Approved_Visual_Reference.webp and UI_DESIGN_SPEC.md. Use design-tokens.json as the proposed theme baseline, and read the master implementation docs and Alena AI Governance before changes. Inspect actual repository and Mac capability; do not overwrite working state/architecture.

Mandatory visual direction:
- Native desktop-first, dark teal + pale mint, left Today/Workspaces, central Personal assistant, right Agents/Activity.
- Preserve the hierarchy and component proportions of the owner image. All labels say Alena. The six-stage walkthrough controls outside the desktop are not persistent app UI. Use genuine system menus/dock; the top-center status pill is an optional custom panel.
- Implement SwiftUI view components with AppKit window integration and shared named semantic tokens. Use real data from Rust IPC; no production mock state or duplicated domain logic. Old project names in the prior master docs were temporary; do not bulk rename live configs or data without a migration plan.
- Each widget independently move/resize/lock/show/hide, layout persisted and restored. Provide native fallback if desktop behavior unavailable. Main window/menu bar secondary.
- Implement all applicable Plan, Delegate, Monitor, Approve, Review, Report content states. Strictly enforce separate trusted owner confirmation; no automatic approval/dispatch or worker auto-completion. Include stale/unknown/empty/offline and accessibility states.
- Start with a real Mac visual spike and a complete persisted Today slice. Record OS and screen, side-by-side screenshot comparison, actual behavior, tests and unsupported features. Native proof and UX review before release. Do not claim native app implemented if only portable code or HTML prototype exists.
- Do not introduce generic dashboard layout or visual palette drift without owner approval. Use the Visual review checklist in UI_DESIGN_SPEC.md and PR rules in AI Governance.
