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
