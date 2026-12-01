package de.fz_juelich.blablador.data

import android.content.Context

/** What changed in a version, shown once after an update. */
data class WhatsNewItem(val icon: String, val title: String, val text: String, val tryIt: TryIt? = null) {
    sealed interface TryIt {
        /** A new chat with this text in the composer and the mention chip (not sent). */
        data class Prompt(val text: String, val mention: String?) : TryIt
        data object Panel : TryIt
        data object Permissions : TryIt
        data object Tasks : TryIt
    }
}

object WhatsNew {
    val releases: List<Pair<String, List<WhatsNewItem>>> = listOf(
        "3.16.0" to listOf(
            WhatsNewItem("check", "A security audit of your code",
                "Several Blablador models that check each other look a folder over for vulnerabilities: hunters of " +
                    "different families read each part of the code through one lens at a time, and a finding only counts " +
                    "when two models of other families confirm it from the code itself. It only reads — no file is " +
                    "changed and nothing is run — and the report lands in your chats."),
            WhatsNewItem("terminal", "Every button is now a / command",
                "Type / and the whole + panel is there: /photos, /image a red fox, /web off, /memory on, /skills, " +
                    "/tasks, /permissions, /room, /proteins. The argument is what the panel would have asked for. Only " +
                    "an exact name followed by a space is a command, so \"/etc/hosts is…\" is still a question."),
        ),
        "3.15.4" to listOf(
            WhatsNewItem("photo", "A picture stays a picture",
                "Regenerate, or editing the ask, of a picture, voice or video reply asked a plain text question: " +
                    "the reply no longer knew what had made it. It remembers now, so the same kind of answer is made " +
                    "again with the same request, and the menu says \"Draw it again\"."),
            WhatsNewItem("key", "A saved key is never deleted first",
                "Saving the key emptied the keychain entry before writing the new value, so a write that could not " +
                    "land left no key at all and the app asked for it again. It changes the entry in place now, " +
                    "and keeps the old value if that fails. The key that encrypts your chats had the same flaw, " +
                    "where it would not have asked a question but made everything unreadable."),
        ),
        "3.15.3" to listOf(
            WhatsNewItem("key", "Your key and your chats stay put",
                "3.15.2 could come up with no API key and no chats after an update, though nothing was lost — it " +
                    "simply stopped looking in the keychain it had always used. Only a test run keeps its key in " +
                    "memory now. Your chats were never affected; they are all there."),
        ),
        "3.15.2" to listOf(
            WhatsNewItem("table", "Bold words keep their letters",
                "A table column was measured with the longest plain word, but cells draw a **bold** word wider, so a " +
                    "long tool name in a narrow column was cut in two (\"PWABuilde\" and \"r\"). The width now accounts " +
                    "for bold and code, so a table that is wider than the screen can be swiped without breaking words."),
        ),
        "3.15.1" to listOf(
            WhatsNewItem("groups", "Swarm workers start again",
                "Workers that a swarm or a subagent started all failed with \"No such file or directory\" after the " +
                    "app updated itself: a running bla kept looking for the copy it had been started from, which the " +
                    "update deleted. bla now starts them from a program that is really there. Explore subagents can also " +
                    "search again instead of reading whole files, and still change nothing."),
        ),
        "3.15.0" to listOf(
            WhatsNewItem("terminal", "A swarm on the command line",
                "In bla, /swarm TASK puts a team on it: named workers split the work and a verifier checks it, all " +
                    "talking on one shared board, each on the model its job needs. Run bla swarm in another terminal to " +
                    "watch them side by side. /model now lists every model with its context size to pick with the " +
                    "keyboard or mouse, and Clef opens the decision assistant."),
        ),
        "3.14.0" to listOf(
            WhatsNewItem("calendar", "All your calendars, changed too",
                "Blablador uses the calendars of every account on your phone — Google, Microsoft, CalDAV — with no " +
                    "sign-in of its own. It can now change, move and delete events (one occurrence or the repeats after " +
                    "it), pick the calendar, set alerts and repeats, and find free time. Changes ask first unless you " +
                    "allow them in Permissions."),
        ),
        "3.13.3" to listOf(
            WhatsNewItem("keyboard_return", "Enter sends again",
                "The return key sends your message, as it does on the Mac app and in bla; Shift+Enter starts a new " +
                    "line instead. The on-screen keyboard has no Enter, so there the send button is the way."),
        ),
        "3.13.2" to listOf(
            WhatsNewItem("person", "Your name stays in the greeting",
                "A greeting name that could not be looked up — started offline, or Codebase away — is kept rather than " +
                    "wiped, and looked up again when the app comes back."),
        ),
        "3.13.1" to listOf(
            WhatsNewItem("visibility_off", "A disappearing chat where a chat is started",
                "It is in the drawer beside New chat, rather than the masks in the top bar, where its button left less room for " +
                    "the model name."),
        ),
        "3.13" to listOf(
            WhatsNewItem("answer", "Ask something aside",
                "While a long answer is being written, type /btw and a question that has nothing to do with it. It's answered in " +
                    "a card above the composer, the answer carries on undisturbed, and what was asked aside is kept as a chat of " +
                    "its own."),
            WhatsNewItem("masks", "Chats that leave no trace",
                "The masks in the top bar start a disappearing chat: nothing is saved, nothing in it is remembered, and it can't " +
                    "be found again in the history. Start another chat or close the app and it is gone."),
            WhatsNewItem("flag", "Goals that don't run out of steps",
                "A reply working on a /goal now gets many more steps before it has to answer with what it has — 1000 by " +
                    "default, chosen in Settings.", WhatsNewItem.TryIt.Prompt("/goal ", null)),
        ),
        "3.12" to listOf(
            WhatsNewItem("waveform", "Talk to bla in the Terminal",
                "Type /voice in bla and talk to it: it listens with Whisper, and reads the answer back with Drama 3 while it is " +
                    "still writing. Say \"stop\", or press Esc, to cut it off."),
            WhatsNewItem("send", "bla on Telegram",
                "bla serve --telegram answers in a Telegram chat: send it a message or a voice note from your phone and it works " +
                    "in the folder you started it in. Only the chats you allow, and it asks in the chat before anything that " +
                    "can't be undone."),
        ),
        "3.10" to listOf(
            WhatsNewItem("atom", "Proteins",
                "Fold a sequence with ESMFold2, sample conformations with BioEmu2, design proteins with RFdiffusion3, or design " +
                    "binders with BindCraft and Proteina-Complexa. The job runs on the Jülich GPUs for minutes to hours — close " +
                    "the app and come back. In the + panel: Proteins.",
                WhatsNewItem.TryIt.Panel),
            WhatsNewItem("check", "Checks what came back",
                "A folding job can finish, call itself a success and hand back a structure that no chemistry allows. Every result " +
                    "is measured against the real bonds between residues, and told plainly when it doesn't hold up."),
        ),
        "3.8" to listOf(
            WhatsNewItem("cube", "A place in 3D",
                "Take photos all around a room and get a top-down map after every batch, then a 3D model you can turn with a finger. In the + panel: 3D room."),
            WhatsNewItem("terminal", "bla, an agent in the terminal",
                "On a computer, bla reads and edits files and runs commands for you, asking first. For Mac, Linux, Windows and Raspberry Pi, with the release."),
        ),
        "3.6" to listOf(
            WhatsNewItem("brain", "Choose how hard it thinks",
                "Pick Off, Low, Medium, High or Max for models that think, in the model menu or Settings. Medium is the new default, for quicker answers."),
            WhatsNewItem("queue", "Write while it answers",
                "Send another message while a reply is still coming: it waits above the composer. Steer sends it right away, or remove it."),
            WhatsNewItem("bolt", "Faster long answers",
                "Long replies stream smoothly and use less battery. Thinking shows just its latest line; tap it to read all of it."),
            WhatsNewItem("scroll", "Scroll while it writes",
                "Scroll up to read earlier messages while a reply is written; scroll back down or tap the arrow to follow it again.")
        ),
        "3.5" to listOf(
            WhatsNewItem("waveform", "Talk with Blablador",
                "Tap the waveform button and just talk. Blablador answers out loud in a Drama 3 voice, your cloned voice or the device's voice, and listens again."),
            WhatsNewItem("flag", "Goals",
                "Type /goal and what you want, and Blablador keeps working until it's done or needs you. It checks its results before showing them.",
                WhatsNewItem.TryIt.Prompt("/goal ", null)),
            WhatsNewItem("number", "# for knowledge",
                "Type # to answer from a knowledge base; @ is for tools, skills and connected services."),
            WhatsNewItem("zoom", "Zoom into plots",
                "Pinch or double-tap pictures and Python plots in answers to zoom in."),
        ),
        "3.4" to listOf(
            WhatsNewItem("doc", "Reads Google Docs",
                "Paste a link to a Google Doc, Sheet or Slides shared by link and ask about it. No Google account needed.",
                WhatsNewItem.TryIt.Prompt("Summarise this Google Doc: ", null)),
            WhatsNewItem("export", "Word, Excel and PowerPoint",
                "The doc button under an answer copies it into Google Docs or Word with its formatting, or saves and opens it as a document, a spreadsheet or slides."),
            WhatsNewItem("sparkles", "An example for everything",
                "A new chat shows what Blablador can do, from Python plots to cloned voices. Tap More ideas for others."),
            WhatsNewItem("text", "Cleaner answers",
                "Lists, headings and paragraphs are laid out for easier reading."),
        ),
        "3.3" to listOf(
            WhatsNewItem("checklist", "Plans and follows through",
                "For bigger tasks Blablador writes a plan, ticks off each step and keeps going until it's done. Afterwards it offers to save what it did as a skill.",
                WhatsNewItem.TryIt.Prompt("Plan a weekend trip to Jülich with a budget and a packing list", "plan")),
            WhatsNewItem("schedule", "Works while you're away",
                "Replies keep going when you switch chats, with a notification when they're ready. Schedule prompts to run by themselves.",
                WhatsNewItem.TryIt.Prompt("Every weekday at 8, summarise the top AI news for me", "schedule")),
            WhatsNewItem("calendar", "Your calendar and contacts",
                "Ask what's on tomorrow, add an event or look up a number. Nothing is added without your OK.",
                WhatsNewItem.TryIt.Prompt("What's on my calendar this week?", "device")),
            WhatsNewItem("hand", "You decide what it may do",
                "Allow, Ask or Never for each kind of tool. Every reply shows its tools, time and tokens.",
                WhatsNewItem.TryIt.Permissions),
            WhatsNewItem("at", "Everything one tap away",
                "The + button shows attachments, tools and knowledge at a glance. Type @ to use a tool or skill for one message.",
                WhatsNewItem.TryIt.Panel),
        ),
    )

    private const val SEEN_KEY = "whatsNewSeen"

    /** Compares dotted version numbers numerically ("3.10" is newer than "3.9"). */
    fun compare(a: String, b: String): Int {
        val x = a.split('.').map { it.toIntOrNull() ?: 0 }
        val y = b.split('.').map { it.toIntOrNull() ?: 0 }
        for (i in 0 until maxOf(x.size, y.size)) {
            val c = (x.getOrElse(i) { 0 }).compareTo(y.getOrElse(i) { 0 })
            if (c != 0) return c
        }
        return 0
    }

    /** The newest release notes given what was seen; null when there's nothing new. Fresh installs see nothing. */
    fun unseen(seen: String?, hasChats: Boolean): Pair<String, List<WhatsNewItem>>? {
        val newest = releases.firstOrNull() ?: return null
        if (seen == null) return if (hasChats) newest else null
        return if (compare(seen, newest.first) < 0) newest else null
    }

    private fun prefs(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    fun unseen(context: Context, hasChats: Boolean): Pair<String, List<WhatsNewItem>>? {
        val seen = prefs(context).getString(SEEN_KEY, null)
        if (seen == null && !hasChats) markSeen(context)
        return unseen(seen, hasChats)
    }

    fun markSeen(context: Context) {
        releases.firstOrNull()?.let { prefs(context).edit().putString(SEEN_KEY, it.first).apply() }
    }
}
