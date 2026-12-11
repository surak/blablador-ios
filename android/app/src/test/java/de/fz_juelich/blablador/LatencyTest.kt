package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.Congestion
import de.fz_juelich.blablador.data.CongestionMath
import de.fz_juelich.blablador.data.CongestionTracker
import de.fz_juelich.blablador.data.Latency
import de.fz_juelich.blablador.data.TraceRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LatencyTest {
    @Test fun firstTokenAndThroughputFromOneRequest() {
        val r = Latency.request(sentAt = 1_000, firstAt = 1_800, endedAt = 3_800, usageTokens = 104, characters = 999)
        assertEquals(0.8, r.firstTokenSeconds!!, 1e-9)
        assertEquals(2.0, r.streamSeconds, 1e-9)
        assertEquals(104, r.outputTokens)
        assertEquals(52.0, r.tokensPerSecond!!, 1e-9)
    }

    @Test fun estimatesTokensWithoutUsage() {
        val r = Latency.request(0, 500, 1_500, null, 400)
        assertEquals(100, r.outputTokens)
        assert(r.estimated)
    }

    @Test fun turnSumsRequestsAndTakesTheFirstFirstToken() {
        val requests = listOf(TraceRequest(0.8, 2.0, 100), TraceRequest(3.0, 3.0, 50))
        assertEquals(0.8, Latency.firstToken(requests)!!, 1e-9)
        assertEquals(30.0, Latency.throughput(requests)!!, 1e-9)
    }

    @Test fun nothingStreamedIsUnmeasurable() {
        val r = Latency.request(0, null, 5_000, null, 0)
        assertNull(r.firstTokenSeconds)
        assertNull(Latency.throughput(listOf(r)))
    }

    @Test fun congestionNeedsThreeSamples() {
        assertNull(CongestionMath.classify(listOf(0.5, 0.6)))
        assertNull(CongestionMath.describe(listOf(0.5, 0.6)))
    }

    @Test fun congestionClassification() {
        val base = listOf(0.5, 0.6, 0.7, 0.6, 0.6)
        assertEquals(Congestion.normal, CongestionMath.classify(base + 0.85))
        assertEquals(Congestion.slow, CongestionMath.classify(base + 1.5))
        assertEquals(Congestion.congested, CongestionMath.classify(base + 4.1))
        assertEquals("usually 0.6 s, now 4.1 s to first word", CongestionMath.describe(base + 4.1))
    }

    @Test fun trackerKeepsTwentySamples() {
        val tracker = CongestionTracker(null)
        repeat(25) { tracker.record("m", it.toDouble()) }
        assertEquals(20, tracker.samples("m").size)
        assertEquals(5.0, tracker.samples("m").first(), 1e-9)
    }
}
