import SwiftUI

struct MarkdownText: View {
    let source: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(markdownBlocks(source).enumerated()), id: \.offset) { _, block in
                switch block {
                case .text(let text): Text(markdownInline(text)).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
                case .heading(let text): Text(markdownInline(text)).font(.title3.weight(.semibold)).padding(.top, 4)
                case .table(let header, let rows): table(header: header, rows: rows)
                case .item(let marker, let depth, let text):
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: marker).foregroundStyle(Theme.muted)
                        Text(markdownInline(text)).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.leading, CGFloat(depth) * 16 + 4)
                    // Items of one list sit closer than paragraphs do.
                    .padding(.vertical, -2)
                case .code(let code):
                    // Wrapped rather than scrolled sideways: nothing hides past the edge.
                    Text(verbatim: code).font(.system(.callout, design: .monospaced))
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                        .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 8))
                }
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func table(header: Bool, rows: [[String]]) -> some View {
        Grid(alignment: .topLeading, horizontalSpacing: 0, verticalSpacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                let title = header && index == 0
                GridRow {
                    ForEach(Array(row.enumerated()), id: \.offset) { _, cell in
                        Text(markdownInline(cell))
                            .font(title ? .callout.weight(.semibold) : .callout)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 10).padding(.vertical, 7)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                            .background(title ? Color.white.opacity(0.1) : index % 2 == 0 ? Color.white.opacity(0.04) : .clear)
                    }
                }
                if index < rows.count - 1 { Theme.separator.frame(height: 1).gridCellUnsizedAxes(.horizontal) }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.border, lineWidth: 1))
    }
}
