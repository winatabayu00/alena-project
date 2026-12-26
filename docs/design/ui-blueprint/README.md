# Alena — UI/UX Design Blueprint
Version 1.0 · visual direction selected by owner · 26 December 2026

**Primary reference:** [Alena_Approved_Visual_Reference.webp](reference/Alena_Approved_Visual_Reference.webp) — the exact owner-supplied image, retained unchanged. It uses the old codename; all production product and assistant labels must read **Alena**.

The desktop-first, three-column dark-teal / mint direction supersedes alternative purple/navy dashboard concepts. Existing architecture and AI governance remain unchanged: Rust owns state and policy, SwiftUI/AppKit render native UI; Herdr optional. This package is a visual specification, not an installed native app or high-fidelity interactive prototype.

## Files
- UI_DESIGN_SPEC.md: layout, component behavior, visual tokens, flows, macOS constraints, accessibility and acceptance.
- design-tokens.json: proposed dark appearance tokens sampled/estimated from the reference.
- IMPLEMENTATION_PROMPT.md: precise instruction to coding agent.
- reference/Alena_Approved_Visual_Reference.webp: original reference.

Start with the reference, then the spec. The top stage illustration and bottom Previous/Next navigation depict a design walkthrough; they are not permanent desktop controls. The mock menubar and dock represent operating-system context, not custom copies of macOS UI. Use real native controls. Default placements should resemble the reference while supporting individually movable widgets.
