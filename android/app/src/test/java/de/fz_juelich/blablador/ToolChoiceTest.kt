package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.ToolChoice
import org.junit.Assert.assertEquals
import org.junit.Test

class ToolChoiceTest {
    @Test fun plainQuestionGetsNoExtras() {
        assertEquals(ToolChoice.Extras(documents = false, schedule = false, skills = false), ToolChoice.extras(listOf("What is the capital of France?")))
    }

    @Test fun requestsTurnExtrasOn() {
        assertEquals(true, ToolChoice.extras(listOf("Make me a PowerPoint about JUPITER")).documents)
        assertEquals(true, ToolChoice.extras(listOf("Remind me to call Maria tomorrow")).schedule)
        assertEquals(true, ToolChoice.extras(listOf("Erinnere mich in 10 Minuten")).schedule)
        assertEquals(true, ToolChoice.extras(listOf("Save this as a skill")).skills)
    }

    @Test fun aFollowUpKeepsThem() {
        assertEquals(true, ToolChoice.extras(listOf("Write a report on Jülich", "Make it shorter")).documents)
        assertEquals(false, ToolChoice.extras(listOf("Write a report", "a", "b", "c")).documents)
    }
}
