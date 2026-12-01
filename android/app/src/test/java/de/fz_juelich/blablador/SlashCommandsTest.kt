package de.fz_juelich.blablador

import de.fz_juelich.blablador.ui.PanelAction
import de.fz_juelich.blablador.ui.SlashCommands
import de.fz_juelich.blablador.ui.SlashTarget
import de.fz_juelich.blablador.ui.ToolSwitch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SlashCommandsTest {
    @Test fun namesAreTheSharedOnesAndUnique() {
        val names = SlashCommands.all.map { it.name }
        assertEquals(names.size, names.toSet().size)
        listOf("goal", "btw", "photos", "files", "paste", "scan", "camera", "text", "image", "video", "speech", "clone", "talk",
            "voices", "web", "python", "calendar", "images", "memory", "knowledge", "connect", "skills", "tasks", "permissions",
            "decide", "room", "proteins").forEach { assertTrue(it, it in names) }
    }

    @Test fun parsesExactNamesOnly() {
        val (image, ask) = SlashCommands.parse("/Image a red fox")!!
        assertEquals(SlashTarget.Mode("image"), image.target)
        assertEquals("a red fox", ask)
        assertEquals(SlashTarget.Panel(PanelAction.RoomMapper), SlashCommands.parse("/room")!!.first.target)
        assertEquals(SlashTarget.Toggle(ToolSwitch.Web), SlashCommands.parse("/web off")!!.first.target)
        assertNull(SlashCommands.parse("/imagery of foxes"))
        assertNull(SlashCommands.parse("/usr/bin is a folder"))
        assertNull(SlashCommands.parse("hello /web"))
        assertEquals(SlashTarget.Send, SlashCommands.parse("/goal finish it")!!.first.target)
    }

    @Test fun switchesAndSuggestions() {
        assertEquals(true, SlashCommands.switchValue("on", true))
        assertEquals(false, SlashCommands.switchValue("OFF", true))
        assertEquals(false, SlashCommands.switchValue("", true))
        assertEquals(listOf("image", "images"), SlashCommands.matching("ima").map { it.name })
        assertEquals(SlashCommands.all.size, SlashCommands.matching("").size)
    }
}
