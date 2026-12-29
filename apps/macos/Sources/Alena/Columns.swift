import AlenaKit
import SwiftUI

/// The blueprint's side columns, shown inside the one widget once it is wide enough.
/// Below this width the six views carry the same information.
let threeColumnWidth: CGFloat = 1100

private struct Heading: View {
    let text: String
    var body: some View { Text(verbatim: text).font(.headline).padding(.top, 4) }
}

struct LeftColumn: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController
    @StateObject private var editing = Box<TaskItem?>(nil)

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                Heading(text: L("Today", "Hari ini"))
                if store.today.items.isEmpty { Text(L("Nothing planned.", "Belum ada rencana.")).foregroundStyle(Theme.muted) }
                ForEach(store.today.items) { task in TaskRow(task: task) { editing.v = $0 } }
                Heading(text: L("Workspaces", "Workspace"))
                ForEach(store.workspaces) { workspace in
                    Button { widgets.project = widgets.project == workspace.id ? "" : workspace.id } label: {
                        HStack {
                            Text(verbatim: workspace.name).lineLimit(1)
                            Spacer()
                            Text(verbatim: "\(workspace.openCount ?? 0)").foregroundStyle(Theme.muted)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(widgets.project == workspace.id ? Theme.mint : Theme.text)
                    .accessibilityAddTraits(widgets.project == workspace.id ? .isSelected : [])
                }
            }
            .padding(16)
        }
        .sheet(item: $editing.v) { TaskEditor(task: $0).environmentObject(store) }
    }
}

struct RightColumn: View {
    @EnvironmentObject var store: AppStore
    @EnvironmentObject var widgets: WidgetController

    private func open(_ notice: Notice) {
        switch notice.screen {
        case .decisions: widgets.open(.approve)
        case .review: widgets.open(.review)
        case .agents: widgets.open(.monitor)
        case .chat:
            guard let project = notice.project else { return }
            ChatDrafts.shared.open[project] = notice.item
            widgets.project = project
            (widgets.brainstorming, widgets.chatFull) = (false, true)
        }
    }

    var body: some View {
        let waiting = attentionNotices(approvals: store.pendingApprovals, runs: store.runs, agents: store.agents, chats: store.waitingChats)
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                Heading(text: L("Agents", "Agent"))
                if store.agents.isEmpty { Text(L("No agents connected.", "Belum ada agent tersambung.")).foregroundStyle(Theme.muted) }
                ForEach(store.agents) { agent in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: agent.displayName).lineLimit(1)
                        AgentStateLabel(agent: agent).font(.caption)
                    }
                }
                Heading(text: L("Needs you", "Perlu Anda"))
                if waiting.isEmpty { Text(L("Nothing is waiting.", "Tidak ada yang menunggu.")).foregroundStyle(Theme.muted) }
                ForEach(waiting, id: \.id) { notice in
                    Button(notice.body) { open(notice) }
                        .buttonStyle(.link).multilineTextAlignment(.leading)
                }
                Heading(text: L("Recent runs", "Run terbaru"))
                if store.runs.isEmpty { Text(L("No runs yet.", "Belum ada run.")).foregroundStyle(Theme.muted) }
                ForEach(store.runs.prefix(8)) { run in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: run.taskTitle ?? run.id).lineLimit(1)
                        Text(verbatim: [run.agentName, codeText(run.state)].compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(Theme.muted)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
        }
    }
}
