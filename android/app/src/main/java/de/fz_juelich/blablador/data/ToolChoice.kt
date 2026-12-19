package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Every tool's definition and prompt line costs tokens on each request, and unrelated tools distract the model.
 * The core tools always go out, with [tool] (`enable_tools`), whose description lists the optional groups. When the
 * model calls it, the group's tools are sent from the next request on for the rest of the chat (kept in
 * [Conversation.toolGroups]) and the result carries the group's prompt lines. As in bla, a hidden tool the model
 * calls by name still runs.
 */
object ToolChoice {
    const val NAME = "enable_tools"

    data class Group(val name: String, val summary: String, val tools: List<String>, val prompt: String)

    val documents = Group("documents", "save_document: Word, PowerPoint or Excel files from Markdown", listOf("save_document"), DocumentTools.SYSTEM_PROMPT)
    val schedule = Group("schedule", "schedule_task: do something later or regularly (reminders, daily summaries)", listOf("schedule_task"),
        "Use schedule_task when the user wants something done later or regularly.")
    val skills = Group("skills", "suggest_skill: offer to save a reusable procedure as a skill", listOf("suggest_skill"), SkillLibrary.SYSTEM_PROMPT)
    val all = listOf(documents, schedule, skills)

    fun group(name: String) = all.firstOrNull { it.name == name }

    /**
     * Groups whose tools go out: those turned on in the chat, plus documents whenever Python is on (its prompt
     * refers to save_document). A scheduled task never schedules more.
     */
    fun active(on: Collection<String>, python: Boolean, scheduledTask: Boolean): List<Group> = all.filter { g ->
        (g.name in on || (g == documents && python)) && !(g == schedule && scheduledTask)
    }

    /** Groups the model may still turn on; none left, no `enable_tools`. */
    fun offered(on: Collection<String>, python: Boolean, scheduledTask: Boolean): List<Group> {
        val active = active(on, python, scheduledTask)
        return all.filter { it !in active && !(it == schedule && scheduledTask) }
    }

    /** The `enable_tools` definition listing [groups], one line each. */
    fun tool(groups: List<Group>): JsonObject = buildJsonObject {
        put("type", "function")
        put("function", buildJsonObject {
            put("name", NAME)
            put("description", "Turn on more tools. Only the core tools are loaded; call this with the groups a task needs, and their tools are there from your next step.\nGroups:\n" +
                groups.joinToString("\n") { "- ${it.name}: ${it.summary}" })
            put("parameters", buildJsonObject {
                put("type", "object")
                put("properties", buildJsonObject {
                    put("groups", buildJsonObject {
                        put("type", "array")
                        put("items", buildJsonObject {
                            put("type", "string")
                            put("enum", buildJsonArray { groups.forEach { add(JsonPrimitive(it.name)) } })
                        })
                    })
                })
                put("required", buildJsonArray { add(JsonPrimitive("groups")) })
            })
        })
    }

    /** The groups the `enable_tools` among [tools] offered (empty when it wasn't sent). */
    fun offeredIn(tools: List<JsonObject>): Set<String> = tools
        .mapNotNull { it["function"] as? JsonObject }
        .firstOrNull { (it["name"] as? JsonPrimitive)?.content == NAME }
        ?.let { ((((it["parameters"] as? JsonObject)?.get("properties") as? JsonObject)?.get("groups") as? JsonObject)?.get("items") as? JsonObject)?.get("enum") as? JsonArray }
        .orEmpty().mapNotNull { (it as? JsonPrimitive)?.content }.toSet()

    /** The group names in an `enable_tools` call. */
    fun requested(arguments: JsonObject?): List<String> =
        (arguments?.get("groups") as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.content }

    /** Applies a call: the groups now on, and the result for the model (with the new groups' prompt lines). */
    fun enable(on: List<String>, requested: List<String>, allowed: List<Group>): Pair<List<String>, String> {
        val unknown = requested.filter { r -> allowed.none { it.name == r } && r !in on }
        if (requested.isEmpty() || unknown.isNotEmpty()) {
            return on to "No such tool group: ${unknown.joinToString(", ").ifEmpty { "(none given)" }}. The groups: ${allowed.joinToString(", ") { it.name }}."
        }
        val added = allowed.filter { it.name in requested && it.name !in on }
        if (added.isEmpty()) return on to "Already on: ${requested.joinToString(", ")}."
        return (on + added.map { it.name }) to
            "Turned on: ${added.joinToString(", ") { it.name }}. New tools: ${added.flatMap { it.tools }.joinToString(", ")}.\n\n" +
            added.joinToString(" ") { it.prompt }
    }
}
