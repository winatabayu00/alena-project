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
                    Image(systemName: "bird")
                    Text(store.pendingApprovals.isEmpty
                        ? L("\(store.today.completed ?? 0) of \(store.today.total ?? 0) tasks done · Daily plan", "\(store.today.completed ?? 0) dari \(store.today.total ?? 0) task selesai · Daily plan")
                        : L("\(store.pendingApprovals.count) decisions waiting", "\(store.pendingApprovals.count) keputusan menunggu"))
                        .lineLimit(1)
                    Spacer(minLength: 8)
                    if store.focus?.state == "running" { Image(systemName: "timer") }
                    Circle().fill(store.connection != .online ? Theme.errorText : store.pendingApprovals.isEmpty ? Theme.mint : Theme.attentionText).frame(width: 9, height: 9)
                }
                .padding(.horizontal, 8)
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
        .background(Theme.statusPill, in: RoundedRectangle(cornerRadius: 22))
        .foregroundStyle(Theme.text)
        .environment(\.colorScheme, .dark)
    }
}

@MainActor
final class IslandController {
    private var panel: NSPanel?
    private var overFullscreen = false

    /// Height of the navigation bar above the pill, zero when the workspace is hidden.
    private var below: CGFloat = 0

    func sync(store: AppStore, below: CGFloat, open: @escaping () -> Void) {
        let moved = self.below != below
        self.below = below
        guard store.flag("island") else {
            panel?.orderOut(nil)
            panel = nil
            return
        }
        let fullscreen = store.flag("island_fullscreen")
        if panel != nil, overFullscreen == fullscreen {
            if moved { place(expanded: (panel?.frame.height ?? 0) > 44) }
            return
        }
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
        let size = expanded ? NSSize(width: 420, height: 230) : NSSize(width: 420, height: 44)
        let top = screen.visibleFrame.maxY - (below > 0 ? below + 16 : 4)
        panel.setFrame(NSRect(x: screen.frame.midX - size.width / 2, y: top - size.height, width: size.width, height: size.height), display: true)
    }
}
