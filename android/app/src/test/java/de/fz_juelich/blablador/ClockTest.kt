package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.Clock
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ClockTest {
    @Test fun readsTimes() {
        assertEquals(7 to 30, Clock.time("07:30"))
        assertEquals(19 to 0, Clock.time("7pm"))
        assertEquals(0 to 15, Clock.time("12:15 am"))
        assertEquals(6 to 45, Clock.time("6h45"))
        assertNull(Clock.time("25:00"))
        assertNull(Clock.time("tomorrow"))
    }
}
