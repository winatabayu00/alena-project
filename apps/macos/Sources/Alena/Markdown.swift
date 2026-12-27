import SwiftUI

/// The parts of Claude's Markdown that a chat needs: headings, lists, code and tables.
enum MarkdownBlock: Equatable {
    case text(String)
    case heading(String)
    case item(marker: String, depth: Int, text: String)
    case code(String)
    case table(header: Bool, rows: [[String]])
}

/// The cells of one `| a | b |` line.
private func cells(_ line: String) -> [String] {
    var body = line.replacingOccurrences(of: "\\|", with: "\u{1}")
    if body.hasPrefix("|") { body.removeFirst() }
    if body.hasSuffix("|") { body.removeLast() }
    return body.components(separatedBy: "|").map { $0.replacingOccurrences(of: "\u{1}", with: "|").trimmingCharacters(in: .whitespaces) }
}

func markdownBlocks(_ source: String) -> [MarkdownBlock] {
    var blocks: [MarkdownBlock] = []
    var paragraph: [String] = [], code: [String] = [], table: [String] = []
    var fence: String?
    func close() {
        if !paragraph.isEmpty { blocks.append(.text(paragraph.joined(separator: "\n"))) }
        if !table.isEmpty {
            var rows = table.map(cells)
            let header = rows.count > 1 && rows[1].allSatisfy { $0.range(of: #"^:?-+:?$"#, options: .regularExpression) != nil }
            if header { rows.remove(at: 1) }
            let width = rows.map(\.count).max() ?? 0
            blocks.append(.table(header: header, rows: rows.map { $0 + Array(repeating: "", count: width - $0.count) }))
        }
        (paragraph, table) = ([], [])
    }
    for line in source.components(separatedBy: "\n") {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if let open = fence {
            if trimmed.hasPrefix(open) {
                blocks.append(.code(code.joined(separator: "\n")))
                (fence, code) = (nil, [])
            } else {
                code.append(line)
            }
        } else if trimmed.hasPrefix("```") {
            close()
            fence = String(trimmed.prefix { $0 == "`" })
        } else if trimmed.isEmpty {
            close()
        } else if trimmed.hasPrefix("|") {
            if !paragraph.isEmpty { close() }
            table.append(trimmed)
        } else if let mark = trimmed.range(of: #"^#{1,6}\s+"#, options: .regularExpression) {
            close()
            blocks.append(.heading(String(trimmed[mark.upperBound...])))
        } else if let mark = trimmed.range(of: #"^([-*+]|\d{1,3}[.)])\s+"#, options: .regularExpression) {
            close()
            let marker = trimmed[mark].trimmingCharacters(in: .whitespaces)
            blocks.append(.item(marker: marker.first?.isNumber == true ? marker : "•",
                                depth: line.prefix { $0 == " " }.count / 2,
                                text: String(trimmed[mark.upperBound...])))
        } else {
            if !table.isEmpty { close() }
            paragraph.append(line)
        }
    }
    close()
    // A reply still being written may not have closed its fence.
    if fence != nil { blocks.append(.code(code.joined(separator: "\n"))) }
    return blocks
}

/// Bold, italic and inline code. A link is shown with its address and is not clickable, so its
/// words cannot hide where it leads.
func markdownInline(_ source: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    guard var out = try? AttributedString(markdown: source, options: options) else { return AttributedString(source) }
    for (link, range) in out.runs[\.link].reversed() {
        guard let link else { continue }
        out[range].link = nil
        if String(out[range].characters) != link.absoluteString {
            out.insert(AttributedString(" (\(link.absoluteString))"), at: range.upperBound)
        }
    }
    return out
}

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
