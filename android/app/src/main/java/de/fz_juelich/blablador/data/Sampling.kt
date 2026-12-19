package de.fz_juelich.blablador.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Sampling the model makers recommend, by family, sent when a request sets none. Server defaults are often
 * greedy or generic, which makes open models repeat themselves in long tool runs. Keep the table the same on
 * every platform.
 */
object Sampling {
    data class Settings(val temperature: Double, val topP: Double? = null, val topK: Int? = null) {
        val fields: JsonObject get() = JsonObject(buildMap {
            put("temperature", JsonPrimitive(temperature))
            topP?.let { put("top_p", JsonPrimitive(it)) }
            topK?.let { put("top_k", JsonPrimitive(it)) }
        })
    }

    fun forModel(model: String): Settings? {
        val id = model.lowercase()
        return when {
            "gpt-oss" in id -> Settings(1.0, 1.0)
            "qwen3" in id && listOf("instruct", "coder").any { it in id } -> Settings(0.7, 0.8, 20)
            "qwen3" in id -> Settings(0.6, 0.95, 20)
            "deepseek" in id -> Settings(0.6, 0.95)
            "glm" in id -> Settings(1.0, 0.95)
            "kimi" in id -> Settings(0.6)
            "minimax" in id -> Settings(1.0, 0.95, 40)
            else -> null
        }
    }
}
