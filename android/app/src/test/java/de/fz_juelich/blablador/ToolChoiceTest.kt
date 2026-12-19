package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.Conversation
import de.fz_juelich.blablador.data.ToolChoice
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ToolChoiceTest {
    private fun names(groups: List<ToolChoice.Group>) = groups.map { it.name }

    @Test fun aNewChatSendsOnlyEnableTools() {
        assertEquals(emptyList<String>(), names(ToolChoice.active(emptyList(), python = false, scheduledTask = false)))
        assertEquals(listOf("documents", "schedule", "skills"), names(ToolChoice.offered(emptyList(), python = false, scheduledTask = false)))
    }

    @Test fun theDescriptionListsEachGroupOnALine() {
        val f = ToolChoice.tool(ToolChoice.all)["function"]!!.jsonObject
        assertEquals("enable_tools", f["name"]!!.jsonPrimitive.content)
        val d = f["description"]!!.jsonPrimitive.content
        ToolChoice.all.forEach { g -> assertTrue(d.lines().any { it.startsWith("- ${g.name}: ") }) }
        assertEquals(setOf("documents", "schedule", "skills"), ToolChoice.offeredIn(listOf(ToolChoice.tool(ToolChoice.all))))
    }

    // No keyword in the user's words decides any more (the keyword version lost the tool for "Ping me at noon"): the model asks.
    @Test fun anyWordingWorksBecauseTheModelAsks() {
        val call = buildJsonObject { put("groups", JsonArray(listOf(JsonPrimitive("schedule")))) }
        val (on, result) = ToolChoice.enable(emptyList(), ToolChoice.requested(call), ToolChoice.all)
        assertEquals(listOf("schedule"), on)
        assertTrue(result.contains("schedule_task"))
        assertTrue(result.contains(ToolChoice.schedule.prompt))
        assertEquals(listOf("schedule"), names(ToolChoice.active(on, python = false, scheduledTask = false)))
        assertFalse("schedule" in names(ToolChoice.offered(on, python = false, scheduledTask = false)))
    }

    @Test fun enabledGroupsStayForTheChatAndAreSaved() {
        val c = Conversation(title = "t", model = "m", toolGroups = listOf("skills"))
        val back = BlabladorApi.json.decodeFromString(Conversation.serializer(), BlabladorApi.json.encodeToString(Conversation.serializer(), c))
        assertEquals(listOf("skills"), back.toolGroups)
        val old = BlabladorApi.json.decodeFromString(Conversation.serializer(), """{"title":"t","model":"m"}""")
        assertEquals(emptyList<String>(), old.toolGroups)
    }

    @Test fun pythonKeepsDocumentsAndTasksNeverSchedule() {
        assertEquals(listOf("documents"), names(ToolChoice.active(emptyList(), python = true, scheduledTask = false)))
        assertEquals(emptyList<String>(), names(ToolChoice.active(listOf("schedule"), python = false, scheduledTask = true)))
        assertFalse("schedule" in names(ToolChoice.offered(emptyList(), python = false, scheduledTask = true)))
    }

    @Test fun unknownOrRepeatedGroups() {
        val (on, result) = ToolChoice.enable(listOf("skills"), listOf("lasers"), ToolChoice.offered(listOf("skills"), false, false))
        assertEquals(listOf("skills"), on)
        assertTrue(result.startsWith("No such tool group: lasers"))
        assertTrue(ToolChoice.enable(listOf("skills"), listOf("skills"), emptyList()).second.startsWith("Already on"))
        assertEquals(emptyList<String>(), ToolChoice.requested(null))
    }
}
