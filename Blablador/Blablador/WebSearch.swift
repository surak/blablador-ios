import Foundation

struct SearchResult: Codable, Hashable {
    let title: String
    let url: String
    let content: String?
}

/// A picture found online, shown next to the answer.
struct WebImage: Codable, Hashable {
    let title: String
    /// The page the picture is on.
    let url: String
    let image: String
    let thumbnail: String?
}

enum WebSearch {
    static let baseURL = URL(string: "https://search.blablador.fz-juelich.de/search")!
    static let maxResults = 6

    static func search(_ query: String, category: String? = nil, timeRange: String? = nil) async throws -> [SearchResult] {
        struct Response: Decodable { let results: [SearchResult] }
        var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: false)!
        components.queryItems = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "format", value: "json")
        ]
        if let category, ["general", "news", "science", "it"].contains(category) {
            components.queryItems?.append(URLQueryItem(name: "categories", value: category))
        }
        if let timeRange, ["day", "week", "month", "year"].contains(timeRange) {
            components.queryItems?.append(URLQueryItem(name: "time_range", value: timeRange))
        }
        let (data, response) = try await URLSession.shared.data(from: components.url!)
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw BlabladorAPIError.http(status: http.statusCode, body: "Web search failed.")
        }
        return Array(try JSONDecoder().decode(Response.self, from: data).results.prefix(maxResults))
    }

    static let maxImages = 4

    /// Image search; only pictures served over HTTPS are kept.
    static func searchImages(_ query: String) async throws -> [WebImage] {
        struct Item: Decodable {
            let title: String?
            let url: String?
            let img_src: String?
            let thumbnail_src: String?
        }
        struct Response: Decodable { let results: [Item] }
        var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: false)!
        components.queryItems = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "format", value: "json"),
            URLQueryItem(name: "categories", value: "images")
        ]
        let (data, response) = try await URLSession.shared.data(from: components.url!)
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw BlabladorAPIError.http(status: http.statusCode, body: "Image search failed.")
        }
        let https = { (link: String?) in link.flatMap { $0.hasPrefix("https://") ? $0 : nil } }
        let images = try JSONDecoder().decode(Response.self, from: data).results.compactMap { item -> WebImage? in
            guard let image = https(item.img_src), let page = https(item.url) else { return nil }
            return WebImage(title: item.title ?? "", url: page, image: image, thumbnail: https(item.thumbnail_src))
        }
        return Array(images.prefix(maxImages))
    }

    /// Formats results as the tool response handed back to the model.
    static func toolOutput(query: String, results: [(number: Int, result: SearchResult)]) -> String {
        guard !results.isEmpty else { return "No results for \"\(query)\"." }
        return results.map { number, result in
            "[\(number)] \(result.title)\nURL: \(result.url)\n\(result.content ?? "")"
        }.joined(separator: "\n\n")
    }

    static let tool: [String: Any] = [
        "type": "function",
        "function": [
            "name": "web_search",
            "description": "Search the web for current information, news, facts or anything you are unsure about. Returns titles, URLs and snippets.",
            "parameters": [
                "type": "object",
                "properties": [
                    "query": ["type": "string", "description": "The search query. Use specific keywords, not dates."],
                    "category": [
                        "type": "string",
                        "enum": ["general", "news", "science", "it"],
                        "description": "Use news for current events and headlines, science for papers, it for programming. Defaults to general."
                    ],
                    "time_range": [
                        "type": "string",
                        "enum": ["day", "week", "month", "year"],
                        "description": "Only return results from this period, e.g. day for today's news."
                    ]
                ],
                "required": ["query"]
            ]
        ]
    ]
}

extension WebSearch {
    static let imageTool: [String: Any] = [
        "type": "function",
        "function": [
            "name": "image_search",
            "description": "Find pictures online of a person, place, animal, plant, building, artwork, product or anything easier to understand when seen. The pictures are shown to the user next to your answer.",
            "parameters": [
                "type": "object",
                "properties": [
                    "query": ["type": "string", "description": "What to find pictures of, e.g. a full name or place."]
                ],
                "required": ["query"]
            ]
        ]
    ]

    static let systemPrompt = " You can use the web_search tool for current or uncertain information, and read_page to read a link the user gives you or a search result in full. Cite sources inline as [1], [2] matching the search results. When asked about a person, place or thing you don't know well, search the web first instead of saying you don't know. When the user asks about something that is easier to understand with a picture, such as a person, place, animal, building or artwork, also call image_search; the pictures are shown next to your answer, so don't include image links."
}

/// Image tools the chat model can call.
enum ImageTools {
    /// The text to draw from, for a reply asked again. A generate prompt is the request itself; an edit prompt is
    /// the change written on the next line, after the request the picture was drawn from.
    static func prompt(from request: String) -> String {
        let lines = request.split(separator: "\n", omittingEmptySubsequences: true)
        return lines.count > 1 ? lines.dropFirst().joined(separator: "\n") : request
    }

    static let generate: [String: Any] = [
        "type": "function",
        "function": [
            "name": "generate_image",
            "description": "Create a new image from a text description. Use when the user asks to draw, create, generate or imagine a picture.",
            "parameters": [
                "type": "object",
                "properties": [
                    "prompt": ["type": "string", "description": "Detailed description of the image, in English."]
                ],
                "required": ["prompt"]
            ]
        ]
    ]

    static let edit: [String: Any] = [
        "type": "function",
        "function": [
            "name": "edit_image",
            "description": "Edit the most recent image in the conversation (attached by the user or generated earlier). Use when the user asks to change, modify or restyle that image.",
            "parameters": [
                "type": "object",
                "properties": [
                    "prompt": ["type": "string", "description": "Instruction describing the change, in English."]
                ],
                "required": ["prompt"]
            ]
        ]
    ]
}

/// Fetches a web page (or PDF) and reduces it to readable text, for the read_page tool.
enum WebPage {
    /// Characters of page text handed to the model.
    static let maxCharacters = 24_000
    /// The most of a page read into memory; a bigger one is refused.
    static let maxBytes = 10_000_000

    struct Page {
        let title: String
        let url: URL
        let text: String
    }

    enum PageError: LocalizedError {
        case notAllowed, notText(String), tooLarge
        var errorDescription: String? {
            switch self {
            case .notAllowed: "Only public http(s) pages can be read."
            case let .notText(type): "This link is not a web page or PDF (\(type))."
            case .tooLarge: "This page is over 10 MB and was not read."
            }
        }
    }

    /// The body of a request, streamed and stopped at `limit` bytes, so a huge answer is never read whole into memory.
    static func data(for request: URLRequest, limit: Int = maxBytes) async throws -> (Data, URLResponse) {
        let (bytes, response) = try await URLSession.shared.bytes(for: request, delegate: RedirectCheck())
        if response.expectedContentLength > Int64(limit) { throw PageError.tooLarge }
        var data = Data()
        data.reserveCapacity(Int(min(max(response.expectedContentLength, 0), Int64(limit))))
        for try await byte in bytes {
            data.append(byte)
            if data.count > limit { throw PageError.tooLarge }
        }
        return (data, response)
    }

    static let tool: [String: Any] = [
        "type": "function",
        "function": [
            "name": "read_page",
            "description": "Read the text of a web page or online PDF. Use it for links the user gives you and to read search results in full when the snippet is not enough.",
            "parameters": [
                "type": "object",
                "properties": [
                    "url": ["type": "string", "description": "The full http(s) address."]
                ],
                "required": ["url"]
            ]
        ]
    ]

    /// Refuses local addresses, so a page or prompt can't make the app read from the user's own network. Only https:
    /// plain http can be changed on the way.
    static func isPublic(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", let host = url.host(percentEncoded: false) else { return false }
        return PublicNet.isPublicHost(host)
    }

    /// Follows a redirect only to a public https address whose name looks up to public addresses only, checked before
    /// anything is sent there.
    final class RedirectCheck: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest) async -> URLRequest? {
            guard let url = request.url, WebPage.isPublic(url), let host = url.host(percentEncoded: false), await PublicNet.resolvesPublic(host) else { return nil }
            return request
        }
    }

    static func read(_ address: String) async throws -> Page {
        guard var url = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines)) else { throw PageError.notAllowed }
        if url.scheme == "http", var components = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            components.scheme = "https"
            url = components.url ?? url
        }
        guard isPublic(url), let host = url.host(percentEncoded: false), await PublicNet.resolvesPublic(host) else { throw PageError.notAllowed }
        // Google Docs, Sheets and Slides shared by link: Google's own Markdown, CSV or text export.
        if let google = GoogleDocs.link(url) { return try await GoogleDocs.read(google, original: url) }
        var request = URLRequest(url: url, timeoutInterval: 30)
        request.setValue("Mozilla/5.0 (compatible; Blablador)", forHTTPHeaderField: "User-Agent")
        request.setValue("text/html,application/xhtml+xml,application/pdf,text/plain;q=0.9,*/*;q=0.5", forHTTPHeaderField: "Accept")
        let (data, response) = try await WebPage.data(for: request)
        let final = response.url ?? url
        guard isPublic(final) else { throw PageError.notAllowed }
        if let http = response as? HTTPURLResponse, (300..<400).contains(http.statusCode) {
            throw BlabladorAPIError.http(status: http.statusCode, body: "The page redirects to an address that is not a public https page.")
        }
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw BlabladorAPIError.http(status: http.statusCode, body: "The page could not be loaded.")
        }
        let type = (response.mimeType ?? "").lowercased()
        if type == "application/pdf" || data.starts(with: Array("%PDF".utf8)) {
            let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".pdf")
            try data.write(to: file)
            defer { try? FileManager.default.removeItem(at: file) }
            let document = try await PDFExtractor.extract(from: file)
            return Page(title: final.lastPathComponent, url: final, text: String(document.text.prefix(maxCharacters)))
        }
        guard type.isEmpty || type.hasPrefix("text/") || type.contains("html") || type.contains("xml") || type.contains("json") else {
            throw PageError.notText(type)
        }
        let html = String(decoding: data.prefix(3_000_000), as: UTF8.self)
        if !type.contains("html") && !html.lowercased().contains("<html") {
            return Page(title: final.lastPathComponent, url: final, text: String(html.prefix(maxCharacters)))
        }
        return Page(title: title(of: html) ?? final.host() ?? final.absoluteString, url: final, text: String(readableText(html).prefix(maxCharacters)))
    }

    static func title(of html: String) -> String? {
        guard let range = html.range(of: #"<title[^>]*>([\s\S]*?)</title>"#, options: [.regularExpression, .caseInsensitive]) else { return nil }
        let title = decodeEntities(String(html[range]).replacingOccurrences(of: #"<[^>]+>"#, with: "", options: .regularExpression))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return title.isEmpty ? nil : title
    }

    /// The page's main text: the <article> or <main> element when there is one, without scripts, menus and footers;
    /// headings, list items and paragraphs kept on their own lines.
    static func readableText(_ html: String) -> String {
        var body = html
        for tag in ["article", "main"] {
            if let range = html.range(of: "<\(tag)[\\s>][\\s\\S]*</\(tag)>", options: [.regularExpression, .caseInsensitive]),
               html[range].count > 500 {
                body = String(html[range])
                break
            }
        }
        for tag in ["script", "style", "noscript", "svg", "nav", "footer", "header", "aside", "form", "template", "iframe"] {
            body = body.replacingOccurrences(of: "<\(tag)[\\s>][\\s\\S]*?</\(tag)>", with: " ", options: [.regularExpression, .caseInsensitive])
        }
        body = body.replacingOccurrences(of: #"<!--[\s\S]*?-->"#, with: " ", options: .regularExpression)
        body = body.replacingOccurrences(of: #"<h[1-6][^>]*>"#, with: "\n\n## ", options: [.regularExpression, .caseInsensitive])
        body = body.replacingOccurrences(of: #"<li[^>]*>"#, with: "\n- ", options: [.regularExpression, .caseInsensitive])
        body = body.replacingOccurrences(of: #"<(br|/p|/div|/h[1-6]|/tr|/li|/section|/table|p|div|tr)[^>]*>"#, with: "\n", options: [.regularExpression, .caseInsensitive])
        body = body.replacingOccurrences(of: #"<(td|th)[^>]*>"#, with: " | ", options: [.regularExpression, .caseInsensitive])
        body = body.replacingOccurrences(of: #"<[^>]+>"#, with: "", options: .regularExpression)
        body = decodeEntities(body)
        let lines = body.components(separatedBy: "\n")
            .map { $0.replacingOccurrences(of: #"[ \t\u{00A0}]+"#, with: " ", options: .regularExpression).trimmingCharacters(in: .whitespaces) }
        var result: [String] = []
        for line in lines where !(line.isEmpty && result.last?.isEmpty != false) {
            // A list marker whose text ended up on a later line: join them.
            if !line.isEmpty, let last = result.indices.last {
                let previous = result[last].isEmpty && last > 0 ? last - 1 : last
                if result[previous] == "-" || result[previous] == "##" {
                    result[previous] += " " + line
                    result.removeSubrange((previous + 1)...)
                    continue
                }
            }
            result.append(line)
        }
        return result.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func decodeEntities(_ text: String) -> String {
        var text = text
        for (entity, character) in [("&nbsp;", " "), ("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&mdash;", "—"), ("&ndash;", "–"), ("&hellip;", "…"), ("&rsquo;", "’"), ("&lsquo;", "‘"), ("&rdquo;", "”"), ("&ldquo;", "“")] {
            text = text.replacingOccurrences(of: entity, with: character)
        }
        guard let regex = try? NSRegularExpression(pattern: #"&#(x?)([0-9a-fA-F]+);"#) else { return text }
        let ns = text as NSString
        var output = "", last = 0
        for match in regex.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
            output += ns.substring(with: NSRange(location: last, length: match.range.location - last))
            let hex = ns.substring(with: match.range(at: 1)) == "x"
            if let value = UInt32(ns.substring(with: match.range(at: 2)), radix: hex ? 16 : 10), let scalar = Unicode.Scalar(value) {
                output += String(Character(scalar))
            } else {
                output += ns.substring(with: match.range)
            }
            last = match.range.location + match.range.length
        }
        return output + ns.substring(from: last)
    }
}

/// Which addresses a page fetch may reach, as in bla and the desktop app (shared/src/public_net.rs). A model can be led
/// to any address, so only the public internet counts: nothing on this device, its network or the provider's, and no
/// address that only names one of those in another form (IPv4 inside IPv6, 6to4, NAT64). URLSession looks a name up
/// again when it connects, so a name that changes its answer in between isn't caught here; bla, the desktop app and
/// Android connect to the addresses they checked.
enum PublicNet {
    /// Whether an address, as 4 or 16 bytes, is on the public internet.
    static func isPublic(_ bytes: [UInt8]) -> Bool {
        let b = bytes.map(Int.init)
        if b.count == 4 { return isPublicV4(b) }
        guard b.count == 16 else { return false }
        let s = (0..<8).map { b[2 * $0] << 8 | b[2 * $0 + 1] }
        let v4 = { (hi: Int, lo: Int) in [hi >> 8, hi & 0xff, lo >> 8, lo & 0xff] }
        if s[0..<5].allSatisfy({ $0 == 0 }), s[5] == 0xffff { return isPublicV4(v4(s[6], s[7])) }
        if s[0..<6].allSatisfy({ $0 == 0 }) { return s[6] != 0 && isPublicV4(v4(s[6], s[7])) }
        if s[0] == 0x64, s[1] == 0xff9b { return s[2..<6].allSatisfy { $0 == 0 } && isPublicV4(v4(s[6], s[7])) }
        if s[0] == 0x2002 { return isPublicV4(v4(s[1], s[2])) }
        return !((s[0] == 0x0100 && s[1..<4].allSatisfy { $0 == 0 }) || (s[0] == 0x2001 && s[1] < 0x0200)
            || (s[0] == 0x2001 && s[1] == 0x0db8) || (s[0] == 0x3fff && s[1] < 0x1000) || s[0] & 0xfe00 == 0xfc00
            || s[0] & 0xffc0 == 0xfe80 || s[0] & 0xffc0 == 0xfec0 || s[0] & 0xff00 == 0xff00)
    }

    private static func isPublicV4(_ b: [Int]) -> Bool {
        let (a, x, c) = (b[0], b[1], b[2])
        return !(a == 0 || a == 10 || (a == 100 && (64...127).contains(x)) || a == 127 || (a == 169 && x == 254)
            || (a == 172 && (16...31).contains(x)) || (a == 192 && x == 0 && (c == 0 || c == 2)) || (a == 192 && x == 88 && c == 99)
            || (a == 192 && x == 168) || (a == 198 && (18...19).contains(x)) || (a == 198 && x == 51 && c == 100)
            || (a == 203 && x == 0 && c == 113) || a >= 224)
    }

    /// Whether a host, as written in an address, may be fetched before it is looked up: no local names and no address
    /// literal outside the public internet.
    static func isPublicHost(_ written: String) -> Bool {
        var host = written.lowercased()
        if host.hasPrefix("["), host.hasSuffix("]") { host = String(host.dropFirst().dropLast()) }
        while host.hasSuffix(".") { host.removeLast() }
        if host.isEmpty || host == "localhost" || [".local", ".localhost", ".internal", ".lan", ".home.arpa", ".intranet", ".corp"].contains(where: host.hasSuffix) { return false }
        var v6 = in6_addr()
        if host.contains(":") { return inet_pton(AF_INET6, host, &v6) == 1 && isPublic(withUnsafeBytes(of: v6) { Array($0) }) }
        var v4 = in_addr()
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        if labels.count == 4, inet_pton(AF_INET, host, &v4) == 1 { return isPublic(withUnsafeBytes(of: v4) { Array($0) }) }
        // A bare name resolves through local search domains; digits alone are an address in disguise.
        let number = { (label: Substring) -> Bool in
            label.hasPrefix("0x") ? label.dropFirst(2).allSatisfy(\.isHexDigit) : !label.isEmpty && label.allSatisfy(\.isNumber)
        }
        return labels.count > 1 && !labels.allSatisfy(number)
    }

    /// Whether every address the name looks up to is public.
    static func resolvesPublic(_ host: String) async -> Bool {
        var name = host
        if name.hasPrefix("["), name.hasSuffix("]") { name = String(name.dropFirst().dropLast()) }
        let lookup = name
        return await Task.detached {
            var hints = addrinfo(ai_flags: 0, ai_family: AF_UNSPEC, ai_socktype: SOCK_STREAM, ai_protocol: 0, ai_addrlen: 0, ai_canonname: nil, ai_addr: nil, ai_next: nil)
            var list: UnsafeMutablePointer<addrinfo>?
            guard getaddrinfo(lookup, nil, &hints, &list) == 0, let first = list else { return false }
            defer { freeaddrinfo(list) }
            var found = 0
            for entry in sequence(first: first, next: { $0.pointee.ai_next }) {
                guard let address = entry.pointee.ai_addr else { continue }
                let bytes: [UInt8]
                switch Int32(address.pointee.sa_family) {
                case AF_INET: bytes = address.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { withUnsafeBytes(of: $0.pointee.sin_addr) { Array($0) } }
                case AF_INET6: bytes = address.withMemoryRebound(to: sockaddr_in6.self, capacity: 1) { withUnsafeBytes(of: $0.pointee.sin6_addr) { Array($0) } }
                default: continue
                }
                guard isPublic(bytes) else { return false }
                found += 1
            }
            return found > 0
        }.value
    }
}

/// The web addresses a chat knows from somebody other than the model, as in `bla` and the desktop app
/// (shared/src/outside.rs). Once a chat has read something from outside, the model may be steered into an address
/// it put together and filled with what it knows; one that appears nowhere in the chat asks first.
struct KnownAddresses {
    private var known: Set<String> = []
    /// Something from outside is already in the chat: a search, a page, a document or a connected server's answer.
    /// Kept apart from the reply's own flag, which a lifted memory lock or a disappearing chat starts afresh.
    var read = false

    /// Takes in a message the chat already has.
    mutating func message(_ message: ChatMessage) {
        if message.role == .user { user(message.content) }
        // A page the model asked for is kept as a source too; it doesn't become known by having been opened once.
        let opened = (message.trace?.calls ?? []).filter { $0.tool == "read_page" }.reduce(into: Set<String>()) { named, call in
            named.formUnion(Self.named(in: call.arguments))
        }
        message.sources.filter { !opened.contains(Self.normal($0.url)) }.forEach { source($0.url) }
        read = read || !message.sources.isEmpty || !message.documents.isEmpty || !message.citations.isEmpty
        for call in message.trace?.calls ?? [] {
            result(tool: call.tool, arguments: call.arguments, output: call.result)
            read = read || Self.readsOutside(call.tool)
        }
    }

    /// Takes in a message from the chat a side question was asked in. Attached documents were folded into its text
    /// there, so they are left out: somebody else wrote them.
    mutating func context(_ message: ChatMessage) {
        read = true
        guard message.role == .user else { return }
        user(message.content.replacingOccurrences(of: #"<document name="[^"]*">[\s\S]*?</document>"#, with: "", options: .regularExpression))
    }

    /// Whether what this tool returned may have been written by somebody outside: any tool but those that only
    /// keep, plan, make or write something. A new tool counts as reading until it is put here.
    static func readsOutside(_ tool: String) -> Bool {
        !quiet.contains(tool)
    }

    /// The tools whose answers come from the app alone, the same on Android.
    static let quiet: Set<String> = [
        "remember", "forget", "use_skill", "goal_status", "update_plan", "schedule_task",
        "generate_image", "edit_image", "generate_speech", "drive_save",
        "create_event", "update_event", "delete_event", "create_reminder", "set_timer", "set_alarm",
    ]

    /// Takes in what the user wrote.
    mutating func user(_ text: String) {
        known.formUnion(Self.addresses(in: text, bare: true))
    }

    /// Takes in a source shown with a reply: the search found it.
    mutating func source(_ url: String) {
        known.insert(Self.normal(url))
    }

    /// Takes in what a tool returned. Only a search or a page adds addresses, and not those the model put in the
    /// call: a page or a search can repeat what it was asked for, which would make the model's own address look found.
    mutating func result(tool: String, arguments: String, output: String) {
        guard tool == "read_page" || tool == "web_search" else { return }
        known.formUnion(Self.addresses(in: output, bare: false).subtracting(Self.named(in: arguments)))
    }

    /// The addresses written in a call's arguments.
    static func named(in arguments: String) -> Set<String> {
        let asked = strings(in: ((try? JSONSerialization.jsonObject(with: Data(arguments.utf8))) as? [String: Any]) ?? [:])
        return addresses(in: asked, bare: true).union(addresses(in: asked.replacingOccurrences(of: "\\/", with: "/"), bare: true))
    }

    /// Whether this address was written in the chat by somebody other than the model.
    func knows(_ url: String) -> Bool {
        known.contains(Self.normal(url.trimmingCharacters(in: .whitespacesAndNewlines)))
    }

    /// An address as compared: without its fragment, which is never sent, and without a closing slash.
    static func normal(_ url: String) -> String {
        var url = String(url.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false).first ?? "")
        while url.hasSuffix("/") { url.removeLast() }
        return url
    }

    /// The web addresses written in a text. Where one ends is a guess in prose and Markdown, so each reading counts.
    static func addresses(in text: String, bare: Bool) -> Set<String> {
        var out: Set<String> = []
        let stops = CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "<>\"`|"))
        for word in text.components(separatedBy: stops) where !word.isEmpty {
            var found = false
            var rest = word[...]
            while let range = rest.range(of: "http") {
                let url = word[range.lowerBound...]
                rest = word[range.upperBound...]
                guard url.hasPrefix("http://") || url.hasPrefix("https://") else { continue }
                found = true
                out.insert(normal(String(url.split(whereSeparator: { $0 == ")" || $0 == "]" }).first ?? url)))
                var shorter = url
                out.insert(normal(String(shorter)))
                while let last = shorter.last, ".,;:!?)]}'*_".contains(last) {
                    shorter.removeLast()
                    out.insert(normal(String(shorter)))
                }
            }
            // People write example.org for https://example.org.
            if bare, !found, word.contains(".") {
                out.insert(normal("https://" + word.trimmingCharacters(in: CharacterSet(charactersIn: ".,;:!?()[]'"))))
            }
        }
        return out
    }

    /// Every text in a call's arguments.
    private static func strings(in value: Any) -> String {
        switch value {
        case let text as String: text + "\n"
        case let list as [Any]: list.map(strings).joined()
        case let map as [String: Any]: map.values.map(strings).joined()
        default: ""
        }
    }
}
