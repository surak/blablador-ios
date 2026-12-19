package de.fz_juelich.blablador

import de.fz_juelich.blablador.data.Sampling
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SamplingTest {
    @Test fun recommendedPerFamily() {
        assertEquals(Sampling.Settings(1.0, 1.0), Sampling.forModel("alias-gpt-oss-120b"))
        assertEquals(Sampling.Settings(0.6, 0.95, 20), Sampling.forModel("Qwen3-32B"))
        assertEquals(Sampling.Settings(0.7, 0.8, 20), Sampling.forModel("Qwen3-Coder-30B-A3B-Instruct"))
        assertEquals(Sampling.Settings(0.6, 0.95), Sampling.forModel("deepseek-v4.1-flash-at-hzdr"))
        assertEquals(Sampling.Settings(1.0, 0.95), Sampling.forModel("GLM-4.6"))
        assertNull(Sampling.forModel("some-unknown-model"))
    }

    @Test fun fieldsOmitWhatIsUnset() {
        assertEquals("""{"temperature":0.6}""", Sampling.Settings(0.6).fields.toString())
        assertEquals("""{"temperature":0.6,"top_p":0.95,"top_k":20}""", Sampling.Settings(0.6, 0.95, 20).fields.toString())
    }
}
