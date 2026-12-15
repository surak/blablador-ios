package de.fz_juelich.blablador.ui

import de.fz_juelich.blablador.data.Updates
import androidx.compose.ui.text.style.TextAlign
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.layout.size
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import de.fz_juelich.blablador.ChatViewModel
import de.fz_juelich.blablador.data.BlabladorApi

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(vm: ChatViewModel, onOpenKnowledge: () -> Unit, onOpenVoices: () -> Unit, onOpenDecision: () -> Unit, onOpenMemory: () -> Unit, onOpenSkills: () -> Unit, onOpenMcp: () -> Unit,
                   onOpenTasks: () -> Unit, onOpenPermissions: () -> Unit, onOpenTelegram: () -> Unit = {}, onWhatsNew: () -> Unit = {}, onClose: () -> Unit) {
    var key by remember { mutableStateOf(vm.apiKey) }
    var endpoint by remember { mutableStateOf(vm.endpoint) }
    var confirmDelete by remember { mutableStateOf(false) }
    var confirmForgetAll by remember { mutableStateOf(false) }
    val context = LocalContext.current
    fun close() { vm.updateConnection(key, endpoint); onClose() }
    BackHandler(onBack = ::close)

    Scaffold(topBar = {
        TopAppBar(
            title = { Text("Settings") },
            navigationIcon = { IconButton(onClick = ::close) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Done") } },
        )
    }) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Section("Blablador API", footer = listOfNotNull(
                vm.modelsError ?: if (vm.models.isNotEmpty()) "Connected – ${vm.chatModels.size} chat models available." else null,
                "The endpoint is Blablador unless you change it. Get a Blablador API key opens your browser: sign in with your institution (JSC Login), approve the request showing the same code, and the key is saved here by itself. You can also paste a key.",
            ).joinToString("\n\n")) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(endpoint, { endpoint = it }, Modifier.weight(1f), label = { Text("Endpoint") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri))
                    if (endpoint != BlabladorApi.DEFAULT_ENDPOINT) TextButton(onClick = {
                        endpoint = BlabladorApi.DEFAULT_ENDPOINT
                        vm.updateConnection(key, endpoint)
                    }) { Text("Blablador") }
                }
                OutlinedTextField(key, { key = it }, Modifier.fillMaxWidth(), label = { Text("API key") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password))
                // A key that arrives by the hand-off shows as set.
                LaunchedEffect(vm.apiKey) { key = vm.apiKey }
                val openUrl = { url: String -> context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                if (endpoint.trim() != BlabladorApi.DEFAULT_ENDPOINT) {
                    TextButton(onClick = { openUrl(BlabladorApi.newKeyUrl()) }) { Text("Get a Blablador API key") }
                } else when (val state = vm.keyRequest) {
                    de.fz_juelich.blablador.data.KeyHandoff.State.Idle ->
                        TextButton(onClick = { vm.requestKey(openUrl) }) { Text("Get a Blablador API key") }
                    de.fz_juelich.blablador.data.KeyHandoff.State.Starting -> Row(verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Text("  Asking the token generator…")
                    }
                    is de.fz_juelich.blablador.data.KeyHandoff.State.Waiting -> Column {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            Text("  Approve the request in your browser. Code: ")
                        }
                        Text(state.code, style = MaterialTheme.typography.headlineSmall, fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace)
                        Row {
                            TextButton(onClick = { openUrl(state.url) }) { Text("Open the page again") }
                            TextButton(onClick = { vm.cancelKeyRequest() }) { Text("Cancel") }
                        }
                    }
                    is de.fz_juelich.blablador.data.KeyHandoff.State.Ended -> Column {
                        Text(state.message)
                        TextButton(onClick = { vm.requestKey(openUrl) }) { Text("Try again") }
                    }
                    de.fz_juelich.blablador.data.KeyHandoff.State.Saved -> Text("Key saved", color = MaterialTheme.colorScheme.primary)
                }
                TextButton(onClick = { vm.updateConnection(key, endpoint) }) { Text("Connect") }
            }

            Section("Model") {
                vm.chatModels.forEach { model ->
                    Choice(model.displayName, model.id == vm.selectedModel) { vm.selectModel(model.id) }
                }
                if (vm.chatModels.isEmpty()) Text(vm.selectedModelName)
                TextButton(onClick = { vm.selectModel(BlabladorApi.DEFAULT_MODEL) }) { Text("Reset to ${BlabladorApi.DEFAULT_MODEL}") }
            }
            val levels = de.fz_juelich.blablador.data.ReasoningEffort.levels(vm.selectedModel)
            if (levels.isNotEmpty()) {
                Section("Thinking effort", footer = "How long ${vm.selectedModelName} thinks before answering. More effort can give better answers to hard questions but takes longer.") {
                    val current = vm.effort(vm.selectedModel)
                    levels.forEach { level -> Choice(level.label, level == current) { vm.setEffort(level, vm.selectedModel) } }
                }
            }

            Section("Wait for a reply", footer = "How long to wait for a model that is slow to start or pauses while thinking, before giving up.") {
                BlabladorApi.RESPONSE_TIMEOUT_CHOICES.forEach { minutes ->
                    Choice(BlabladorApi.timeoutLabel(minutes), minutes == vm.responseTimeoutMinutes) { vm.setResponseTimeout(minutes) }
                }
            }

            Section("Images", footer = "Used for new images. Editing photos always uses Qwen-Image 2.1, the model that supports editing.") {
                BlabladorApi.IMAGE_MODELS.forEach { (id, name) -> Choice(name, id == vm.imageModel) { vm.selectImageModel(id) } }
                Toggle("Let the assistant create images", vm.imageToolsEnabled, vm::setImageTools)
            }

            Section("Documents", footer = "Reads scanned PDF pages and text from photos. On device is private and works offline; Blablador's LightOnOCR keeps tables and layout better. If Blablador fails, the app reads on device.") {
                Choice("On device (ML Kit)", vm.ocrEngine == "device") { vm.chooseOcrEngine("device") }
                Choice("Blablador (LightOnOCR)", vm.ocrEngine == "blablador") { vm.chooseOcrEngine("blablador") }
            }

            VoiceSettingsSection(vm, onManageVoices = onOpenVoices)

            Section("Knowledge and decisions", footer = "Knowledge bases let chats answer from your documents. Decide asks Blablador's Clef model typed questions and shows probabilities.") {
                Link("Knowledge bases", "${vm.knowledge.bases.size}", onOpenKnowledge)
                Link("Decide (Clef)", "", onOpenDecision)
            }

            Section("Memory and skills", footer = "Facts about you the assistant remembers across chats, instructions for tasks you repeat, prompts that run at set times, and what the assistant may do without asking.") {
                Link("Memory", if (vm.memory.enabled) "${vm.memory.memories.size}" else "Off", onOpenMemory)
                Link("Skills", "${vm.skills.skills.size}", onOpenSkills)
                Link("Connected tools (MCP)", "${vm.mcp.servers.size}", onOpenMcp)
                Link("Scheduled tasks", "${vm.tasks.tasks.size}", onOpenTasks)
                Link("Permissions", "", onOpenPermissions)
            }

            Section("Telegram", footer = "Chat with Blablador in Telegram, answered from your computer.") {
                Link("Telegram", TelegramBot.saved(context).let { if (it.isEmpty()) "" else "@$it" }, onOpenTelegram)
            }

            Section("Web search", footer = "Lets the model search the web via search.blablador.fz-juelich.de when it needs current information.") {
                Toggle("Web search", vm.webSearchEnabled, vm::setWebSearch)
                Toggle("Calendar, reminders, contacts and location", vm.deviceToolsEnabled, vm::turnDeviceTools)
            }

            Section("Python", footer = "Lets the model run Python on this device for calculations, data analysis and plots, with numpy, pandas and matplotlib. The code runs in a sandbox without access to your files; the first run downloads about 20 MB.") {
                Toggle("Run Python code", vm.pythonEnabled, vm::setPython)
            }

            Section("Tasks", footer = "After a task with a plan, a goal or several tools, Blablador looks over its answer once more and fixes what's wrong before showing it. Type /goal and what you want to have it keep working until it's done. Goal rounds: how many steps one reply on a goal may take before it has to answer with what it has.") {
                Toggle("Check results before finishing", vm.checksResults, vm::checkResults)
                de.fz_juelich.blablador.data.GoalTools.ROUND_CHOICES.forEach { rounds ->
                    Choice("$rounds tool rounds", rounds == vm.goalRounds) { vm.chooseGoalRounds(rounds) }
                }
            }

            Section("Custom instructions", footer = "Sent as a system prompt with every chat.") {
                // The hint sat inside the box, where grey text reads as something already typed, and only the text
                // line took a tap. Above the box, and the box itself focuses on any tap.
                val focus = remember { FocusRequester() }
                Text("e.g. Answer concisely.", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.fillMaxWidth().clickable { focus.requestFocus() })
                // clickable on the field itself would swallow the tap and lose the cursor position, so the field
                // keeps its own handling and the hint focuses it.
                OutlinedTextField(vm.systemPrompt, vm::updateSystemPrompt,
                    Modifier.fillMaxWidth().focusRequester(focus),
                    placeholder = null, minLines = 3, maxLines = 8)
            }

            TextButton(onClick = { confirmDelete = true }) { Text("Delete all chats", color = MaterialTheme.colorScheme.error) }
            TextButton(onClick = { confirmForgetAll = true }) { Text("Forget everything", color = MaterialTheme.colorScheme.error) }
            Text("Delete all chats removes every chat and what went with them — photos, documents, audio, videos — " +
                "and forgets the history, so earlier chats can't be searched any more. Memory is kept. " +
                "Forget everything does that and also forgets every memory, so the assistant starts over knowing nothing about you. Knowledge bases, skills, scheduled tasks, MCP servers, custom instructions and settings are kept.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

            val context = LocalContext.current
            Section("About") {
                Link("What's new", "", onWhatsNew)
                Link("Send feedback", "") {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(Updates.feedbackUrl(context))))
                }
            }
            Text("Blablador ${Updates.currentVersion(context)}", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp),
                textAlign = TextAlign.Center)
        }
    }

    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        title = { Text("Delete all chats?") },
        text = { Text("Every chat is deleted and the history is forgotten, so earlier chats can't be searched any more. Memory is kept. This can't be undone.") },
        confirmButton = { TextButton(onClick = { vm.deleteAll(); confirmDelete = false }) { Text("Delete all", color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
    )

    if (confirmForgetAll) AlertDialog(
        onDismissRequest = { confirmForgetAll = false },
        title = { Text("Forget everything?") },
        text = { Text("Every chat is deleted and every memory is forgotten — what Blablador learned about you, the memories you added and what it remembers of your chats. This can't be undone.") },
        confirmButton = { TextButton(onClick = { vm.forgetEverything(); confirmForgetAll = false }) { Text("Forget everything", color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { confirmForgetAll = false }) { Text("Cancel") } },
    )
}

@Composable
internal fun Section(title: String, footer: String? = null, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        Card(Modifier.fillMaxWidth()) { Column(Modifier.padding(12.dp)) { content() } }
        footer?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}

@Composable
internal fun Choice(label: String, selected: Boolean, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected, onClick)
        Text(label)
    }
}

@Composable
internal fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Switch(checked, onChange)
    }
}

@Composable
private fun Link(label: String, value: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Text("$value ›", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
