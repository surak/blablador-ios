package de.fz_juelich.blablador.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.LibraryBooks
import androidx.compose.material.icons.outlined.AutoFixHigh
import androidx.compose.material.icons.outlined.Balance
import androidx.compose.material.icons.outlined.Biotech
import androidx.compose.material.icons.outlined.Brush
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Chat
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.DocumentScanner
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.GraphicEq
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.PanTool
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material.icons.outlined.Psychology
import androidx.compose.material.icons.outlined.RecordVoiceOver
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.ViewInAr
import androidx.compose.ui.graphics.vector.ImageVector

/** A tool switch of the + panel that a slash command flips. */
enum class ToolSwitch(val label: String) { Web("Web search"), Python("Run Python"), Calendar("Calendar & contacts"), Images("Create images"), Memory("Memory") }

/** What a slash command does: the same actions the + panel takes. */
sealed interface SlashTarget {
    /** Sent as a message and handled by the chat (/goal, /btw). */
    data object Send : SlashTarget
    data class Panel(val action: PanelAction) : SlashTarget
    /** "text", "image", "video" or "speech", as the panel's onMode. */
    data class Mode(val mode: String) : SlashTarget
    data class Toggle(val tool: ToolSwitch) : SlashTarget
}

data class SlashCommand(val name: String, val icon: ImageVector, val description: String, val target: SlashTarget)

/** The / commands; one table for the suggestion list and for dispatch. The names are the same in every app. */
object SlashCommands {
    val all: List<SlashCommand> = listOf(
        SlashCommand("goal", Icons.Outlined.Flag, "Keep working until it's done", SlashTarget.Send),
        SlashCommand("btw", Icons.Outlined.Chat, "Ask something aside, while the reply is written", SlashTarget.Send),
        SlashCommand("photos", Icons.Outlined.Photo, "Attach photos", SlashTarget.Panel(PanelAction.Photos)),
        SlashCommand("files", Icons.Outlined.Description, "Attach PDFs, images or data files", SlashTarget.Panel(PanelAction.Files)),
        SlashCommand("paste", Icons.Outlined.ContentPaste, "Attach the image on the clipboard", SlashTarget.Panel(PanelAction.Paste)),
        SlashCommand("scan", Icons.Outlined.DocumentScanner, "Read the text in a picture", SlashTarget.Panel(PanelAction.ScanText)),
        SlashCommand("camera", Icons.Outlined.CameraAlt, "Take a photo", SlashTarget.Panel(PanelAction.Camera)),
        SlashCommand("text", Icons.Outlined.ChatBubbleOutline, "Reply with text", SlashTarget.Mode("text")),
        SlashCommand("image", Icons.Outlined.Brush, "Reply with an image", SlashTarget.Mode("image")),
        SlashCommand("video", Icons.Outlined.Movie, "Reply with a video", SlashTarget.Mode("video")),
        SlashCommand("speech", Icons.Outlined.GraphicEq, "Reply with speech", SlashTarget.Mode("speech")),
        SlashCommand("clone", Icons.Outlined.RecordVoiceOver, "Clone your voice", SlashTarget.Panel(PanelAction.CloneVoice)),
        SlashCommand("talk", Icons.Outlined.GraphicEq, "Talk with Blablador", SlashTarget.Panel(PanelAction.Talk)),
        SlashCommand("voices", Icons.Outlined.Tune, "Manage voices", SlashTarget.Panel(PanelAction.Voices)),
        SlashCommand("web", Icons.Outlined.Language, "Turn web search on or off", SlashTarget.Toggle(ToolSwitch.Web)),
        SlashCommand("python", Icons.Outlined.Code, "Turn Run Python on or off", SlashTarget.Toggle(ToolSwitch.Python)),
        SlashCommand("calendar", Icons.Outlined.Event, "Turn calendar & contacts on or off", SlashTarget.Toggle(ToolSwitch.Calendar)),
        SlashCommand("images", Icons.Outlined.Image, "Turn creating images on or off", SlashTarget.Toggle(ToolSwitch.Images)),
        SlashCommand("memory", Icons.Outlined.Psychology, "Turn memory on or off", SlashTarget.Toggle(ToolSwitch.Memory)),
        SlashCommand("knowledge", Icons.AutoMirrored.Outlined.LibraryBooks, "Knowledge bases", SlashTarget.Panel(PanelAction.Knowledge)),
        SlashCommand("connect", Icons.Outlined.Link, "Connected tools", SlashTarget.Panel(PanelAction.Mcp)),
        SlashCommand("skills", Icons.Outlined.AutoFixHigh, "Skills", SlashTarget.Panel(PanelAction.Skills)),
        SlashCommand("tasks", Icons.Outlined.Schedule, "Scheduled tasks", SlashTarget.Panel(PanelAction.Tasks)),
        SlashCommand("permissions", Icons.Outlined.PanTool, "What the assistant may do without asking", SlashTarget.Panel(PanelAction.Permissions)),
        SlashCommand("decide", Icons.Outlined.Balance, "Weigh options with the Clef decision model", SlashTarget.Panel(PanelAction.Decide)),
        SlashCommand("room", Icons.Outlined.ViewInAr, "Map a room from photos in 3D", SlashTarget.Panel(PanelAction.RoomMapper)),
        SlashCommand("proteins", Icons.Outlined.Biotech, "Fold, design and sample proteins", SlashTarget.Panel(PanelAction.Proteins)),
    )

    /** Commands whose name starts with what follows the "/". */
    fun matching(query: String): List<SlashCommand> = all.filter { it.name.startsWith(query.lowercase()) }

    /** The command and the text after it, or null when the text isn't exactly a command name followed by the end or a space. */
    fun parse(text: String): Pair<SlashCommand, String>? {
        if (!text.startsWith("/")) return null
        val body = text.drop(1)
        val end = body.indexOfFirst { it.isWhitespace() }.let { if (it < 0) body.length else it }
        val name = body.substring(0, end).lowercase()
        val command = all.firstOrNull { it.name == name } ?: return null
        return command to body.substring(end).trim()
    }

    /** For a switch: "on" → true, "off" → false, anything else flips [current]. */
    fun switchValue(argument: String, current: Boolean): Boolean = when (argument.lowercase()) {
        "on" -> true
        "off" -> false
        else -> !current
    }
}
