package de.fz_juelich.blablador.data

import kotlinx.serialization.Serializable
import java.util.UUID

@Serializable
enum class ChatRole { system, user, assistant }

@Serializable
data class SearchResult(
    val title: String,
    val url: String,
    val content: String? = null,
)

/** A picture found online, shown next to the answer; [url] is the page it is on. */
@Serializable
data class WebImage(
    val title: String,
    val url: String,
    val image: String,
    val thumbnail: String? = null,
)

/** A PDF or photo attached to a message, reduced to its text on the device. */
@Serializable
data class DocumentAttachment(
    val id: String = UUID.randomUUID().toString(),
    val name: String,
    val text: String,
    val pageCount: Int,
    /** Pages without a text layer that were read with OCR. */
    val ocrPageCount: Int = 0,
    /** For data files (CSV, Excel, JSON…): the original file in DataFiles, given to Python as /data/<name>. [text] then holds a description and the first lines. */
    val dataFile: String? = null,
)

@Serializable
data class ChatMessage(
    val id: String = UUID.randomUUID().toString(),
    val role: ChatRole,
    val content: String,
    val date: Long = System.currentTimeMillis(),
    val isError: Boolean = false,
    val sources: List<SearchResult> = emptyList(),
    /** Facts saved to and deleted from long-term memory while answering. */
    val remembered: List<String> = emptyList(),
    val forgotten: List<String> = emptyList(),
    /** Tools of connected MCP servers used for this reply, as "Server: tool". */
    val toolCalls: List<String> = emptyList(),
    /**
     * Earlier versions of the chat from this message on (after an edit or a regenerate), each starting with its
     * own version of this message; [version] numbers them in the order they were made.
     */
    val alternatives: List<List<ChatMessage>> = emptyList(),
    val version: Int = 1,
    /** Skills loaded with use_skill, and skills the model offered to save. */
    val skillsUsed: List<String> = emptyList(),
    val suggestedSkills: List<Skill> = emptyList(),
    /** Pictures found online with image_search. */
    val webImages: List<WebImage> = emptyList(),
    /** File names in ImageStore: attachments on user messages, generated images on replies. */
    val images: List<String> = emptyList(),
    val documents: List<DocumentAttachment> = emptyList(),
    /** Speech generated with Drama 3, as file names in AudioStore. */
    val audio: List<String> = emptyList(),
    /** Videos made with alias-video, as file names in VideoStore. */
    val videos: List<String> = emptyList(),
    /** Knowledge-base excerpts the reply was based on, cited as [K1], [K2]… */
    val citations: List<KnowledgeCitation> = emptyList(),
    /** The model's thinking trace, streamed separately from the answer. */
    val reasoning: String = "",
    /** The plan the model keeps with update_plan. */
    val plan: List<PlanItem> = emptyList(),
    /** Model, time, tokens and tool calls of a reply. */
    val trace: Trace? = null,
    /** Tools, skills, knowledge bases and servers the user mentioned with @ (user messages). */
    val mentions: List<Mention> = emptyList(),
    /** Transient status shown while tools run, e.g. "Searching the web…". Not saved. */
    @kotlinx.serialization.Transient val status: String? = null,
    /**
     * How the reply ended when that is worth saying, e.g. that it was cut off at the model's output limit. Shown under
     * the reply and saved with it; unlike [isError] the reply still goes back with the next question.
     */
    val notice: String? = null,
    /** On the question of a chat that was asked aside (/btw): the title of the chat it was asked in. */
    val asideOf: String? = null,
    /**
     * What this reply was asked for: the text typed and the picture attached in image mode, the script in speech
     * mode, the prompt in video mode. A picture shows it under itself, and it is what asking again repeats.
     */
    val request: String? = null,
    /** What made this reply — generate_image, edit_image, generate_speech or generate_video — so that asking again
     * makes another one instead of answering it as a question. */
    val task: String? = null,
)

/** The title of the disappearing chat, which is never saved. */
const val DISAPPEARING_TITLE = "Disappearing chat"

@Serializable
data class Conversation(
    val id: String = UUID.randomUUID().toString(),
    val title: String,
    val model: String,
    val messages: List<ChatMessage> = emptyList(),
    /** Knowledge bases searched for this chat. */
    val knowledge: List<String> = emptyList(),
    val updatedAt: Long = System.currentTimeMillis(),
    /** Summary of the first [summaryCount] messages, sent instead of them once the chat got long. */
    val summary: String? = null,
    val summaryCount: Int? = null,
    /** Set with /goal: Blablador keeps working until it's reached. */
    val goal: Goal? = null,
    /** A disappearing chat: never saved, never indexed for search, and it writes nothing to memory. */
    val ephemeral: Boolean = false,
    /** What was said in the chat an aside (/btw) was asked in, sent ahead of its own messages. */
    val context: List<ChatMessage> = emptyList(),
    /** The user chose the title: the helper model leaves it alone. */
    val customTitle: Boolean = false,
    /** The chat read outside content (web results, documents, device data): memory changes are refused until lifted. */
    val memoryLocked: Boolean = false,
    /** Optional tool groups the model turned on with enable_tools; their tools go out for the rest of the chat. */
    val toolGroups: List<String> = emptyList(),
) {
    /** Chats that go when the user leaves them. */
    val isEphemeral: Boolean get() = ephemeral

    /** Memory changes are refused in this chat: it read outside content and the user hasn't lifted the lock. */
    val isMemoryLocked: Boolean get() = memoryLocked && !ephemeral

    /** Messages of every version, for deleting their files. */
    val allMessages: List<ChatMessage>
        get() {
            fun expand(messages: List<ChatMessage>): List<ChatMessage> = messages.flatMap { listOf(it) + it.alternatives.flatMap(::expand) }
            return expand(messages)
        }
}

data class RemoteModel(val id: String) {
    /** Models that cannot be used for text chat. */
    val isChatCapable: Boolean
        get() {
            // The five molecular models are asynchronous job APIs and fail as chat models. They are named one by
            // one, not by their alias- prefix: alias-fast, alias-flux2 and the rest are ordinary chat models.
            if (id.trim() in Molecular.ALIASES || displayName.trim() in Molecular.ALIASES) return false
            val lowered = id.lowercase()
            return listOf("embedding", "rerank", "whisper", "flux", "image", "video", "voice", "davinci", "anonymizer", "ocr", "clef")
                .none { lowered.contains(it) }
        }

    /** "15 - DeepSeek-V4.1-Flash on JUWELS Booster" -> "DeepSeek-V4.1-Flash on JUWELS Booster" */
    val displayName: String get() = id.replace(Regex("""^\d+\s*-\s*"""), "")
}

/** What a reply says while the model works, picked at random like a potato would. */
object PotatoVerbs {
    val all = listOf("Potatoing", "Spudding", "Mashing", "Tuberising", "Peeling", "Sprouting", "Roasting", "Baking",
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
        "Spud-gunning", "Mr-Potato-Head-ing")
    fun random(): String = all.random() + "…"
}
