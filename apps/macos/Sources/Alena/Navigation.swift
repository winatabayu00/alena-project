import AlenaKit
import SwiftUI

/// The permanent menu of blueprint 1.1. Independent views, not the steps of a wizard.
enum Route: String, CaseIterable, Identifiable {
    case plan, delegate, monitor, approve, review, report, tools

    var id: String { rawValue }

    var title: String { self == .tools ? L("Tools", "Alat") : rawValue.capitalized }

    var hint: String {
        switch self {
        case .plan: L("Daily checklist", "Checklist harian")
        case .delegate: L("Instruct an agent", "Instruksi ke agent")
        case .monitor: L("Work progress", "Progres pekerjaan")
        case .approve: L("Choose an action", "Pilih tindakan")
        case .review: L("Verify results", "Verifikasi hasil")
        case .report: L("Daily summary", "Ringkasan harian")
        case .tools: L("Calendar and links", "Kalender dan tautan")
        }
    }

    var icon: String {
        switch self {
        case .plan: "checklist"
        case .delegate: "paperplane"
        case .monitor: "waveform.path.ecg"
        case .approve: "checkmark.shield"
        case .review: "doc.text.magnifyingglass"
        case .report: "chart.bar"
        case .tools: "square.grid.2x2"
        }
    }
}

/// What the owner mostly does. It only changes what is shown; nothing is turned off.
enum Profile: String, CaseIterable, Identifiable {
    case developer, marketing, design

    var id: String { rawValue }
    var title: String {
        switch self {
        case .developer: "Developer"
        case .marketing: "Marketing"
        case .design: L("Design", "Desain")
        }
    }

    /// Approve stays in every profile: a waiting decision must never be out of sight.
    var routes: [Route] {
        self == .developer ? Route.allCases : Route.allCases.filter { $0 != .delegate && $0 != .monitor }
    }

    /// In the order the Tools menu shows them.
    var tools: [Tool] {
        switch self {
        case .developer: Tool.allCases
        case .marketing: [.targets, .calendar, .links, .moodboard]
        case .design: [.moodboard, .palettes, .calendar, .links]
        }
    }
}

/// The cards in one row at the top of the widget.
struct NavigationBar: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController

    var body: some View {
        HStack(spacing: 8) {
            ForEach((Profile(rawValue: store.string("profile") ?? "") ?? .developer).routes) { card($0) }
        }
    }

    /// Counted from what the daemon returned, nothing invented.
    private func badge(_ route: Route) -> Int {
        switch route {
        case .approve: store.pendingApprovals.count + store.proposals.count
        case .review: store.runsToReview.count
        default: 0
        }
    }

    private func card(_ route: Route) -> some View {
        let active = widgets.route == route
        let count = badge(route)
        return Button { widgets.open(route) } label: {
            VStack(spacing: 3) {
                Image(systemName: route.icon).font(.title3).foregroundStyle(active ? Theme.mint : Theme.muted)
                Text(verbatim: route.title).font(.headline)
                Text(verbatim: route.hint).font(.caption2).foregroundStyle(Theme.muted).multilineTextAlignment(.center).lineLimit(2)
            }
            .padding(.horizontal, 4).frame(maxWidth: .infinity).frame(height: 84)
            .background(Theme.elevated.opacity(active ? 0.9 : 0.3), in: RoundedRectangle(cornerRadius: Theme.insetRadius))
            .overlay(RoundedRectangle(cornerRadius: Theme.insetRadius).stroke(active ? Theme.mint : Theme.border, lineWidth: active ? 1.5 : 1))
            .overlay(alignment: .topTrailing) {
                if count > 0 { Pill(text: "\(count)", background: Theme.attentionBackground, foreground: Theme.attentionText).padding(4) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(count > 0 ? L("\(route.title), \(count) waiting", "\(route.title), \(count) menunggu") : route.title)
        .accessibilityIdentifier("nav-\(route.rawValue)")
        .accessibilityAddTraits(active ? .isSelected : [])
    }
}
