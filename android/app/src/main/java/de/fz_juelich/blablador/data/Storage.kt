package de.fz_juelich.blablador.data

import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.security.crypto.EncryptedFile
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.serialization.builtins.ListSerializer
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID

/** Chat history as one encrypted JSON file in app storage. */
class ConversationStore(private val context: Context) {
    private val file = File(context.filesDir, "conversations.json")
    private val serializer = ListSerializer(Conversation.serializer())

    fun load(): List<Conversation> = runCatching {
        BlabladorApi.json.decodeFromString(serializer, EncryptedStorage.read(context, file)!!)
    }.getOrDefault(emptyList())

    fun save(conversations: List<Conversation>) =
        EncryptedStorage.write(context, file, BlabladorApi.json.encodeToString(serializer, stored(conversations)))
}

/** What is written to disk: disappearing chats are never part of it. */
fun stored(conversations: List<Conversation>): List<Conversation> = conversations.filter { !it.isEphemeral }

/**
 * App files encrypted with AES-GCM under a key in the Android Keystore: chats, memories, images, audio, videos,
 * voice samples, knowledge bases and saved decisions. Files saved unencrypted by versions before 3.0 are read
 * as they are and rewritten encrypted. Nothing is written in plain text.
 */
object EncryptedStorage {
    private var masterKey: MasterKey? = null

    private fun masterKey(context: Context): MasterKey? = masterKey ?: runCatching {
        MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build()
    }.getOrNull()?.also { masterKey = it }

    private fun encrypted(context: Context, file: File, key: MasterKey) =
        EncryptedFile.Builder(context, file, key, EncryptedFile.FileEncryptionScheme.AES256_GCM_HKDF_4KB).build()

    /** Reads a JSON file; one that can't be decrypted is moved aside (".unreadable") rather than overwritten. */
    @Synchronized
    fun read(context: Context, file: File): String? {
        rescueUnreadable(context, file)
        if (!file.exists()) return null
        readBytes(context, file, ::isJson)?.let { return it.decodeToString() }
        // Without a working Keystore older plain files are still read, just not converted.
        val plain = runCatching { file.readBytes() }.getOrNull()
        if (plain != null && isJson(plain)) return plain.decodeToString()
        if (masterKey(context) != null) file.renameTo(File(file.parentFile, file.name + ".unreadable"))
        return null
    }

    fun write(context: Context, file: File, text: String) = writeBytes(context, file, text.encodeToByteArray())

    /** Reads and decrypts any file; [isPlain] recognises unencrypted files from older versions, which are converted. */
    @Synchronized
    fun readBytes(context: Context, file: File, isPlain: (ByteArray) -> Boolean): ByteArray? {
        if (!file.isFile) return null
        val key = masterKey(context) ?: return null
        runCatching { return encrypted(context, file, key).openFileInput().use { it.readBytes() } }
            .onFailure { android.util.Log.w("EncryptedStorage", "can't decrypt ${file.name}: $it") }
        legacy(context, file, key)?.let { data -> writeBytes(context, file, data); return data }
        val plain = runCatching { file.readBytes() }.getOrNull()?.takeIf(isPlain) ?: return null
        writeBytes(context, file, plain)
        return plain
    }

    @Synchronized
    fun writeBytes(context: Context, file: File, data: ByteArray) {
        val key = masterKey(context) ?: return
        // EncryptedFile seals the file's name in with its contents, so the file is written under its own name, in a
        // folder of its own, and then moved into place. Written as "<name>.tmp" and renamed, as before 3.17.3, it could
        // not be opened again: every chat and picture was unreadable after it was saved.
        val temp = File(File(file.parentFile, ".pending").apply { mkdirs() }, file.name).apply { delete() }
        runCatching {
            encrypted(context, temp, key).openFileOutput().use { it.write(data) }
            check(temp.renameTo(file)) { "rename failed" }
        }.onFailure { android.util.Log.w("EncryptedStorage", "can't write ${file.name}: $it") }
    }

    /** A file sealed under "<name>.tmp" by versions before 3.17.3: opened under that name, from a copy. */
    private fun legacy(context: Context, file: File, key: MasterKey, name: String = file.name): ByteArray? {
        if (!file.isFile) return null
        val copy = File(File(context.cacheDir, "legacy").apply { mkdirs() }, "$name.tmp")
        return try {
            file.copyTo(copy, overwrite = true)
            runCatching { encrypted(context, copy, key).openFileInput().use { it.readBytes() } }
                .onFailure { android.util.Log.w("EncryptedStorage", "can't decrypt ${file.name} as ${copy.name}: $it") }.getOrNull()
        } catch (e: Exception) {
            null
        } finally {
            copy.delete()
        }
    }

    /** Chats moved aside as unreadable by versions before 3.17.3 were readable all along: put them back when they open. */
    private fun rescueUnreadable(context: Context, file: File) {
        val aside = File(file.parentFile, file.name + ".unreadable")
        if (!aside.exists() || file.exists()) return
        val key = masterKey(context) ?: return
        val data = legacy(context, aside, key, file.name) ?: return
        if (!isJson(data)) return
        writeBytes(context, file, data)
        if (file.exists()) aside.delete()
    }

    fun isJson(data: ByteArray): Boolean {
        if (data.isEmpty() || (data[0] != '['.code.toByte() && data[0] != '{'.code.toByte())) return false
        return runCatching { BlabladorApi.json.parseToJsonElement(data.decodeToString()) }.isSuccess
    }

    /** Recognises unencrypted JPEG, PNG, MP3, WAV and MP4 files. */
    fun isMedia(data: ByteArray): Boolean {
        if (data.size < 12) return false
        fun at(offset: Int, text: String) = text.indices.all { data[offset + it] == text[it].code.toByte() }
        return (data[0] == 0xFF.toByte() && data[1] == 0xD8.toByte()) || (data[0] == 0x89.toByte() && at(1, "PNG"))
            || at(0, "ID3") || (data[0] == 0xFF.toByte() && data[1].toInt() and 0xE0 == 0xE0)
            || at(0, "RIFF") || at(4, "ftyp")
    }

    /**
     * Players, image loading and sharing need a real file: a decrypted copy in the cache,
     * removed when the app starts and when the original is deleted.
     */
    fun decryptedCopy(context: Context, file: File): File {
        val copy = File(decryptedDirectory(context), file.name)
        if (!copy.exists()) readBytes(context, file, ::isMedia)?.let { data -> writePrivate(copy, data) }
        return copy
    }

    fun delete(context: Context, file: File) {
        file.delete()
        File(decryptedDirectory(context), file.name).delete()
    }

    /**
     * Writes a plain copy owner-only, so another app on a shared device cannot read it, and creates its folder
     * private. Returns the file for chaining.
     */
    fun writePrivate(file: File, data: ByteArray): File {
        file.parentFile?.let { folder ->
            folder.mkdirs()
            runCatching { java.nio.file.Files.setPosixFilePermissions(folder.toPath(), java.nio.file.attribute.PosixFilePermissions.fromString("rwx------")) }
        }
        file.outputStream().use { it.write(data) }
        runCatching { java.nio.file.Files.setPosixFilePermissions(file.toPath(), java.nio.file.attribute.PosixFilePermissions.fromString("rw-------")) }
        return file
    }

    /**
     * Removes every plain copy the app keeps for other apps to read: decrypted media, exports, camera pictures,
     * shares and voice samples in the cache. Called when the app starts and when it leaves the screen.
     */
    /** Deletes files in [directory] that no chat, job or base names any more: leftovers of a disappearing chat after the process was killed. */
    fun sweep(context: Context, directory: File, keep: Set<String>) {
        directory.listFiles()?.forEach { if (it.isFile && it.name !in keep) it.delete() }
    }

    fun removeDecryptedCopies(context: Context) {
        for (name in listOf("decrypted", "exports", "camera", "shared", "legacy")) File(context.cacheDir, name).deleteRecursively()
        context.cacheDir?.listFiles()?.filter { it.name.startsWith("talk-") || it.name == "voice-sample.wav" || it.name == "voice-download" }?.forEach { it.delete() }
    }

    private fun decryptedDirectory(context: Context): File = File(context.cacheDir, "decrypted").apply {
        mkdirs()
        runCatching { java.nio.file.Files.setPosixFilePermissions(toPath(), java.nio.file.attribute.PosixFilePermissions.fromString("rwx------")) }
    }

    /** Encrypts files saved unencrypted by versions before 3.0. */
    fun encryptOldFiles(context: Context) {
        for (folder in listOf("images", "audio", "videos", "voices")) {
            File(context.filesDir, folder).listFiles()?.forEach { file ->
                if (file.name.endsWith(".json")) read(context, file)
                else readBytes(context, file, ::isMedia)
            }
        }
        val knowledge = File(context.filesDir, "knowledge")
        read(context, File(knowledge, "bases.json"))
        knowledge.listFiles()?.filter { it.isDirectory }?.forEach { base ->
            val chunks = File(base, "chunks.json")
            val plain = runCatching { chunks.readBytes() }.getOrNull()
            if (plain != null && isJson(plain)) {
                File(base, "vectors.bin").takeIf { it.exists() }?.let { writeBytes(context, it, it.readBytes()) }
                writeBytes(context, chunks, plain)
            }
        }
    }
}

/** Chat images as files, so the conversation JSON stays small. */
class ImageStore(private val context: Context) {
    private val directory = File(context.filesDir, "images").apply { mkdirs() }

    /** A decrypted copy, for showing and sharing. */
    fun file(name: String) = EncryptedStorage.decryptedCopy(context, File(directory, name))

    fun save(data: ByteArray): String {
        val isPng = data.size > 4 && data[0] == 0x89.toByte() && data[1] == 0x50.toByte()
        val name = UUID.randomUUID().toString() + if (isPng) ".png" else ".jpg"
        EncryptedStorage.writeBytes(context, File(directory, name), data)
        return name
    }

    fun data(name: String): ByteArray? = EncryptedStorage.readBytes(context, File(directory, name), EncryptedStorage::isMedia)

    fun delete(names: List<String>) = names.forEach { EncryptedStorage.delete(context, File(directory, it)) }

    companion object {
        /** Downscales and re-encodes as JPEG, which keeps uploads to the API small. */
        fun jpeg(data: ByteArray, maxPixelSize: Int = 1536, quality: Int = 85): ByteArray? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(data, 0, data.size, bounds)
            if (bounds.outWidth <= 0) return null
            var sample = 1
            while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= maxPixelSize) sample *= 2
            val bitmap = BitmapFactory.decodeByteArray(data, 0, data.size, BitmapFactory.Options().apply { inSampleSize = sample })
                ?: return null
            return jpeg(bitmap, maxPixelSize, quality)
        }

        fun jpeg(bitmap: Bitmap, maxPixelSize: Int, quality: Int = 85): ByteArray {
            val longest = maxOf(bitmap.width, bitmap.height)
            val scaled = if (longest > maxPixelSize) {
                val factor = maxPixelSize.toFloat() / longest
                Bitmap.createScaledBitmap(bitmap, (bitmap.width * factor).toInt(), (bitmap.height * factor).toInt(), true)
            } else bitmap
            return ByteArrayOutputStream().also { scaled.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray()
        }
    }
}

/** Settings in shared preferences; the API key in encrypted preferences backed by the Android Keystore. */
class Settings(context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val secure: SharedPreferences? = runCatching {
        EncryptedSharedPreferences.create(
            context, "secure",
            MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
        )
    }.getOrNull()
    /** Without a working Keystore the key is kept for this session only, never written in plain text. */
    private var memoryKey = ""

    init { context.deleteSharedPreferences("secure-fallback") }

    var apiKey: String
        get() = secure?.getString("apiKey", "")?.orEmpty() ?: memoryKey
        set(value) { secure?.edit()?.putString("apiKey", value)?.apply() ?: run { memoryKey = value } }

    var selectedModel: String
        get() = prefs.getString("selectedModel", BlabladorApi.DEFAULT_MODEL)!!
        set(value) = prefs.edit().putString("selectedModel", value).apply()

    /** The thinking effort chosen for a model, by name (ReasoningEffort). */
    fun effort(model: String): String? = prefs.getString("reasoningEffort.$model", null)
    fun setEffort(model: String, level: String) = prefs.edit().putString("reasoningEffort.$model", level).apply()

    /** Which effort candidate the server accepted last time for a model and level. */
    fun effortWorked(model: String, level: String): Int? =
        prefs.getInt("reasoningEffortWorked.$model|$level", -1).takeIf { it >= 0 }
    fun setEffortWorked(model: String, level: String, index: Int) = prefs.edit().putInt("reasoningEffortWorked.$model|$level", index).apply()

    var videoSeconds: Int
        get() = prefs.getInt("videoSeconds", 4)
        set(value) = prefs.edit().putInt("videoSeconds", value).apply()

    var videoAspect: String
        get() = prefs.getString("videoAspect", "16:9")!!
        set(value) = prefs.edit().putString("videoAspect", value).apply()

    var imageModel: String
        get() = prefs.getString("imageModel", BlabladorApi.DEFAULT_IMAGE_MODEL)!!
        set(value) = prefs.edit().putString("imageModel", value).apply()

    var userName: String
        get() = prefs.getString("userName", "").orEmpty()
        set(value) = prefs.edit().putString("userName", value).apply()

    /** Custom instructions, in the encrypted preferences (plain preferences before 3.0). */
    var systemPrompt: String
        get() {
            prefs.getString("systemPrompt", null)?.let { old ->
                if (secure != null) { systemPrompt = old; prefs.edit().remove("systemPrompt").apply() }
                return old
            }
            return secure?.getString("systemPrompt", "").orEmpty()
        }
        set(value) { secure?.edit()?.putString("systemPrompt", value)?.apply() }

    var endpoint: String
        get() = prefs.getString("apiEndpoint", null) ?: BlabladorApi.DEFAULT_ENDPOINT
        set(value) = prefs.edit().putString("apiEndpoint", value).apply()

    var responseTimeoutMinutes: Int
        get() = prefs.getInt("responseTimeoutMinutes", 10)
        set(value) = prefs.edit().putInt("responseTimeoutMinutes", value).apply()

    /** Lets the model run Python on the device (Pyodide) for calculations and plots. */
    var pythonEnabled: Boolean
        get() = prefs.getBoolean("pythonEnabled", true)
        set(value) = prefs.edit().putBoolean("pythonEnabled", value).apply()

    var webSearchEnabled: Boolean
        get() = prefs.getBoolean("webSearchEnabled", true)
        set(value) = prefs.edit().putBoolean("webSearchEnabled", value).apply()

    var imageToolsEnabled: Boolean
        get() = prefs.getBoolean("imageToolsEnabled", true)
        set(value) = prefs.edit().putBoolean("imageToolsEnabled", value).apply()

    /** Calendar, contacts and location tools. */
    var deviceToolsEnabled: Boolean
        get() = prefs.getBoolean("deviceToolsEnabled", false)
        set(value) = prefs.edit().putBoolean("deviceToolsEnabled", value).apply()

    /** After a task of several steps, draft a skill from it for the user to save. */
    var selfCheck: Boolean
        get() = prefs.getBoolean("selfCheck", true)
        set(value) = prefs.edit().putBoolean("selfCheck", value).apply()

    /** Tool rounds for one reply that works on a goal (GoalTools.DEFAULT_ROUNDS). */
    var goalRounds: Int
        get() = prefs.getInt("goalRounds", GoalTools.DEFAULT_ROUNDS).coerceAtLeast(1)
        set(value) = prefs.edit().putInt("goalRounds", value.coerceAtLeast(1)).apply()

    var skillsDraftAutomatically: Boolean
        get() = prefs.getBoolean("skillsDraftAutomatically", true)
        set(value) = prefs.edit().putBoolean("skillsDraftAutomatically", value).apply()

    /** "device" (ML Kit) or "blablador" (LightOnOCR). */
    var ocrEngine: String
        get() = prefs.getString("ocrEngine", "device")!!
        set(value) = prefs.edit().putString("ocrEngine", value).apply()
}
