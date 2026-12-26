import AlenaKit
import SwiftUI

struct IslandView: View {
    @EnvironmentObject var store: AppStore
    @StateObject private var expanded = Box(false)
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let resized: (Bool) -> Void
    let open: () -> Void

    var body: some View {
        VStack(spacing: 6) {
            Button {
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { expanded.v.toggle() }
                resized(expanded.v)
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: store.pendingApprovals.isEmpty ? "checkmark.circle" : "exclamationmark.bubble.fill")
                    Text(verbatim: "\(store.today.completed ?? 0)/\(store.today.total ?? 0)")
                    if !store.pendingApprovals.isEmpty { Text(L("\(store.pendingApprovals.count) waiting", "\(store.pendingApprovals.count) menunggu")) }
                    if store.focus?.state == "running" { Image(systemName: "timer") }
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("Alena status", "Status Alena"))
            if expanded.v {
                // Counts only: no task text where others might see the screen.
                Text(L("\(store.agents.filter { $0.observedState == "blocked" && $0.fresh }.count) agents blocked", "\(store.agents.filter { $0.observedState == "blocked" && $0.fresh }.count) agent terhambat"))
                if store.focus != nil { FocusView() }
                Button(L("Open Alena", "Buka Alena"), action: open)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.black.opacity(0.85), in: RoundedRectangle(cornerRadius: 18))
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
    }
}

@MainActor
final class IslandController {
    private var panel: NSPanel?
    private var overFullscreen = false

    func sync(store: AppStore, open: @escaping () -> Void) {
        guard store.flag("island") else {
            panel?.orderOut(nil)
            panel = nil
            return
        }
        let fullscreen = store.flag("island_fullscreen")
        if panel != nil, overFullscreen == fullscreen { return }
        overFullscreen = fullscreen
        panel?.orderOut(nil)
        let p = WidgetPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        p.isOpaque = false
        p.backgroundColor = .clear
        p.level = .statusBar
        p.hidesOnDeactivate = false
        p.isReleasedWhenClosed = false
        p.collectionBehavior = fullscreen ? [.canJoinAllSpaces, .fullScreenAuxiliary] : [.canJoinAllSpaces]
        p.contentView = NSHostingView(rootView: IslandView(resized: { [weak self] in self?.place(expanded: $0) }, open: open).environmentObject(store))
        panel = p
        place(expanded: false)
        p.orderFrontRegardless()
    }

    /// Centered under the notch or menu bar.
    private func place(expanded: Bool) {
        guard let panel, let screen = NSScreen.main else { return }
        let size = expanded ? NSSize(width: 320, height: 220) : NSSize(width: 220, height: 36)
        let top = screen.visibleFrame.maxY - 4
        panel.setFrame(NSRect(x: screen.frame.midX - size.width / 2, y: top - size.height, width: size.width, height: size.height), display: true)
    }
}
