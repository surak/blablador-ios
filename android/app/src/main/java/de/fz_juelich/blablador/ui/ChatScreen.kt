package de.fz_juelich.blablador.ui

import androidx.compose.material.icons.outlined.ViewInAr
import androidx.compose.material.icons.outlined.Science
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material.icons.outlined.ContentPaste
import android.content.Intent
import android.net.Uri
import android.speech.RecognizerIntent
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.ArrowDownward
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.Chat
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.OpenInNew
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.runtime.key
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import de.fz_juelich.blablador.data.ReasoningEffort
import androidx.compose.material.icons.filled.Brush
import androidx.compose.material.icons.filled.Movie
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.automirrored.outlined.LibraryBooks
import androidx.compose.material.icons.outlined.Balance
import androidx.compose.material.icons.outlined.GraphicEq
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Brush
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.DocumentScanner
import androidx.compose.material.icons.outlined.EditNote
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.ManageSearch
import androidx.compose.material.icons.outlined.Psychology
import androidx.compose.material.icons.outlined.TableChart
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.ShowChart
import androidx.compose.material.icons.outlined.RecordVoiceOver
import androidx.compose.material.icons.outlined.Newspaper
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.Functions
import androidx.compose.material.icons.outlined.FindInPage
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.PictureAsPdf
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import coil.compose.AsyncImage
import de.fz_juelich.blablador.ChatViewModel
import de.fz_juelich.blablador.data.DataFiles
import de.fz_juelich.blablador.data.Aside
import de.fz_juelich.blablador.data.AsideTools
import de.fz_juelich.blablador.data.Incoming
import de.fz_juelich.blablador.data.BlabladorApi
import de.fz_juelich.blablador.data.Conversation
import de.fz_juelich.blablador.data.DocumentAttachment
import de.fz_juelich.blablador.data.ImageStore
import de.fz_juelich.blablador.data.Updates
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Calendar
import java.util.Locale

/** Full-screen pages on top of the chat. */
private sealed interface Page {
    data object Settings : Page
    data class Knowledge(val baseId: String? = null) : Page
    data object Decision : Page
    data object RoomMapper : Page
    data object Proteins : Page
    data object Voices : Page
    data object AddVoice : Page
    data object Memory : Page
    data object Skills : Page
    data object Mcp : Page
    data object Tasks : Page
    data object Permissions : Page
    data object Telegram : Page
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(vm: ChatViewModel) {
    val drawer = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    val pages = remember { mutableStateListOf<Page>().apply { if (vm.apiKey.isEmpty()) add(Page.Settings) } }
    // Settings opened by itself because there was no key: a key from the hand-off closes the whole setup.
    val settingsForMissingKey = remember { vm.apiKey.isEmpty() }
    LaunchedEffect(vm.keyArrivals) {
        if (vm.keyArrivals > 0 && !de.fz_juelich.blablador.data.KeyHandoff.settingsStaysOpen(settingsForMissingKey)) pages.remove(Page.Settings)
    }
    fun open(page: Page) { pages.add(page) }
    fun close() { pages.removeLastOrNull() }

    // Composer state lives here so images in the chat can start an edit.
    var draft by remember { mutableStateOf("") }
    val attachments = remember { mutableStateListOf<ByteArray>() }
    val documents = remember { mutableStateListOf<DocumentAttachment>() }
    var imageMode by remember { mutableStateOf(false) }
    var speechMode by remember { mutableStateOf(false) }
    var videoMode by remember { mutableStateOf(false) }
    val mentions = remember { mutableStateListOf<de.fz_juelich.blablador.data.Mention>() }
    val focus = remember { FocusRequester() }

    // Device tools ask for Android permissions when they first run; tasks and background replies notify.
    val permissionLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { results ->
        vm.answerPermissions(results.isNotEmpty() && results.values.all { it })
    }
    LaunchedEffect(vm.permissionRequest) { vm.permissionRequest?.let { permissionLauncher.launch(it.toTypedArray()) } }
    val notificationLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { vm.wantsNotifications = false }
    LaunchedEffect(vm.wantsNotifications) {
        if (vm.wantsNotifications) {
            if (android.os.Build.VERSION.SDK_INT >= 33) notificationLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS)
            else vm.wantsNotifications = false
        }
    }

    val speaker = rememberSpeaker()

    // A greeting name the first lookup could not fetch (started offline) is tried again when the app comes back.
    val lifecycle = LocalLifecycleOwner.current
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    DisposableEffect(lifecycle) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                vm.refreshName()
                // Ready to type: the composer has the focus and the keyboard is up as soon as the app opens or comes
                // back. A request made before the field is laid out throws or is dropped, so it is made again for
                // a moment.
                scope.launch {
                    for (attempt in 0 until 10) {
                        if (runCatching { focus.requestFocus() }.isSuccess) {
                            keyboard?.show()
                            break
                        }
                        kotlinx.coroutines.delay(150)
                    }
                }
            }
        }
        lifecycle.lifecycle.addObserver(observer)
        onDispose { lifecycle.lifecycle.removeObserver(observer) }
    }

    // Shares, files opened with Blablador, blablador:// links and shortcuts: one new chat each, never sent by
    // itself (except blablador://ask, which is a question to send).
    var addingMemory by remember { mutableStateOf(false) }

    // What's new: once after an update, over the chat.
    val appContext = LocalContext.current
    var whatsNew by remember { mutableStateOf<Pair<String, List<de.fz_juelich.blablador.data.WhatsNewItem>>?>(null) }
    var panelRequests by remember { mutableIntStateOf(0) }
    /** A + panel action started from an empty-chat example. */
    var actionRequest by remember { mutableStateOf<PanelAction?>(null) }
    LaunchedEffect(Unit) {
        kotlinx.coroutines.delay(600)
        whatsNew = de.fz_juelich.blablador.data.WhatsNew.unseen(appContext, vm.conversations.isNotEmpty())
    }
    if (vm.talking) VoiceConversationScreen(vm) { vm.talking = false }
    whatsNew?.let { (version, items) ->
        fun done() { de.fz_juelich.blablador.data.WhatsNew.markSeen(appContext); whatsNew = null }
        WhatsNewDialog(version, items, onClose = ::done, onTry = { tryIt ->
            done()
            when (tryIt) {
                is de.fz_juelich.blablador.data.WhatsNewItem.TryIt.Prompt -> {
                    pages.clear(); vm.newChat()
                    draft = tryIt.text; attachments.clear(); documents.clear(); mentions.clear()
                    de.fz_juelich.blablador.data.Mentions.tools.firstOrNull { it.value == tryIt.mention }?.let { mentions.add(it) }
                }
                de.fz_juelich.blablador.data.WhatsNewItem.TryIt.Panel -> { pages.clear(); panelRequests++ }
                de.fz_juelich.blablador.data.WhatsNewItem.TryIt.Permissions -> open(Page.Permissions)
                de.fz_juelich.blablador.data.WhatsNewItem.TryIt.Tasks -> open(Page.Tasks)
            }
        })
    }
    LaunchedEffect(vm.incoming) {
        when (val incoming = vm.claimIncoming()) {
            is Incoming.Ask -> {
                if (vm.apiKey.isNotEmpty()) pages.clear()
                vm.newChat()
                vm.send(incoming.question)
            }
            is Incoming.Share -> {
                if (vm.apiKey.isNotEmpty()) pages.clear()
                vm.newChat()
                draft = incoming.text
                attachments.clear()
                documents.clear()
                for (file in incoming.files) {
                    val name = file.name
                    val uri = android.net.Uri.fromFile(file)
                    runCatching {
                        when {
                            name.substringAfterLast('.', "").lowercase() in listOf("jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "bmp") -> {
                                val data = withContext(Dispatchers.IO) { file.readBytes() }
                                attachments.add(withContext(Dispatchers.Default) { ImageStore.jpeg(data, 2048, 90) } ?: data)
                            }
                            name.endsWith(".pdf", ignoreCase = true) -> documents.add(vm.readPdf(uri))
                            DataFiles.supports(name) -> documents.add(vm.attachDataFile(uri, name))
                        }
                    }
                    file.delete()
                }
                if (incoming.focus) runCatching { focus.requestFocus() }
            }
            Incoming.AddMemory -> addingMemory = true
            is Incoming.OpenChat -> vm.conversations.firstOrNull { it.id == incoming.id }?.let { pages.clear(); vm.select(it) }
            Incoming.Tasks -> vm.checkTasks()
            null -> {}
        }
    }
    if (addingMemory) {
        var fact by remember { mutableStateOf("") }
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { addingMemory = false },
            title = { Text("Add to memory") },
            text = {
                androidx.compose.material3.OutlinedTextField(fact, { fact = it }, placeholder = { Text("What should Blablador remember?") })
            },
            confirmButton = {
                TextButton(onClick = { vm.memory.add(fact); addingMemory = false }, enabled = fact.isNotBlank()) { Text("Remember") }
            },
            dismissButton = { TextButton(onClick = { addingMemory = false }) { Text("Cancel") } },
        )
    }

    when (val page = pages.lastOrNull()) {
        Page.Settings -> {
            SettingsScreen(vm, onOpenKnowledge = { open(Page.Knowledge()) }, onOpenVoices = { open(Page.Voices) },
                onOpenDecision = { open(Page.Decision) }, onOpenMemory = { open(Page.Memory) }, onOpenSkills = { open(Page.Skills) }, onOpenMcp = { open(Page.Mcp) },
                onOpenTasks = { open(Page.Tasks) }, onOpenPermissions = { open(Page.Permissions) }, onOpenTelegram = { open(Page.Telegram) },
                onWhatsNew = { pages.clear(); whatsNew = de.fz_juelich.blablador.data.WhatsNew.releases.firstOrNull() }, onClose = ::close)
            return
        }
        is Page.Knowledge -> { KnowledgeScreen(vm, page.baseId, onClose = ::close); return }
        Page.Decision -> { DecisionScreen(vm, onClose = ::close); return }
        Page.RoomMapper -> { RoomMapperScreen(vm, onClose = ::close); return }
        Page.Proteins -> { ProteinsScreen(vm, onClose = ::close); return }
        Page.Voices -> { VoicesScreen(vm, onClone = { open(Page.AddVoice) }, onClose = ::close); return }
        Page.AddVoice -> { AddVoiceScreen(vm, onClose = ::close); return }
        Page.Memory -> {
            MemoryScreen(vm, onClose = ::close, onOpenChat = { id ->
                vm.conversations.firstOrNull { it.id == id }?.let { vm.select(it); pages.clear() }
            })
            return
        }
        Page.Skills -> { SkillsScreen(vm, onClose = ::close); return }
        Page.Mcp -> { McpScreen(vm, onClose = ::close); return }
        Page.Tasks -> { TasksScreen(vm, onClose = ::close); return }
        Page.Permissions -> { PermissionsScreen(vm, onClose = ::close); return }
        Page.Telegram -> { TelegramScreen(onClose = ::close); return }
        null -> {}
    }

    vm.toolApproval?.let { approval ->
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { vm.answerApproval(ChatViewModel.ApprovalChoice.Deny) },
            icon = if (approval.kind == "schedule") ({ ScheduleIcon(32.dp) }) else null,
            title = { Text(approval.title) },
            text = {
                Text(approval.detail, fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.heightIn(max = 240.dp).verticalScroll(rememberScrollState()))
            },
            confirmButton = {
                Row {
                    var more by remember { mutableStateOf(false) }
                    Box {
                        TextButton(onClick = { more = true }) { Text("Allow more") }
                        DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                            DropdownMenuItem(text = { Text("Allow for this chat") }, onClick = { more = false; vm.answerApproval(ChatViewModel.ApprovalChoice.Chat) })
                            DropdownMenuItem(text = { Text("Always allow") }, onClick = { more = false; vm.answerApproval(ChatViewModel.ApprovalChoice.Always) })
                        }
                    }
                    TextButton(onClick = { vm.answerApproval(ChatViewModel.ApprovalChoice.Once) }) { Text("Allow") }
                }
            },
            dismissButton = { TextButton(onClick = { vm.answerApproval(ChatViewModel.ApprovalChoice.Deny) }) { Text("Deny") } },
        )
    }

    ModalNavigationDrawer(
        drawerState = drawer,
        drawerContent = {
            HistoryDrawer(vm, onPick = { scope.launch { drawer.close() } })
        },
    ) {
        Scaffold(
            topBar = {
                TopAppBar(
                    navigationIcon = { IconButton(onClick = { scope.launch { drawer.open() } }) { Icon(Icons.Outlined.Menu, "Chats") } },
                    title = { ModelMenu(vm) },
                    actions = {
                        // A new chat is a conversation: image mode's prepared ask would otherwise appear in it,
                        // and its picture would be drawn as if it were the question.
                        IconButton(onClick = {
                            vm.newChat(); draft = ""; attachments.clear(); documents.clear()
                            imageMode = false; videoMode = false; speechMode = false
                        }, enabled = vm.currentId != null) {
                            Icon(Icons.Outlined.EditNote, "New chat")
                        }
                        IconButton(onClick = { open(Page.Settings) }) { Icon(Icons.Outlined.Settings, "Settings") }
                    },
                )
            },
        ) { padding ->
            Column(Modifier.fillMaxSize().padding(padding).imePadding()) {
                UpdateBanner()
                Box(Modifier.weight(1f)) {
                    val conversation = vm.current
                    if (conversation == null || conversation.messages.isEmpty()) {
                        Welcome(vm.userName) { suggestion ->
                            fun fill(text: String) { draft = text; runCatching { focus.requestFocus() } }
                            when (val action = suggestion.action) {
                                SuggestionAction.Send -> vm.send(suggestion.text, mentions = suggestion.mentions)
                                is SuggestionAction.Fill -> fill(action.text)
                                is SuggestionAction.Panel -> { action.fill?.let { draft = it }; actionRequest = action.action }
                                SuggestionAction.Decision -> open(Page.Decision)
                                // Clone first; with a cloned voice, try it in speech mode.
                                SuggestionAction.CloneVoice -> if (vm.voices.cloned.isEmpty()) open(Page.AddVoice) else {
                                    speechMode = true; imageMode = false; videoMode = false
                                    fill("Hello! This is my own voice, made by Blablador.")
                                }
                                SuggestionAction.Talk -> vm.talking = true
                                is SuggestionAction.Video -> { videoMode = true; imageMode = false; speechMode = false; fill(action.prompt) }
                                is SuggestionAction.Image -> { imageMode = true; videoMode = false; speechMode = false; fill(action.prompt) }
                            }
                        }
                    } else {
                        MessageList(conversation, vm, speaker, onContinueVideo = { name ->
                            scope.launch {
                                vm.videos.lastFrame(name)?.let {
                                    attachments.clear(); attachments.add(it)
                                    if (draft.isEmpty()) draft = vm.promptForVideo(name).orEmpty()
                                    videoMode = true; imageMode = false; speechMode = false
                                    focus.requestFocus()
                                }
                            }
                        }) { name ->
                            vm.images.data(name)?.let {
                                attachments.clear(); attachments.add(it)
                                imageMode = true
                                speechMode = false
                                focus.requestFocus()
                            }
                        }
                    }
                }
                ActiveKnowledge(vm, onOpen = { open(Page.Knowledge(it)) })
                vm.current?.goal?.let { goal -> GoalBanner(goal, vm.isStreaming, vm::continueGoal, vm::endGoal) }
                if (vm.isDisappearing) DisappearingBanner(onEnd = { vm.newChat() })
                if (vm.isMemoryLocked) MemoryLockBanner(onUnlock = { vm.unlockMemory() })
                Asides(vm)
                QueuedMessages(vm) { item ->
                    vm.takeQueued(item.id)?.let {
                        draft = it.text
                        attachments.clear(); attachments.addAll(it.attachments)
                        documents.clear(); documents.addAll(it.documents)
                        mentions.clear(); mentions.addAll(it.mentions)
                        runCatching { focus.requestFocus() }
                    }
                }
                Composer(
                    vm, draft, { draft = it }, attachments, documents, mentions,
                    imageMode, { imageMode = it; if (it) { speechMode = false; videoMode = false } },
                    speechMode, { speechMode = it; if (it) { imageMode = false; videoMode = false } },
                    videoMode, { videoMode = it; if (it) { imageMode = false; speechMode = false } },
                    focus,
                    panelRequests = panelRequests,
                    actionRequest = actionRequest,
                    onActionHandled = { actionRequest = null },
                    onNavigate = ::open,
                ) {
                    val text = draft
                    // A + panel entry typed as a command goes through the panel's own actions instead of being sent.
                    val slash = SlashCommands.parse(text)
                    if (slash != null && slash.first.target != SlashTarget.Send) {
                        val (command, argument) = slash
                        when (val target = command.target) {
                            is SlashTarget.Panel -> {
                                draft = argument
                                // As in the panel: with no knowledge base yet, /knowledge starts one.
                                actionRequest = if (target.action == PanelAction.Knowledge && vm.knowledge.bases.isEmpty()) PanelAction.NewKnowledge else target.action
                            }
                            is SlashTarget.Mode -> {
                                imageMode = target.mode == "image"; videoMode = target.mode == "video"; speechMode = target.mode == "speech"
                                draft = argument
                            }
                            is SlashTarget.Toggle -> {
                                val on = when (target.tool) {
                                    ToolSwitch.Web -> SlashCommands.switchValue(argument, vm.webSearchEnabled).also(vm::setWebSearch)
                                    ToolSwitch.Python -> SlashCommands.switchValue(argument, vm.pythonEnabled).also(vm::setPython)
                                    ToolSwitch.Calendar -> SlashCommands.switchValue(argument, vm.deviceToolsEnabled).also(vm::turnDeviceTools)
                                    ToolSwitch.Images -> SlashCommands.switchValue(argument, vm.imageToolsEnabled).also(vm::setImageTools)
                                    ToolSwitch.Memory -> SlashCommands.switchValue(argument, vm.memory.enabled).also(vm.memory::turn)
                                }
                                draft = ""
                                android.widget.Toast.makeText(appContext, "${target.tool.label} is ${if (on) "on" else "off"}", android.widget.Toast.LENGTH_SHORT).show()
                            }
                            SlashTarget.Send -> {}
                        }
                        return@Composer
                    }
                    val images = attachments.toList()
                    val docs = documents.toList()
                    val mentioned = mentions.toList()
                    draft = ""; attachments.clear(); documents.clear(); mentions.clear()
                    // /btw goes through send even while a reply streams: the store answers it aside.
                    if (vm.isStreaming && AsideTools.command(text) == null) vm.enqueue(text, images, docs, mentioned, imageMode, videoMode, speechMode)
                    else vm.send(text, images, docs, mentioned, createImage = imageMode, createVideo = videoMode, speak = speechMode)
                    // Making a picture, a voice or a video is a mode, not one message: the mode stays on and, for an
                    // edit, the picture it changes, so the next ask does the same instead of becoming a chat. The text
                    // box is emptied like after any message.
                    if (imageMode || videoMode || speechMode) {
                        val source = images.lastOrNull()
                        if (imageMode && source != null) attachments.add(source)
                    }
                }
            }
        }
    }
}

/** A small dot before a model's name: green as usual, amber slower, red much slower to the first word. */
@Composable
private fun CongestionDot(vm: ChatViewModel, model: String) {
    val level = vm.congestionLevel(model) ?: return
    val description = vm.congestionDescription(model) ?: return
    val color = when (level) {
        de.fz_juelich.blablador.data.Congestion.normal -> Color(0xFF34A853)
        de.fz_juelich.blablador.data.Congestion.slow -> Color(0xFFF9AB00)
        de.fz_juelich.blablador.data.Congestion.congested -> Color(0xFFEA4335)
    }
    val context = androidx.compose.ui.platform.LocalContext.current
    Box(Modifier.padding(end = 5.dp).size(7.dp).clip(CircleShape).background(color)
        .semantics { contentDescription = description }
        .clickable { android.widget.Toast.makeText(context, description, android.widget.Toast.LENGTH_SHORT).show() })
}

@Composable
private fun ModelMenu(vm: ChatViewModel) {
    var open by remember { mutableStateOf(false) }
    /** The model whose effort levels are showing. */
    var efforts by remember { mutableStateOf<String?>(null) }
    Column(Modifier.clickable { open = true }) {
        Text("Blablador", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Row(verticalAlignment = Alignment.CenterVertically) {
            CongestionDot(vm, vm.selectedModel)
            Text(vm.selectedModelName + (vm.effort(vm.selectedModel)?.let { " · ${it.label}" } ?: "") + " ▾", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            if (vm.chatModels.isEmpty()) DropdownMenuItem(text = { Text(vm.modelsError ?: "Loading models…") }, onClick = {}, enabled = false)
            vm.chatModels.forEach { model ->
                val levels = ReasoningEffort.levels(model.id)
                val effort = vm.effort(model.id)
                DropdownMenuItem(
                    text = {
                        Column {
                            Row(verticalAlignment = Alignment.CenterVertically) { CongestionDot(vm, model.id); Text(model.displayName) }
                            effort?.let { Text("Thinking: ${it.label}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                        }
                    },
                    leadingIcon = { if (model.id == vm.selectedModel) Icon(Icons.Outlined.Check, null) else Spacer(Modifier.size(24.dp)) },
                    // Models that can think open their effort levels.
                    trailingIcon = if (levels.isEmpty()) null else ({
                        Icon(if (efforts == model.id) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, "Thinking effort",
                            Modifier.clickable { efforts = if (efforts == model.id) null else model.id })
                    }),
                    onClick = { vm.selectModel(model.id); open = false },
                )
                if (efforts == model.id) levels.forEach { level ->
                    DropdownMenuItem(
                        text = { Text(level.label, style = MaterialTheme.typography.bodyMedium) },
                        leadingIcon = { Spacer(Modifier.size(24.dp)) },
                        trailingIcon = { if (level == effort) Icon(Icons.Outlined.Check, null, Modifier.size(18.dp)) },
                        onClick = { vm.setEffort(level, model.id); vm.selectModel(model.id); efforts = null; open = false },
                        contentPadding = PaddingValues(start = 28.dp, end = 12.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun HistoryDrawer(vm: ChatViewModel, onPick: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var renaming by remember { mutableStateOf<Conversation?>(null) }
    renaming?.let { chat ->
        NameDialog("Rename chat", chat.title, onDismiss = { renaming = null }) { vm.rename(chat, it); renaming = null }
    }
    ModalDrawerSheet(Modifier.width(320.dp)) {
        Column(Modifier.padding(12.dp)) {
            OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth(), placeholder = { Text("Search chats") },
                leadingIcon = { Icon(Icons.Outlined.Search, null) }, singleLine = true, shape = RoundedCornerShape(24.dp))
            Spacer(Modifier.height(8.dp))
            NavigationDrawerItem(label = { Text("New chat") }, icon = { Icon(Icons.Outlined.EditNote, null) }, selected = false,
                onClick = { vm.newChat(); onPick() })
            NavigationDrawerItem(label = { Text("Disappearing chat") },
                icon = { Icon(if (vm.isDisappearing) Icons.Filled.VisibilityOff else Icons.Outlined.VisibilityOff, null) },
                selected = vm.isDisappearing,
                onClick = { vm.newDisappearingChat(); onPick() })
            Text("Recent", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 16.dp, top = 16.dp, bottom = 8.dp))
        }
        // A disappearing chat stays out of the history while it lasts.
        val shown = vm.conversations.filter { c ->
            !c.isEphemeral && (query.isBlank() || c.title.contains(query, true) || c.messages.any { it.content.contains(query, true) })
        }
        LazyColumn(contentPadding = PaddingValues(horizontal = 12.dp)) {
            items(shown, key = { it.id }) { conversation ->
                var menu by remember { mutableStateOf(false) }
                Box {
                    NavigationDrawerItem(
                        label = { Text(conversation.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        selected = conversation.id == vm.currentId,
                        onClick = { vm.select(conversation); onPick() },
                        badge = {
                            IconButton(onClick = { menu = true }, Modifier.size(32.dp)) {
                                Icon(Icons.Outlined.DeleteOutline, "Delete", Modifier.size(18.dp))
                            }
                        },
                    )
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("Rename") }, onClick = { renaming = conversation; menu = false })
                        DropdownMenuItem(text = { Text("Delete chat", color = MaterialTheme.colorScheme.error) },
                            onClick = { vm.delete(conversation); menu = false })
                    }
                }
            }
        }
    }
}

/** An example on the empty chat: sent with its @mention, or opening the Decide screen. */
/** What tapping an empty-chat example does. */
private sealed interface SuggestionAction {
    /** Send the text right away (with its mentions). */
    data object Send : SuggestionAction
    /** Put text in the composer for the user to finish, e.g. by pasting a link. */
    data class Fill(val text: String) : SuggestionAction
    /** Open something from the + panel (files, scan text…), with optional text in the composer. */
    data class Panel(val action: PanelAction, val fill: String?) : SuggestionAction
    data object Decision : SuggestionAction
    data object CloneVoice : SuggestionAction
    data object Talk : SuggestionAction
    data class Video(val prompt: String) : SuggestionAction
    data class Image(val prompt: String) : SuggestionAction
}

/** An example on the empty chat. */
private class Suggestion(val icon: ImageVector, val text: String, val mentions: List<de.fz_juelich.blablador.data.Mention> = emptyList(),
                         val action: SuggestionAction = SuggestionAction.Send) {
    /** Always among the examples: features people otherwise don't find. */
    val isFeatured get() = action == SuggestionAction.CloneVoice || action == SuggestionAction.Talk || "Google Doc" in text
}

private fun tool(value: String) = de.fz_juelich.blablador.data.Mentions.tools.filter { it.value == value }

private val allSuggestions = listOf(
    Suggestion(Icons.Outlined.Description, "Summarise a Google Doc: paste its link", action = SuggestionAction.Fill("Summarise this Google Doc and list what needs doing: ")),
    Suggestion(Icons.Outlined.GraphicEq, "Talk with Blablador: just speak and listen", action = SuggestionAction.Talk),
    Suggestion(Icons.Outlined.RecordVoiceOver, "Speak in my own voice: clone it in a few seconds", action = SuggestionAction.CloneVoice),
    Suggestion(Icons.Outlined.Flag, "/goal Compare three electric cars under €40,000 and make a table", tool("web")),
    Suggestion(Icons.Outlined.ShowChart, "Plot the world population since 1950 and fit a trend line", tool("python")),
    Suggestion(Icons.Outlined.TableChart, "Analyse a spreadsheet and chart the trends", action = SuggestionAction.Panel(PanelAction.Files, "Analyse this file and make a chart of the main trends")),
    Suggestion(Icons.Outlined.PictureAsPdf, "Ask questions about a PDF", action = SuggestionAction.Panel(PanelAction.Files, "What are the key points of this document?")),
    Suggestion(Icons.Outlined.DocumentScanner, "Read the text in a photo of a page", action = SuggestionAction.Panel(PanelAction.ScanText, "Translate this into English")),
    Suggestion(Icons.Outlined.Balance, "Help me make a decision, step by step", action = SuggestionAction.Decision),
    Suggestion(Icons.Outlined.Newspaper, "What's new in supercomputing this week?", tool("web")),
    Suggestion(Icons.Outlined.FindInPage, "Read fz-juelich.de and tell me what's new there", tool("web")),
    Suggestion(Icons.Outlined.CalendarMonth, "What's on my calendar this week?", tool("device")),
    Suggestion(Icons.Outlined.Schedule, "Every weekday at 8, summarise the top AI news for me", tool("schedule")),
    Suggestion(Icons.Outlined.Checklist, "Plan a weekend trip to Jülich with a budget and a packing list", tool("plan")),
    Suggestion(Icons.Outlined.Brush, "Draw a fox reading a book in a cosy library", action = SuggestionAction.Image("A fox reading a book in a cosy library, warm lamp light")),
    Suggestion(Icons.Outlined.Movie, "Make a short video with sound", action = SuggestionAction.Video("A red panda sipping coffee in a café while rain falls outside")),
    Suggestion(Icons.Outlined.Functions, "Solve x³ − 6x² + 11x − 6 = 0 and show the steps", tool("python")),
    Suggestion(Icons.Outlined.Psychology, "What do you remember about me?", tool("memory")),
    Suggestion(Icons.Outlined.ManageSearch, "What did we talk about last week?", tool("chats")),
    Suggestion(Icons.AutoMirrored.Outlined.LibraryBooks, "Answer from your own documents: make a knowledge base", action = SuggestionAction.Panel(PanelAction.NewKnowledge, null)),
    Suggestion(Icons.Outlined.Lightbulb, "Explain quantum computing in simple terms"),
    Suggestion(Icons.Outlined.Timer, "Set a timer for 12 minutes for the pasta"),
    Suggestion(Icons.Outlined.Alarm, "Wake me up at 7 tomorrow"),
    Suggestion(Icons.Outlined.Science, "Fold a protein from its sequence on the GPUs", action = SuggestionAction.Panel(PanelAction.Proteins, null)),
    Suggestion(Icons.Outlined.ViewInAr, "Turn photos of a room into a 3D model", action = SuggestionAction.Panel(PanelAction.RoomMapper, null)),
    Suggestion(Icons.Outlined.Functions, "Hunt for a counterexample: is n² + n + 41 always prime?", tool("python")),
)

/** [count] examples at random, with the featured ones. */
private fun pickSuggestions(count: Int): List<Suggestion> {
    val featured = allSuggestions.filter { it.isFeatured }
    return (featured + allSuggestions.filter { !it.isFeatured }.shuffled().take(count - featured.size)).shuffled()
}

@Composable
private fun Welcome(userName: String, onPick: (Suggestion) -> Unit) {
    // Picked once when the screen appears, so it doesn't change under the user's eyes.
    val salutation = remember { Greetings.now() }
    // Six examples, featured ones always; "More ideas" shows them all.
    val picked = remember { pickSuggestions(6) }
    var showAll by remember { mutableStateOf(false) }
    val suggestions = if (showAll) allSuggestions else picked
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(28.dp)) {
        Spacer(Modifier.height(24.dp))
        Column {
            Text(if (userName.isEmpty()) salutation else "$salutation, $userName", fontSize = 34.sp, fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.headlineLarge.copy(brush = Brand.gradient))
            Text("How can I help you today?", fontSize = 34.sp, fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f), lineHeight = 40.sp)
        }
        androidx.compose.foundation.layout.BoxWithConstraints {
            val columns = maxOf(1, (maxWidth / 210.dp).toInt())
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                suggestions.chunked(columns).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        row.forEach { suggestion ->
                            Row(
                                Modifier.weight(1f).heightIn(min = 74.dp).clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
                                    .clickable { onPick(suggestion) }.padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Box(Modifier.size(34.dp).clip(CircleShape).background(MaterialTheme.colorScheme.background), contentAlignment = Alignment.Center) {
                                    Icon(suggestion.icon, null, Modifier.size(18.dp), tint = Brand.violet)
                                }
                                Text(suggestion.text, style = MaterialTheme.typography.bodyMedium, maxLines = 3, overflow = TextOverflow.Ellipsis)
                            }
                        }
                        repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
        Row(Modifier.clickable { showAll = !showAll }.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (showAll) Icons.Outlined.KeyboardArrowUp else Icons.Outlined.AutoAwesome, null, Modifier.size(16.dp), tint = Brand.violet)
            Spacer(Modifier.width(6.dp))
            Text(if (showAll) "Fewer ideas" else "More ideas", fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.labelLarge.copy(brush = Brand.gradient))
        }
    }
}

@Composable
private fun MessageList(conversation: Conversation, vm: ChatViewModel, speaker: Speaker, onContinueVideo: (String) -> Unit, onEditImage: (String) -> Unit) {
    val state = rememberLazyListState()
    val last = conversation.messages.lastOrNull()
    // Follows the reply as it grows until the user scrolls up; scrolling back to the end, sending, another chat or
    // the arrow button follow again.
    var following by remember(conversation.id) { mutableStateOf(true) }
    val stopFollowing = remember {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source == NestedScrollSource.UserInput && available.y > 0) following = false
                return Offset.Zero
            }
        }
    }
    LaunchedEffect(state) { snapshotFlow { state.canScrollForward }.collect { if (!it) following = true } }
    LaunchedEffect(conversation.messages.size) { following = true }
    LaunchedEffect(conversation.messages.size, last?.content?.length, last?.reasoning?.length, last?.images?.size, following) {
        if (following) state.scrollToItem(maxOf(0, conversation.messages.size - 1), Int.MAX_VALUE / 2)
    }
    Box(Modifier.fillMaxSize()) {
    LazyColumn(state = state, contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(20.dp),
        modifier = Modifier.fillMaxSize().nestedScroll(stopFollowing)) {
        items(conversation.messages, key = { it.id }) { message ->
            MessageItem(
                madeFile = vm::madeFile,
                message = message,
                isLast = message.id == last?.id,
                isStreaming = vm.isStreaming,
                imageFile = vm.images::file,
                speaking = speaker.speakingId == message.id,
                onSpeak = { speaker.toggle(message.id, message.content) },
                onRegenerate = { vm.regenerate(it) },
                models = vm.chatModels.map { it.id to it.displayName },
                onEdit = { vm.edit(message.id, it) },
                onShowVersion = { vm.showVersion(message.id, it) },
                onEditImage = onEditImage,
                speechClip = { SpeechClip(vm, it) },
                videoFile = vm.videos::file,
                onContinueVideo = onContinueVideo,
                isSkillSaved = { vm.skills.skill(it) != null },
                onSaveSkill = vm.skills::save,
                canRerun = vm::canRerun,
                onRerun = { vm.rerun(it, message.id) },
            )
        }
    }
    if (!following) SmallFloatingActionButton(onClick = { following = true }, modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 12.dp),
        shape = CircleShape) { Icon(Icons.Filled.ArrowDownward, "Scroll to the end") }
    }
}

/** Questions asked aside with /btw, above the composer while the chat's reply keeps being written. */
@Composable
private fun Asides(vm: ChatViewModel) {
    val asides = vm.currentAsides
    if (asides.isEmpty()) return
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        asides.forEach { aside ->
            key(aside.id) { AsideCard(aside, onOpen = { vm.openAside(aside.id) }, onClose = { vm.dismissAside(aside.id) }) }
        }
    }
}

@Composable
private fun AsideCard(aside: Aside, onOpen: () -> Unit, onClose: () -> Unit) {
    var expanded by remember { mutableStateOf(true) }
    Surface(shape = RoundedCornerShape(14.dp), color = MaterialTheme.colorScheme.surfaceVariant) {
        Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Outlined.Chat, null, Modifier.size(16.dp), tint = Brand.violet)
                Text(aside.question, Modifier.weight(1f).clickable { expanded = !expanded },
                    style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                    maxLines = if (expanded) Int.MAX_VALUE else 1, overflow = TextOverflow.Ellipsis)
                if (aside.answerChat != null) {
                    IconButton(onClick = onOpen, modifier = Modifier.size(26.dp)) {
                        Icon(Icons.Outlined.OpenInNew, "Open the aside as a chat of its own", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                IconButton(onClick = onClose, modifier = Modifier.size(26.dp)) {
                    Icon(Icons.Outlined.Close, "Dismiss the aside", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (expanded) {
                val status = aside.status
                if (status != null && aside.shown.isEmpty()) {
                    Text(status, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (aside.shown.isNotEmpty()) {
                    MarkdownText(aside.shown, Modifier.fillMaxWidth())
                }
                if (aside.isError) {
                    Text("It couldn't be answered.", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** Messages written while the reply was still coming, waiting above the composer. */
@Composable
private fun QueuedMessages(vm: ChatViewModel, onEdit: (ChatViewModel.QueuedMessage) -> Unit) {
    val queued = vm.queued
    if (queued.isEmpty()) return
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        queued.forEach { item -> key(item.id) { QueuedMessageRow(item, onEdit = { onEdit(item) }, onSteer = { vm.steer(item.id) }, onRemove = { vm.removeQueued(item.id) }) } }
    }
}

@Composable
private fun QueuedMessageRow(item: ChatViewModel.QueuedMessage, onEdit: () -> Unit, onSteer: () -> Unit, onRemove: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Surface(shape = RoundedCornerShape(14.dp), color = MaterialTheme.colorScheme.surfaceVariant) {
        Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.Schedule, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            val label = item.text.ifBlank { listOfNotNull(
                item.attachments.size.takeIf { it > 0 }?.let { "$it image" + if (it > 1) "s" else "" },
                item.documents.size.takeIf { it > 0 }?.let { "$it file" + if (it > 1) "s" else "" }).joinToString(", ") }
            Text(label, Modifier.weight(1f).clickable(onClick = onEdit).padding(horizontal = 8.dp, vertical = 10.dp),
                style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            TextButton(onClick = onSteer) { Text("Steer") }
            IconButton(onClick = onRemove) { Icon(Icons.Outlined.DeleteOutline, "Remove") }
            Box {
                IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreHoriz, "More") }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Edit") }, onClick = { menu = false; onEdit() })
                    DropdownMenuItem(text = { Text("Send now") }, onClick = { menu = false; onSteer() })
                    DropdownMenuItem(text = { Text("Remove") }, onClick = { menu = false; onRemove() })
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Composer(
    vm: ChatViewModel,
    draft: String,
    onDraft: (String) -> Unit,
    attachments: MutableList<ByteArray>,
    documents: MutableList<DocumentAttachment>,
    mentions: MutableList<de.fz_juelich.blablador.data.Mention>,
    imageMode: Boolean,
    onImageMode: (Boolean) -> Unit,
    speechMode: Boolean,
    onSpeechMode: (Boolean) -> Unit,
    videoMode: Boolean,
    onVideoMode: (Boolean) -> Unit,
    focus: FocusRequester,
    panelRequests: Int = 0,
    actionRequest: PanelAction? = null,
    onActionHandled: () -> Unit = {},
    onNavigate: (Page) -> Unit,
    onSend: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var menu by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    LaunchedEffect(panelRequests) { if (panelRequests > 0) menu = true }
    var reading by remember { mutableIntStateOf(0) }
    var error by remember { mutableStateOf<String?>(null) }
    val canSend = reading == 0 && (draft.isNotBlank() || attachments.isNotEmpty() || documents.isNotEmpty())

    fun addPhoto(uri: Uri) = scope.launch {
        val data = withContext(Dispatchers.IO) { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } } ?: return@launch
        attachments.add(withContext(Dispatchers.Default) { ImageStore.jpeg(data, 2048, 90) } ?: data)
    }

    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(4)) { uris -> uris.forEach { addPhoto(it) } }
    var cameraUri by remember { mutableStateOf<Uri?>(null) }
    var scanning by remember { mutableStateOf(false) }
    var scanChoice by remember { mutableStateOf(false) }

    /** Reads the text in a picture with the same OCR as photo text and attaches it. */
    fun scanImage(uri: Uri, name: String) {
        reading++
        scope.launch {
            try {
                val data = withContext(Dispatchers.IO) { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } } ?: return@launch
                documents.add(vm.readPhotoText(data, name))
            } catch (e: Exception) { error = "$name: ${e.message}" } finally { reading-- }
        }
    }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        // A picture taken for scanning is read into text instead of attached.
        if (taken) cameraUri?.let { if (scanning) scanImage(it, "Scanned text") else addPhoto(it) }
        scanning = false
    }
    val pdfs = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        // Images become photo attachments, PDFs are read into text, data files are kept for Python.
        uris.forEach { uri ->
            val type = context.contentResolver.getType(uri).orEmpty()
            val name = context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            } ?: uri.lastPathSegment.orEmpty()
            when {
                type.startsWith("image/") -> addPhoto(uri)
                type == "application/pdf" || name.endsWith(".pdf", ignoreCase = true) -> {
                    reading++
                    scope.launch {
                        try { documents.add(vm.readPdf(uri)) } catch (e: Exception) { error = e.message } finally { reading-- }
                    }
                }
                DataFiles.supports(name) -> scope.launch {
                    try { documents.add(vm.attachDataFile(uri, name)) } catch (e: Exception) { error = "$name: ${e.message}" }
                }
                else -> error = "$name: only images, PDFs and data files (CSV, Excel, JSON…) can be attached."
            }
        }
    }
    val ocrPhotos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        reading++
        scope.launch {
            try {
                uris.forEachIndexed { index, uri ->
                    val data = withContext(Dispatchers.IO) { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } } ?: return@forEachIndexed
                    val name = if (uris.size > 1) "Photo text ${index + 1}" else "Photo text"
                    runCatching { documents.add(vm.readPhotoText(data, name)) }.onFailure { error = "$name: ${it.message}" }
                }
            } finally { reading-- }
        }
    }
    val scanFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        uris.forEach { uri ->
            val type = context.contentResolver.getType(uri).orEmpty()
            val name = context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            } ?: uri.lastPathSegment.orEmpty()
            when {
                type.startsWith("image/") -> scanImage(uri, name.substringBeforeLast('.'))
                type == "application/pdf" || name.endsWith(".pdf", ignoreCase = true) -> {
                    reading++
                    scope.launch { try { documents.add(vm.readPdf(uri)) } catch (e: Exception) { error = e.message } finally { reading-- } }
                }
                else -> error = "$name: only pictures and PDFs can be read."
            }
        }
    }
    val dictation = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val spoken = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull() ?: return@rememberLauncherForActivityResult
        onDraft(if (draft.isBlank()) spoken else "$draft $spoken")
    }

    Column(
        Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 12.dp, vertical = 8.dp)
            .clip(RoundedCornerShape(28.dp)).background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 6.dp, vertical = 4.dp),
    ) {
        if (attachments.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()).padding(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            attachments.forEachIndexed { index, data ->
                Box {
                    AsyncImage(model = data, contentDescription = null, contentScale = ContentScale.Crop,
                        modifier = Modifier.size(64.dp).clip(RoundedCornerShape(12.dp)))
                    Icon(Icons.Filled.Close, "Remove image", tint = Color.White,
                        modifier = Modifier.align(Alignment.TopEnd).padding(3.dp).size(18.dp).clip(CircleShape)
                            .background(Color.Black.copy(alpha = 0.6f)).clickable { attachments.removeAt(index) })
                }
            }
        }
        if (documents.isNotEmpty() || reading > 0) Row(Modifier.horizontalScroll(rememberScrollState()).padding(8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            documents.forEach { document -> DocumentChip(document, onRemove = { documents.remove(document) }) }
            if (reading > 0) Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(6.dp))
                Text("Reading text…", style = MaterialTheme.typography.labelMedium)
            }
        }
        if (mentions.isNotEmpty()) MentionChips(mentions.toList()) { mention -> mentions.removeAll { it.id == mention.id } }
        if (draft.startsWith("/") && draft.none { it.isWhitespace() }) {
            SlashSuggestions(draft.drop(1)) { onDraft("/$it ") }
        }
        knowledgePattern.find(draft)?.value?.substringAfter('#')?.let { query ->
            KnowledgeSuggestions(query, vm.knowledge.bases.toList()) { base ->
                onDraft(draft.replace(knowledgePattern, { if (it.value.startsWith("#")) "" else " " }))
                if (base.id !in vm.activeKnowledge) vm.toggleKnowledge(base.id)
            }
        }
        mentionQuery(draft)?.let { query ->
            val all = de.fz_juelich.blablador.data.Mentions.all(vm.skills.skills.toList(), vm.mcp.servers.toList())
            MentionSuggestions(query, all) { mention ->
                onDraft(draft.replace(mentionPattern, { if (it.value.startsWith("@")) "" else " " }))
                if (mentions.none { it.id == mention.id }) mentions.add(mention)
            }
        }
        AnimatedVisibility(imageMode) { ImageModeChip(vm, editing = attachments.isNotEmpty()) { onImageMode(false) } }
        AnimatedVisibility(videoMode) { VideoModeChip(vm, fromImage = attachments.isNotEmpty()) { onVideoMode(false) } }
        AnimatedVisibility(speechMode) {
            Row(Modifier.padding(start = 8.dp, top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SpeechModeChip(vm, onCloneVoice = { onNavigate(Page.AddVoice) }) { onSpeechMode(false) }
                SpeechMarkupMenu(draft, onDraft)
            }
        }
        Row(verticalAlignment = Alignment.Bottom) {
            IconButton(onClick = { menu = true }) { Icon(Icons.Outlined.Add, "Attach and tools") }
            TextField(
                value = draft, onValueChange = onDraft,
                modifier = Modifier.weight(1f).focusRequester(focus)
                    // Enter sends and Shift+Enter starts a new line, as in the other apps. A hardware keyboard
                    // is the only place this arrives; the on-screen one has no Enter.
                    .onPreviewKeyEvent { event ->
                        if (event.type != KeyEventType.KeyDown || event.key != Key.Enter) return@onPreviewKeyEvent false
                        if (event.isShiftPressed) false else { if (canSend) onSend(); true }
                    },
                placeholder = {
                    Text(when {
                        imageMode -> if (attachments.isEmpty()) "Describe an image" else "Describe the change"
                        videoMode -> if (attachments.isEmpty()) "Describe a video, with its sounds" else "Describe what happens next"
                        speechMode -> "What should ${vm.voices.selected.name} say?"
                        else -> "Ask Blablador"
                    })
                },
                maxLines = 6,
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent, unfocusedContainerColor = Color.Transparent,
                    focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
                ),
            )
            IconButton(onClick = {
                val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                runCatching { dictation.launch(intent) }.onFailure { error = "Speech recognition isn't available on this device." }
            }) { Icon(Icons.Outlined.Mic, "Dictate") }
            when {
                vm.isStreaming && !canSend -> IconButton(onClick = vm::stop) {
                    Icon(Icons.Filled.Stop, "Stop generating", Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.onSurface).padding(8.dp),
                        tint = MaterialTheme.colorScheme.surface)
                }
                canSend -> IconButton(onClick = onSend) {
                    Icon(when { imageMode -> Icons.Filled.Brush; videoMode -> Icons.Filled.Movie; speechMode -> Icons.Filled.GraphicEq; else -> Icons.Filled.ArrowUpward },
                        when { imageMode -> "Create image"; videoMode -> "Create video"; speechMode -> "Speak"; else -> "Send" },
                        Modifier.clip(CircleShape).background(Brand.gradient).padding(8.dp), tint = Color.White)
                }
                else -> IconButton(onClick = { vm.talking = true }) {
                    Icon(Icons.Filled.GraphicEq, "Talk with Blablador",
                        Modifier.clip(CircleShape).background(Brand.gradient).padding(8.dp), tint = Color.White)
                }
            }
        }
    }
    fun runAction(action: PanelAction) {
            menu = false
            when (action) {
                PanelAction.Camera -> {
                    val file = File(context.cacheDir, "camera").apply { mkdirs() }.let { File(it, "photo.jpg") }
                    cameraUri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
                    camera.launch(cameraUri!!)
                }
                PanelAction.Photos -> photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                PanelAction.Paste -> {
                    // Images copied in other apps arrive as content URIs on the clipboard.
                    val clipboard = context.getSystemService(android.content.ClipboardManager::class.java)
                    val clip = clipboard?.primaryClip
                    val uris = (0 until (clip?.itemCount ?: 0)).mapNotNull { clip?.getItemAt(it)?.uri }
                        .filter { context.contentResolver.getType(it)?.startsWith("image/") == true }
                    if (uris.isEmpty()) error = "The clipboard has no image. Copy an image first, then choose Paste."
                    else uris.forEach { addPhoto(it) }
                }
                PanelAction.Files -> pdfs.launch(arrayOf("application/pdf", "image/*") + DataFiles.MIME_TYPES)
                PanelAction.ScanText -> scanChoice = true
                PanelAction.CloneVoice -> onNavigate(Page.AddVoice)
                PanelAction.Talk -> vm.talking = true
                PanelAction.Voices -> onNavigate(Page.Voices)
                PanelAction.Decide -> onNavigate(Page.Decision)
                PanelAction.RoomMapper -> onNavigate(Page.RoomMapper)
                PanelAction.Proteins -> onNavigate(Page.Proteins)
                PanelAction.Knowledge -> onNavigate(Page.Knowledge())
                PanelAction.NewKnowledge -> naming = true
                PanelAction.Mcp -> onNavigate(Page.Mcp)
                PanelAction.Skills -> onNavigate(Page.Skills)
                PanelAction.Tasks -> onNavigate(Page.Tasks)
                PanelAction.Permissions -> onNavigate(Page.Permissions)
                PanelAction.Telegram -> onNavigate(Page.Telegram)
            }
    }
    LaunchedEffect(actionRequest) { actionRequest?.let { onActionHandled(); runAction(it) } }
    if (menu) androidx.compose.material3.ModalBottomSheet(onDismissRequest = { menu = false }) {
        ToolsPanel(vm, imageMode, videoMode, speechMode,
            onMode = { mode ->
                when (mode) {
                    "image" -> onImageMode(true)
                    "video" -> onVideoMode(true)
                    "speech" -> onSpeechMode(true)
                    else -> { onImageMode(false); onVideoMode(false); onSpeechMode(false) }
                }
            },
            onAction = ::runAction)
    }
    if (scanChoice) androidx.compose.material3.AlertDialog(
        onDismissRequest = { scanChoice = false },
        title = { Text("Read text from") },
        text = {
            Column {
                Text("Blablador reads the text in pictures and attaches it to your message.", style = MaterialTheme.typography.bodyMedium)
                Spacer(Modifier.height(8.dp))
                if (context.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_CAMERA_ANY)) TextButton(onClick = {
                    scanChoice = false; scanning = true
                    val file = File(context.cacheDir, "camera").apply { mkdirs() }.let { File(it, "scan.jpg") }
                    cameraUri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
                    camera.launch(cameraUri!!)
                }) { Icon(Icons.Outlined.CameraAlt, null); Spacer(Modifier.width(8.dp)); Text("Camera") }
                TextButton(onClick = { scanChoice = false; ocrPhotos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) {
                    Icon(Icons.Outlined.Photo, null); Spacer(Modifier.width(8.dp)); Text("Photos")
                }
                TextButton(onClick = { scanChoice = false; scanFiles.launch(arrayOf("image/*", "application/pdf")) }) {
                    Icon(Icons.Outlined.PictureAsPdf, null); Spacer(Modifier.width(8.dp)); Text("Files")
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { scanChoice = false }) { Text("Cancel") } },
    )
    if (naming) NameDialog("New knowledge base", "", onDismiss = { naming = false }) { name ->
        naming = false
        val base = vm.knowledge.create(name)
        vm.toggleKnowledge(base.id)
        onNavigate(Page.Knowledge(base.id))
    }
    error?.let { message ->
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { error = null },
            confirmButton = { TextButton(onClick = { error = null }) { Text("OK") } },
            title = { Text("Couldn't read text") },
            text = { Text(message) },
        )
    }
}

/** An "@name" being typed at the end of the draft. */
private val mentionPattern = Regex("""(^|\s)@[^\s@]*$""")

/** A "#name" being typed at the end of the draft: a knowledge base. */
private val knowledgePattern = Regex("""(^|\s)#[^\s#]*$""")

private fun mentionQuery(draft: String): String? = mentionPattern.find(draft)?.value?.substringAfter('@')

/** Knowledge bases searched in this chat; tap to open, × to stop using. */
@Composable
private fun ActiveKnowledge(vm: ChatViewModel, onOpen: (String) -> Unit) {
    val active = vm.activeKnowledge.mapNotNull(vm.knowledge::base)
    if (active.isEmpty()) return
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        active.forEach { base ->
            Row(
                Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).clickable { onOpen(base.id) }
                    .padding(start = 10.dp, end = 6.dp, top = 5.dp, bottom = 5.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(Icons.AutoMirrored.Outlined.LibraryBooks, null, Modifier.size(14.dp), tint = Brand.violet)
                Text(vm.knowledge.progress[base.id] ?: base.name, style = MaterialTheme.typography.labelMedium, maxLines = 1)
                Icon(Icons.Filled.Close, "Stop using ${base.name}", Modifier.size(16.dp).clickable { vm.toggleKnowledge(base.id) })
            }
        }
    }
}

@Composable
private fun VideoModeChip(vm: ChatViewModel, fromImage: Boolean, onClose: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Row(
        Modifier.padding(start = 8.dp, top = 6.dp).clip(CircleShape).background(Brand.gradient).padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(Icons.Filled.Movie, null, Modifier.size(14.dp), tint = Color.White)
        Box {
            Text(if (fromImage) "Video from image · ${vm.videoSeconds} s ▾" else "Video · ${vm.videoSeconds} s · ${vm.videoAspectName} ▾", color = Color.White,
                style = MaterialTheme.typography.labelMedium, modifier = Modifier.clickable { menu = true })
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                BlabladorApi.VIDEO_DURATIONS.forEach { seconds ->
                    DropdownMenuItem(text = { Text("$seconds seconds") }, onClick = { vm.chooseVideoSeconds(seconds); menu = false },
                        leadingIcon = { if (seconds == vm.videoSeconds) Icon(Icons.Outlined.Check, null) else Spacer(Modifier.size(24.dp)) })
                }
                if (!fromImage) HorizontalDivider()
                if (!fromImage) BlabladorApi.VIDEO_ASPECTS.forEach { (id, name) ->
                    DropdownMenuItem(text = { Text("$name $id") }, onClick = { vm.chooseVideoAspect(id); menu = false },
                        leadingIcon = { if (id == vm.videoAspect) Icon(Icons.Outlined.Check, null) else Spacer(Modifier.size(24.dp)) })
                }
            }
        }
        Icon(Icons.Filled.Close, "Leave video mode", Modifier.size(14.dp).clickable(onClick = onClose), tint = Color.White)
    }
}

@Composable
private fun ImageModeChip(vm: ChatViewModel, editing: Boolean, onClose: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Row(
        Modifier.padding(start = 8.dp, top = 6.dp).clip(CircleShape).background(Brand.gradient).padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(Icons.Filled.Brush, null, Modifier.size(14.dp), tint = Color.White)
        Box {
            Text(if (editing) "Edit image · Qwen-Image" else vm.imageModelName + " ▾", color = Color.White,
                style = MaterialTheme.typography.labelMedium, modifier = Modifier.clickable(enabled = !editing) { menu = true })
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                BlabladorApi.IMAGE_MODELS.forEach { (id, name) ->
                    DropdownMenuItem(text = { Text(name) }, onClick = { vm.selectImageModel(id); menu = false },
                        leadingIcon = { if (id == vm.imageModel) Icon(Icons.Outlined.Check, null) else Spacer(Modifier.size(24.dp)) })
                }
            }
        }
        Icon(Icons.Filled.Close, "Leave image mode", Modifier.size(14.dp).clickable(onClick = onClose), tint = Color.White)
    }
}

/** Read-aloud with the system text-to-speech engine. */
class Speaker {
    var speakingId by mutableStateOf<String?>(null)
    var tts: TextToSpeech? = null

    fun toggle(id: String, text: String) {
        val engine = tts ?: return
        engine.stop()
        if (speakingId == id) { speakingId = null; return }
        speakingId = id
        // Engines refuse text over getMaxSpeechInputLength() and some stop long ones early,
        // so the reply is queued in short pieces; the last one carries the message's id.
        val pieces = chunks(speakable(text))
        if (pieces.isEmpty()) { speakingId = null; return }
        pieces.forEachIndexed { i, piece ->
            val last = i == pieces.lastIndex
            engine.speak(piece, if (i == 0) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD, null,
                if (last) id else "$id#$i")
        }
    }

    companion object {
        /** Pieces of at most [limit] characters, cut at sentence ends, then commas or spaces. */
        fun chunks(text: String, limit: Int = 300): List<String> {
            val sentences = Regex("""(?<=[.!?…])\s+|\n+""").split(text)
            val pieces = mutableListOf<String>()
            val current = StringBuilder()
            fun flush() { current.toString().trim().takeIf { it.isNotEmpty() }?.let(pieces::add); current.clear() }
            for (sentence in sentences) {
                var rest = sentence.trim()
                while (rest.length > limit) {
                    val window = rest.substring(0, limit)
                    val cut = window.indexOfLast { it in ",;:" }.takeIf { it > 0 }?.plus(1)
                        ?: window.lastIndexOf(' ').takeIf { it > 0 } ?: limit
                    flush(); current.append(rest.substring(0, cut)); flush()
                    rest = rest.substring(cut).trim()
                }
                if (current.length + rest.length + 1 > limit) flush()
                if (current.isNotEmpty()) current.append(' ')
                current.append(rest)
            }
            flush()
            return pieces
        }
    }

    /** Skips Markdown symbols, citation markers and code blocks. */
    private fun speakable(text: String) = text
        .replace(Regex("""```[\s\S]*?```"""), " ")
        .replace(Regex("""\[\d+]"""), "")
        .replace(Regex("""[*_#`>|]+"""), "")
        .replace(Regex("""\[([^\]]+)]\([^)]+\)"""), "$1")
}

@Composable
private fun rememberSpeaker(): Speaker {
    val context = LocalContext.current
    val speaker = remember { Speaker() }
    DisposableEffect(Unit) {
        val engine = TextToSpeech(context) { status ->
            if (status == TextToSpeech.SUCCESS) speaker.tts?.language = Locale.getDefault()
        }
        engine.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) {}
            override fun onDone(utteranceId: String?) { if (speaker.speakingId == utteranceId) speaker.speakingId = null }
            @Deprecated("Deprecated in Java") override fun onError(utteranceId: String?) { speaker.speakingId = null }
        })
        speaker.tts = engine
        onDispose { engine.shutdown() }
    }
    return speaker
}

/** Tells the user when a newer version is on GitHub, with a link to the APK. */
@Composable
private fun UpdateBanner() {
    val context = LocalContext.current
    var release by remember { mutableStateOf<Updates.Release?>(null) }
    LaunchedEffect(Unit) {
        release = (Updates.latest(context) as? Updates.Answer.Newer)?.release
            ?.takeIf { it.version != Updates.dismissed(context) }
        // Long enough to read, short enough not to become furniture; the next start shows it again.
        if (release != null) { kotlinx.coroutines.delay(5_000); release = null }
    }
    val current = release ?: return
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp).clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.primaryContainer).padding(start = 14.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Blablador ${current.version}" + (if (current.tagline.isNotEmpty()) " — ${current.tagline}" else " is available"),
                style = MaterialTheme.typography.titleSmall)
            Text("You have ${Updates.currentVersion(context)}. Download and open the APK to update.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onPrimaryContainer)
        }
        TextButton(onClick = {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(current.apk ?: current.page)))
        }) { Text("Download") }
        IconButton(onClick = { Updates.dismiss(context, current.version); release = null }) {
            Icon(Icons.Default.Close, "Hide until the next version")
        }
    }
}

/** Cheerful, short and a little potato: a greeting for each part of the day. No commas inside, since the name follows
 *  one. Kept the same as `Greetings` in the Swift app (`ChatView.swift`). */
object Greetings {
    val morning = listOf("Good morning", "Rise and shine", "Rise and spud", "Top of the morning", "Hash brown hour", "Fresh from the field", "Up and sprouting", "Sunshine spud morning", "Breakfast potatoes ready", "Bright and early tater")
    val afternoon = listOf("Good afternoon", "Happy afternoon", "Peak potato hours", "Chips and cheers", "Lunch-powered and ready", "Golden afternoon", "Spud-tacular afternoon", "Afternoon mash-up", "Sunny side of the spud", "Midday fries and smiles")
    val evening = listOf("Good evening", "Lovely evening", "Roast potato o'clock", "Fry friends assemble", "Mashed and mellow", "Golden-fried evening", "Jacket potato weather", "Cozy gratin hour", "Evening spud check", "Dinner's in the oven")
    val night = listOf("Still up", "Night owl spud", "Midnight snack time", "Moonlit mash", "Late-night tater", "Stars and starches", "Couch potato hours", "Midnight fries", "Sleepy spud shift", "Warm chips for night owls")

    fun list(hour: Int): List<String> = when (hour) {
        in 5..11 -> morning
        in 12..17 -> afternoon
        in 18..21 -> evening
        else -> night
    }

    fun now(): String = list(Calendar.getInstance().get(Calendar.HOUR_OF_DAY)).random()
}
