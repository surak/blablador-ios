package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.Sampling
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The same cases as Rust `recommended_sampling_by_family` in shared/src/lib.rs. */
class SamplingTest {
    @Test fun recommendedPerFamily() {
        assertEquals(Sampling.Settings(0.6, 0.95), Sampling.forModel("Qwen/Qwen3-32B", true))
        assertEquals(Sampling.Settings(0.7, 0.8), Sampling.forModel("qwen3-coder", false))
        assertEquals(Sampling.Settings(1.0, 0.95), Sampling.forModel("Qwen4-35B-A3B", true))
        assertEquals(Sampling.Settings(0.7, 0.8), Sampling.forModel("Qwen4-35B-A3B", false))
        assertNull("a later Qwen3.x is not the Qwen3 card", Sampling.forModel("qwen3.8-flash-next", true))
        assertEquals(Sampling.Settings(1.0, 0.95), Sampling.forModel("deepseek-v4.1-flash-at-hzdr", true))
        assertEquals(Sampling.Settings(1.0, 0.95), Sampling.forModel("alias-deepseek-v41-flash-booster", true))
        assertEquals(Sampling.Settings(1.0, 1.0), Sampling.forModel("openai/gpt-oss-120b", true))
        assertEquals(Sampling.Settings(0.6), Sampling.forModel("Kimi-K2-Instruct", true))
        assertNull(Sampling.forModel("alias-kimi-k31-pro", true))
        assertNull(Sampling.forModel("alias-glm-5.3-flash", true))
        assertNull(Sampling.forModel("MiniMax-M2", true))
        assertNull(Sampling.forModel("alias-fast", true))
        assertNull("not a chat model", Sampling.forModel("alias-qwen3-4b-embeddings", true))
    }

    @Test fun fieldsOmitWhatIsUnset() {
        assertEquals("""{"temperature":0.6}""", Sampling.Settings(0.6).fields.toString())
        assertEquals("""{"temperature":0.6,"top_p":0.95}""", Sampling.Settings(0.6, 0.95).fields.toString())
    }
}
