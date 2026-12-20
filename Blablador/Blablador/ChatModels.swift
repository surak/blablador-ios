import Foundation

enum ChatRole: String, Codable {
    case system
    case user
    case assistant
}

struct ChatMessage: Identifiable, Codable, Equatable {
    var id = UUID()
    var role: ChatRole
    var content: String
    var date = Date()
    var isError = false
    var sources: [SearchResult] = []
    /// Facts saved to and deleted from long-term memory while answering.
    var remembered: [String] = []
    var forgotten: [String] = []
    /// Skills loaded with use_skill, and skills the model offered to save.
    var skillsUsed: [String] = []
    var suggestedSkills: [Skill] = []
    /// Pictures found online with image_search.
    var webImages: [WebImage] = []
    /// File names in ImageStore: attachments on user messages, generated images on replies.
    var images: [String] = []
    /// PDFs attached to user messages, as extracted text.
    var documents: [DocumentAttachment] = []
    /// Speech generated with Drama 3, as file names in AudioStore.
    var audio: [String] = []
    /// Videos made with alias-video, as file names in VideoStore.
    var videos: [String] = []
    /// Knowledge base excerpts the reply was based on.
    var citations: [KnowledgeCitation] = []
    /// Tool calls made in agent mode.
    var steps: [AgentStep] = []
    /// The model's thinking trace, streamed separately from the answer.
    var reasoning = ""
    /// Earlier versions of the chat from this message on (after an edit or a regenerate), each starting with its
    /// own version of this message; `version` numbers them in the order they were made.
    var alternatives: [[ChatMessage]] = []
    var version = 1
    /// The plan the model keeps with update_plan.
    var plan: [PlanItem] = []
    /// Model, time, tokens and tool calls of a reply.
    var trace: Trace?
    /// Tools, skills, knowledge bases and servers the user mentioned with @ (user messages).
    var mentions: [Mention] = []
    /// Transient status shown while tools run, e.g. "Searching the web…"
    var status: String?
    /// The question this reply was made for, in a chat where the answers are not answers in words: the text the
    /// user typed and the picture they attached in image mode, the script in speech mode, the prompt in video mode.
    /// A reply shows it until it is answered again, and the composer starts from it, so asking twice for the same
    /// picture — "make it, now fix the prompt" — does the same thing twice instead of quietly becoming a chat.
    var request: String?
    /// What made this reply: `generate_image`, `edit_image`, `generate_speech` or `generate_video`, so asking again
    /// repeats it on the image or voice the first reply made rather than starting over as a chat.
    var task: String?
    /// On the question of a chat that was asked aside (/btw): the title of the chat it was asked in.
    var asideOf: String?
    /// How the reply ended when that is worth saying, e.g. that it was cut off at the model's output limit.
    /// Shown under the reply and saved with it; unlike `isError` the reply still goes back with the next question.
    var notice: String?

    private enum CodingKeys: String, CodingKey { case id, role, content, date, isError, sources, webImages, remembered, forgotten, skillsUsed, suggestedSkills, alternatives, version, images, documents, audio, videos, citations, steps, reasoning, plan, trace, mentions, asideOf, request, task, notice }

    init(role: ChatRole, content: String, images: [String] = [], documents: [DocumentAttachment] = []) {
        self.role = role
        self.content = content
        self.images = images
        self.documents = documents
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        role = try c.decode(ChatRole.self, forKey: .role)
        content = try c.decode(String.self, forKey: .content)
        date = try c.decode(Date.self, forKey: .date)
        isError = try c.decode(Bool.self, forKey: .isError)
        sources = try c.decodeIfPresent([SearchResult].self, forKey: .sources) ?? []
        remembered = try c.decodeIfPresent([String].self, forKey: .remembered) ?? []
        forgotten = try c.decodeIfPresent([String].self, forKey: .forgotten) ?? []
        skillsUsed = try c.decodeIfPresent([String].self, forKey: .skillsUsed) ?? []
        alternatives = try c.decodeIfPresent([[ChatMessage]].self, forKey: .alternatives) ?? []
        version = try c.decodeIfPresent(Int.self, forKey: .version) ?? 1
        suggestedSkills = try c.decodeIfPresent([Skill].self, forKey: .suggestedSkills) ?? []
        webImages = try c.decodeIfPresent([WebImage].self, forKey: .webImages) ?? []
        images = try c.decodeIfPresent([String].self, forKey: .images) ?? []
        documents = try c.decodeIfPresent([DocumentAttachment].self, forKey: .documents) ?? []
        audio = try c.decodeIfPresent([String].self, forKey: .audio) ?? []
        videos = try c.decodeIfPresent([String].self, forKey: .videos) ?? []
        citations = try c.decodeIfPresent([KnowledgeCitation].self, forKey: .citations) ?? []
        steps = try c.decodeIfPresent([AgentStep].self, forKey: .steps) ?? []
        reasoning = try c.decodeIfPresent(String.self, forKey: .reasoning) ?? ""
        plan = try c.decodeIfPresent([PlanItem].self, forKey: .plan) ?? []
        trace = try c.decodeIfPresent(Trace.self, forKey: .trace)
        mentions = try c.decodeIfPresent([Mention].self, forKey: .mentions) ?? []
        asideOf = try c.decodeIfPresent(String.self, forKey: .asideOf)
        request = try c.decodeIfPresent(String.self, forKey: .request)
        task = try c.decodeIfPresent(String.self, forKey: .task)
        notice = try c.decodeIfPresent(String.self, forKey: .notice)
    }
}

struct Conversation: Identifiable, Codable, Equatable {
    var id = UUID()
    var title: String
    /// The user chose the title (here, in the history or with `/rename` in bla): the helper model leaves it alone.
    var customTitle: Bool?
    var model: String
    var messages: [ChatMessage] = []
    var updatedAt = Date()
    /// Knowledge bases searched for every message in this chat.
    var knowledge: [UUID]?
    /// Folder the agent works in; nil for a normal chat.
    var workspace: String?
    /// The user allowed shell commands for this chat without asking each time.
    var allowsCommands: Bool?
    /// Summary of the first `summaryCount` messages, sent instead of them once the chat got long.
    var summary: String?
    var summaryCount: Int?
    /// Set with /goal: Blablador keeps working until it's reached.
    var goal: Goal?
    /// A disappearing chat: it is never saved, never indexed for search and writes nothing to memory.
    var ephemeral: Bool?
    /// The chat read outside content (web results, documents, files, device data): memory changes are refused
    /// in it until the user lifts the lock.
    var memoryLocked: Bool?
    /// What was said in the chat an aside (/btw) was asked in, sent ahead of its own messages.
    var context: [ChatMessage]?
    /// The bla session answering this chat (`/proof` on the Mac): its later messages go to `bla -r` instead of a model.
    var blaSession: String?
    /// The bla session this chat is, when it was had in the terminal (`Blablador --chats put`): the command line and the
    /// app share one history.
    var cliSession: String?

    /// Chats that go when the app is closed.
    var isEphemeral: Bool { ephemeral == true }

    /// Memory changes are refused in this chat: it read outside content and the user hasn't lifted the lock.
    var isMemoryLocked: Bool { memoryLocked == true && !isEphemeral }

    /// Messages of every version, for deleting their files.
    var allMessages: [ChatMessage] {
        func expand(_ messages: [ChatMessage]) -> [ChatMessage] {
            messages.flatMap { [$0] + $0.alternatives.flatMap(expand) }
        }
        return expand(messages)
    }

    static func new(model: String) -> Conversation {
        Conversation(title: "New chat", model: model)
    }
}

struct RemoteModel: Identifiable, Codable, Hashable {
    let id: String

    /// Models that cannot be used for text chat.
    var isChatCapable: Bool {
        let lowered = id.lowercased()
        // The molecular models are asynchronous job APIs, not completions; they are named outright because
        // other alias-* models (alias-fast and friends) are ordinary chat models.
        if Molecular.Kind.aliases.contains(lowered) { return false }
        let excluded = ["embedding", "rerank", "whisper", "flux", "image", "video", "voice", "davinci", "anonymizer", "clef"]
        return !excluded.contains { lowered.contains($0) }
    }

    var displayName: String {
        // "15 - DeepSeek-V4.1-Flash on JUWELS Booster" -> "DeepSeek-V4.1-Flash on JUWELS Booster"
        if let range = id.range(of: #"^\d+\s*-\s*"#, options: .regularExpression) {
            return String(id[range.upperBound...])
        }
        return id
    }
}

/// What a reply says while the model works, picked at random like a potato would.
enum PotatoVerbs {
    static let all = ["Potatoing", "Spudding", "Mashing", "Tuberising", "Peeling", "Sprouting", "Roasting", "Baking",
                      "Frying", "Boiling", "Chipping", "Hash-browning", "Rösti-ing", "Gratinating", "Scalloping",
                      "Wedging", "Tater-totting", "Jacketing", "Eye-sprouting", "Earthing up", "Harvesting", "Digging",
                      "Gnocchi-ing", "Croquetting", "Latke-ing", "Dauphinoising", "Smashing", "Crisping", "Fermenting",
                      "Couch-potatoing", "Hot-potatoing", "Sofa-spudding", "Deep-frying", "Air-frying",
                      "Blanching", "Parboiling", "Hasselbacking", "Fondant-ing", "Boulangère-ing", "Duchess-ing",
                      "Ricing", "Pommes-friting", "Curly-frying", "Tornado-potatoing", "Knödel-ing",
                      "Kartoffelsalat-ing", "Stamppotting", "Colcannoning", "Bubble-and-squeaking", "Aloo-ing",
                      "Papas-ing", "Peruna-ing", "Kartoffeling", "Aardappeling", "Maris-Pipering",
                      "King-Edwarding", "Yukon-Golding", "Bintje-ing", "Russet-ing", "Chitting", "Hilling up",
                      "Trenching", "Lifting", "Curing", "Sacking", "Grating", "Chive-snipping", "Sour-creaming",
                      "Spud-gunning", "Mr-Potato-Head-ing"]
    static var random: String { (all.randomElement() ?? "Potatoing") + "…" }
}
