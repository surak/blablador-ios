package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Sampling a model's makers recommend, sent when a request sets none. The same table as Rust
 * `blablador_models::recommended_sampling` in shared/src/lib.rs; keep them equal. [forModel]'s `thinking` is false only
 * when the effort is `off`, which some families sample differently. Null for a family whose makers publish no
 * recommendation (or only benchmark settings), such as GLM and MiniMax, and for aliases that don't name the family:
 * the server's defaults decide. Sources, from each model card:
 * - Qwen3: huggingface.co/Qwen/Qwen3-32B "Best Practices": thinking 0.6/0.95, non-thinking 0.7/0.8.
 * - Qwen4: huggingface.co/Qwen/Qwen4-35B-A3B: thinking 1.0/0.95, non-thinking 0.7/0.8.
 * - DeepSeek V4 and V4.1: huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash and DeepSeek-V4-Flash-0731: temperature 1.0,
 *   top_p 0.95 for agentic use.
 * - gpt-oss: github.com/openai/gpt-oss "Recommended Sampling Parameters": 1.0/1.0.
 * - Kimi K2: huggingface.co/moonshotai/Kimi-K2-Instruct: temperature 0.6, no top_p.
 */
object Sampling {
    data class Settings(val temperature: Double, val topP: Double? = null) {
        val fields: JsonObject get() = JsonObject(buildMap {
            put("temperature", JsonPrimitive(temperature))
            topP?.let { put("top_p", JsonPrimitive(it)) }
        })
    }

    fun forModel(model: String, thinking: Boolean = true): Settings? {
        val id = model.lowercase()
        // "qwen3" alone, not "qwen3.6" or "qwen35": a later generation the Qwen3 card does not cover.
        fun family(name: String) = Regex(Regex.escape(name) + "(?![.0-9])").containsMatchIn(id)
        if (!RemoteModel(model).isChatCapable) return null
        return when {
            family("qwen4") -> if (thinking) Settings(1.0, 0.95) else Settings(0.7, 0.8)
            family("qwen3") -> if (thinking) Settings(0.6, 0.95) else Settings(0.7, 0.8)
            "deepseek-v4" in id || "deepseek-v41" in id -> Settings(1.0, 0.95)
            "gpt-oss" in id -> Settings(1.0, 1.0)
            "kimi-k2" in id -> Settings(0.6)
            else -> null
        }
    }
}
