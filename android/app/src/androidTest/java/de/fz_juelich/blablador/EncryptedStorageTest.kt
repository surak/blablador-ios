package de.fz_juelich.blablador

import androidx.security.crypto.EncryptedFile
import androidx.security.crypto.MasterKey
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import de.fz_juelich.blablador.data.EncryptedStorage
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** Runs on a device or emulator: the Android Keystore is not available to plain unit tests. */
@RunWith(AndroidJUnit4::class)
class EncryptedStorageTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var folder: File

    @Before fun setUp() { folder = File(context.filesDir, "storage-test").apply { deleteRecursively(); mkdirs() } }
    @After fun tearDown() { folder.deleteRecursively() }

    private val jpeg = ByteArray(300_000) { (it % 251).toByte() }.also { it[0] = 0xFF.toByte(); it[1] = 0xD8.toByte() }

    /** What versions before 3.17.3 did: seal the file as "<name>.tmp", then rename it. */
    private fun writeTheOldWay(file: File, data: ByteArray) {
        val key = MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build()
        val temp = File(file.parentFile, file.name + ".tmp")
        EncryptedFile.Builder(context, temp, key, EncryptedFile.FileEncryptionScheme.AES256_GCM_HKDF_4KB).build()
            .openFileOutput().use { it.write(data) }
        assertTrue(temp.renameTo(file))
    }

    @Test fun aSavedFileReadsBack() {
        val file = File(folder, "picture.jpg")
        EncryptedStorage.writeBytes(context, file, jpeg)
        assertFalse("stored encrypted", file.readBytes().contentEquals(jpeg))
        assertArrayEquals(jpeg, EncryptedStorage.readBytes(context, file, EncryptedStorage::isMedia))
        assertArrayEquals(jpeg, EncryptedStorage.decryptedCopy(context, file).readBytes())
    }

    @Test fun aFileSavedTheOldWayIsRescuedAndRewritten() {
        val file = File(folder, "old.jpg")
        writeTheOldWay(file, jpeg)
        assertArrayEquals(jpeg, EncryptedStorage.readBytes(context, file, EncryptedStorage::isMedia))
        // Rewritten under its own name: a second read takes the ordinary path.
        val key = MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build()
        val direct = EncryptedFile.Builder(context, file, key, EncryptedFile.FileEncryptionScheme.AES256_GCM_HKDF_4KB).build()
            .openFileInput().use { it.readBytes() }
        assertArrayEquals(jpeg, direct)
    }

    @Test fun chatsMovedAsideAsUnreadableComeBack() {
        val file = File(folder, "conversations.json")
        val json = """[{"id":"1","title":"Talking About Bananas","messages":[]}]"""
        writeTheOldWay(file, json.encodeToByteArray())
        assertTrue(file.renameTo(File(folder, "conversations.json.unreadable")))
        assertEquals(json, EncryptedStorage.read(context, file))
        assertFalse(File(folder, "conversations.json.unreadable").exists())
    }

    @Test fun chatsSurviveSaveAndRead() {
        val file = File(folder, "conversations.json")
        EncryptedStorage.write(context, file, """[{"id":"2"}]""")
        EncryptedStorage.write(context, file, """[{"id":"3"}]""")
        assertEquals("""[{"id":"3"}]""", EncryptedStorage.read(context, file))
    }
}
