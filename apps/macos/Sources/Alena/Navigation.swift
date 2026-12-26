import AlenaKit
import SwiftUI

/// The permanent menu of blueprint 1.1. Independent views, not the steps of a wizard.
enum Route: String, CaseIterable, Identifiable {
    case plan, delegate, monitor, approve, review, report

    var id: String { rawValue }

    var title: String { rawValue.capitalized }

    var hint: String {
        switch self {
        case .plan: L("Daily checklist", "Checklist harian")
        case .delegate: L("Instruct an agent", "Instruksi ke agent")
        case .monitor: L("Work progress", "Progres pekerjaan")
        case .approve: L("Choose an action", "Pilih tindakan")
        case .review: L("Verify results", "Verifikasi hasil")
        case .report: L("Daily summary", "Ringkasan harian")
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
        }
    }
}

struct NavigationBar: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController

    var body: some View {
        GeometryReader { box in
            let columns = Array(repeating: GridItem(.flexible(), spacing: 12), count: box.size.height > 100 ? 3 : 6)
            LazyVGrid(columns: columns, spacing: 12) {
                ForEach(Route.allCases) { card($0) }
            }
        }
        .foregroundStyle(Theme.text)
        .environment(\.colorScheme, .dark)
    }

    /// Counted from what the daemon returned, nothing invented.
    private func badge(_ route: Route) -> Int {
        switch route {
        case .approve: store.pendingApprovals.count
        case .review: store.runsToReview.count
        default: 0
        }
    }

    private func card(_ route: Route) -> some View {
        let active = widgets.route == route
        let count = badge(route)
        return Button { widgets.open(route) } label: {
            HStack(spacing: 10) {
                Image(systemName: route.icon).font(.title3).foregroundStyle(active ? Theme.mint : Theme.muted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: route.title).font(.headline)
                    Text(verbatim: route.hint).font(.caption).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if count > 0 { Pill(text: "\(count)", background: Theme.attentionBackground, foreground: Theme.attentionText) }
            }
            .padding(.horizontal, 12).frame(maxWidth: .infinity).frame(height: 72)
            .background(active ? Theme.elevated : Theme.panel, in: RoundedRectangle(cornerRadius: Theme.insetRadius))
            .overlay(RoundedRectangle(cornerRadius: Theme.insetRadius).stroke(active ? Theme.mint : Theme.border, lineWidth: active ? 1.5 : 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(count > 0 ? L("\(route.title), \(count) waiting", "\(route.title), \(count) menunggu") : route.title)
        .accessibilityIdentifier("nav-\(route.rawValue)")
        .accessibilityAddTraits(active ? .isSelected : [])
    }
}
