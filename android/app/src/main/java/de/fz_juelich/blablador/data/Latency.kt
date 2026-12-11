package de.fz_juelich.blablador.data

import android.content.SharedPreferences
import kotlinx.serialization.Serializable

/** One model request of a reply: how long until its first word, how long it streamed, how many tokens it wrote. */
@Serializable
data class TraceRequest(
    /** From sending the request to the first content or reasoning delta; null when nothing came. */
    val firstTokenSeconds: Double? = null,
    /** Streaming time after the first token. */
    val streamSeconds: Double = 0.0,
    /** Output tokens: the server's count when it gave one, else characters / 4. */
    val outputTokens: Int = 0,
    val estimated: Boolean = false,
) {
    val tokensPerSecond: Double? get() = Latency.throughput(listOf(this))
}

object Latency {
    fun request(sentAt: Long, firstAt: Long?, endedAt: Long, usageTokens: Int?, characters: Int): TraceRequest {
        val tokens = usageTokens?.takeIf { it > 0 }
        return TraceRequest(
            firstTokenSeconds = firstAt?.let { (it - sentAt) / 1000.0 },
            streamSeconds = firstAt?.let { maxOf(0L, endedAt - it) / 1000.0 } ?: 0.0,
            outputTokens = tokens ?: (characters / 4),
            estimated = tokens == null,
        )
    }

    /** Output tokens ÷ streaming time after the first token, over the requests that streamed; null when unmeasurable. */
    fun throughput(requests: List<TraceRequest>): Double? {
        val streamed = requests.filter { it.firstTokenSeconds != null && it.outputTokens > 0 }
        val seconds = streamed.sumOf { it.streamSeconds }
        if (seconds < 0.05) return null
        return streamed.sumOf { it.outputTokens } / seconds
    }

    /** The first model request of the turn decides the time to first word. */
    fun firstToken(requests: List<TraceRequest>): Double? = requests.firstOrNull()?.firstTokenSeconds

    fun seconds(value: Double): String = if (value < 10) "%.1f s".format(value) else "${Math.round(value)} s"
    fun rate(value: Double): String = if (value < 10) "%.1f tok/s".format(value) else "${Math.round(value)} tok/s"
}

/** How busy a model looks: its latest time to first word against its usual one. */
enum class Congestion { normal, slow, congested }

object CongestionMath {
    const val KEEP = 20
    const val MIN_SAMPLES = 3

    fun median(values: List<Double>): Double {
        val sorted = values.sorted()
        val n = sorted.size
        return if (n % 2 == 1) sorted[n / 2] else (sorted[n / 2 - 1] + sorted[n / 2]) / 2
    }

    /** Green up to 1.5× the median, amber up to 3×, red above; null with fewer than three samples. */
    fun classify(samples: List<Double>): Congestion? {
        if (samples.size < MIN_SAMPLES) return null
        val usual = median(samples)
        val now = samples.last()
        return when {
            now <= usual * 1.5 -> Congestion.normal
            now <= usual * 3 -> Congestion.slow
            else -> Congestion.congested
        }
    }

    fun describe(samples: List<Double>): String? =
        if (samples.size < MIN_SAMPLES) null
        else "usually ${Latency.seconds(median(samples))}, now ${Latency.seconds(samples.last())} to first word"
}

/** The last [CongestionMath.KEEP] first-token times per model, kept in shared preferences. */
class CongestionTracker(private val prefs: SharedPreferences?) {
    private val samples = mutableMapOf<String, List<Double>>()

    fun samples(model: String): List<Double> = samples.getOrPut(model) {
        prefs?.getString(model, null)?.split(',')?.mapNotNull { it.toDoubleOrNull() } ?: emptyList()
    }

    fun record(model: String, seconds: Double) {
        val list = (samples(model) + seconds).takeLast(CongestionMath.KEEP)
        samples[model] = list
        prefs?.edit()?.putString(model, list.joinToString(","))?.apply()
    }

    fun level(model: String) = CongestionMath.classify(samples(model))
    fun description(model: String) = CongestionMath.describe(samples(model))
}
