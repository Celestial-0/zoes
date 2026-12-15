import Foundation

/// A page file's own stylesheets and scripts, put into the page: the phone has no folder to load them from.
enum PageAssets {
    /// The most the page may grow to with its files in it.
    static let budget = 4 * PageText.max

    /// `html` with each plain `<link rel="stylesheet" href>` and empty `<script src>` naming a file beside `path` replaced
    /// by that file's text, as `read` gives it. Only real elements count: not text in comments, scripts or other raw
    /// text. A tag with other attributes (a module, `defer`, `media`, `integrity`, …) stays, since inline it would run or
    /// apply differently. `complete` is false when a file couldn't be read, the page would pass `budget`, or the page or a
    /// file changed while it was put together; what couldn't go in stays a tag.
    @MainActor
    static func inlined(_ html: String, at path: String, read: @MainActor @Sendable (String) async -> String?) async -> (html: String, complete: Bool) {
        let out = NSMutableString(string: html)
        var complete = true
        // Each file is read once per page, a file that couldn't be read too.
        var texts: [String: String?] = [:]
        for tag in tags(html).reversed() {
            // A page the row has moved past asks the host for nothing more.
            if Task.isCancelled { return (out as String, false) }
            let file = sibling(tag.ref, of: path)
            if texts[file] == nil { texts[file] = .some(await read(file)) }
            guard let text = texts[file] ?? nil else {
                complete = false
                continue
            }
            let element = embedded(tag.element, text)
            guard out.length - tag.range.length + (element as NSString).length <= budget else {
                complete = false
                break
            }
            out.replaceCharacters(in: tag.range, with: element)
        }
        // The agent may write while the files are read: a page put together from two versions isn't the page.
        if complete, !texts.isEmpty {
            if await read(path) != html { complete = false }
            for (file, text) in texts where complete {
                if Task.isCancelled {
                    complete = false
                } else if await read(file) != text {
                    complete = false
                }
            }
        }
        return (out as String, complete)
    }

    /// The element for `text` as a `data:` URL, which keeps its source byte for byte, whatever it holds.
    static func embedded(_ element: String, _ text: String) -> String {
        let data = Data(text.utf8).base64EncodedString()
        return element == "script"
            ? #"<script src="data:text/javascript;charset=utf-8;base64,\#(data)"></script>"#
            : #"<link rel="stylesheet" href="data:text/css;charset=utf-8;base64,\#(data)">"#
    }

    /// Where `ref` points from the page at `path`, with `.` and `..` resolved; a `..` above where `path` starts stays.
    static func sibling(_ ref: String, of path: String) -> String {
        var parts = path.split(separator: "/", omittingEmptySubsequences: false).dropLast().map(String.init)
        for part in ref.split(separator: "/").map(String.init) {
            switch part {
            case "", ".": continue
            case "..":
                if parts == [""] { continue }
                if let last = parts.last, last != ".." { parts.removeLast() } else { parts.append("..") }
            default: parts.append(part)
            }
        }
        return parts.joined(separator: "/")
    }

    struct Tag: Equatable {
        let range: NSRange
        let element: String
        let ref: String
    }

    /// The asset elements of `html` that can go in whole, by their UTF-16 ranges, in order.
    static func tags(_ html: String) -> [Tag] {
        let s = Array(html.utf16)
        var found: [Tag] = []
        var i = 0
        while i < s.count {
            guard s[i] == lt else {
                i += 1
                continue
            }
            if starts(s, i, "<!--") {
                i = commentEnd(s, i + 4)
                continue
            }
            guard i + 1 < s.count, letter(s[i + 1]) else {
                i += 1
                continue
            }
            // A tag never closed leaves nothing after it that is surely markup.
            guard let opened = open(s, i) else { break }
            let (name, attrs, end) = opened
            switch name {
            case "script":
                guard let close = find(s, end, "</script"), let closed = find(s, close, ">").map({ $0 + 1 }) else { return found }
                let empty = s[end..<close].allSatisfy(space)
                if empty, let src = attrs["src"].map(reference), attrs.keys.allSatisfy({ $0 == "src" || $0 == "type" }),
                   ["text/javascript", "application/javascript", nil].contains(attrs["type"]?.lowercased()), beside(src) {
                    found.append(Tag(range: NSRange(location: i, length: closed - i), element: "script", ref: src.removingPercentEncoding ?? src))
                }
                i = closed
            case "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript":
                i = find(s, end, "</\(name)").flatMap { find(s, $0, ">") }.map { $0 + 1 } ?? s.count
            case "link":
                if attrs["rel"]?.lowercased() == "stylesheet", let href = attrs["href"].map(reference), beside(href),
                   attrs.keys.allSatisfy({ ["rel", "href", "type", "media"].contains($0) }),
                   ["text/css", nil].contains(attrs["type"]?.lowercased()), ["all", nil].contains(attrs["media"]?.lowercased()) {
                    found.append(Tag(range: NSRange(location: i, length: end - i), element: "style", ref: href.removingPercentEncoding ?? href))
                }
                i = end
            default:
                i = end
            }
        }
        return found
    }

    /// Where a comment whose text starts at `i` ends, as HTML reads it: `<!-->` and `<!--->` end at once, else the first
    /// `-->` or `--!>`.
    private static func commentEnd(_ s: [UInt16], _ i: Int) -> Int {
        if starts(s, i, ">") { return i + 1 }
        if starts(s, i, "->") { return i + 2 }
        var j = i
        while j < s.count {
            if starts(s, j, "-->") { return j + 3 }
            if starts(s, j, "--!>") { return j + 4 }
            j += 1
        }
        return s.count
    }

    /// The tag opening at `i`: its lowercased name, attributes by lowercased name with values unquoted, and where it ends.
    private static func open(_ s: [UInt16], _ start: Int) -> (String, [String: String], Int)? {
        var i = start + 1
        let nameStart = i
        while i < s.count, !space(s[i]), s[i] != gt, s[i] != slash { i += 1 }
        let name = text(s[nameStart..<i]).lowercased()
        var attrs: [String: String] = [:]
        while i < s.count {
            if space(s[i]) || s[i] == slash {
                i += 1
                continue
            }
            if s[i] == gt { return (name, attrs, i + 1) }
            let keyStart = i
            while i < s.count, !space(s[i]), s[i] != gt, s[i] != slash, s[i] != eq { i += 1 }
            let key = text(s[keyStart..<i]).lowercased()
            while i < s.count, space(s[i]) { i += 1 }
            var value = ""
            if i < s.count, s[i] == eq {
                i += 1
                while i < s.count, space(s[i]) { i += 1 }
                if i < s.count, s[i] == dquote || s[i] == squote {
                    let quote = s[i]
                    guard let close = s[(i + 1)...].firstIndex(of: quote) else { return nil }
                    value = text(s[(i + 1)..<close])
                    i = close + 1
                } else {
                    let valueStart = i
                    while i < s.count, !space(s[i]), s[i] != gt { i += 1 }
                    value = text(s[valueStart..<i])
                }
            }
            if attrs[key] == nil { attrs[key] = value }
        }
        return nil
    }

    /// An attribute's value as HTML reads it, its character references decoded. Its URL escapes stay until it has been
    /// checked for a query or fragment, as `%23` in a name is no fragment.
    static func reference(_ value: String) -> String {
        var out = ""
        var rest = Substring(value)
        while let amp = rest.firstIndex(of: "&") {
            out += rest[..<amp]
            rest = rest[amp...]
            guard let semi = rest.prefix(12).firstIndex(of: ";") else {
                out += "&"
                rest = rest.dropFirst()
                continue
            }
            let name = rest[rest.index(after: rest.startIndex)..<semi]
            let named = ["amp": "&", "lt": "<", "gt": ">", "quot": "\"", "apos": "'"][String(name)]
            let code = name.hasPrefix("#x") || name.hasPrefix("#X") ? UInt32(name.dropFirst(2), radix: 16) : name.hasPrefix("#") ? UInt32(name.dropFirst()) : nil
            if let char = named ?? code.flatMap({ Unicode.Scalar($0) }).map({ String(Character($0)) }) {
                out += char
                rest = rest[rest.index(after: semi)...]
            } else {
                out += "&"
                rest = rest.dropFirst()
            }
        }
        out += rest
        return out
    }

    /// Whether `ref` names a file beside the page rather than a web address, a data URL or the machine's root.
    private static func beside(_ ref: String) -> Bool {
        !ref.isEmpty && !ref.contains(":") && !ref.hasPrefix("/") && !ref.contains("?") && !ref.contains("#")
    }

    private static let lt = unit("<")
    private static let gt = unit(">")
    private static let slash = unit("/")
    private static let eq = unit("=")
    private static let dquote = unit("\"")
    private static let squote = unit("'")

    private static func unit(_ c: Unicode.Scalar) -> UInt16 { UInt16(c.value) }
    private static func text(_ s: ArraySlice<UInt16>) -> String { String(decoding: s, as: UTF16.self) }
    private static func lower(_ c: UInt16) -> UInt16 { (65...90).contains(c) ? c + 32 : c }
    private static func letter(_ c: UInt16) -> Bool { (65...90).contains(c) || (97...122).contains(c) }
    private static func space(_ c: UInt16) -> Bool { c == 32 || (9...13).contains(c) }

    /// Whether `literal`, in any case, starts at `i`.
    private static func starts(_ s: [UInt16], _ i: Int, _ literal: String) -> Bool {
        let l = Array(literal.utf16)
        return i + l.count <= s.count && zip(s[i..<(i + l.count)], l).allSatisfy { lower($0) == lower($1) }
    }

    /// Where `literal`, in any case, next starts from `i`.
    private static func find(_ s: [UInt16], _ i: Int, _ literal: String) -> Int? {
        let n = literal.utf16.count
        guard n > 0, i <= s.count - n else { return nil }
        return (i...(s.count - n)).first { starts(s, $0, literal) }
    }
}
