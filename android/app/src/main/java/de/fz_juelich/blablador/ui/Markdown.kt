package de.fz_juelich.blablador.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.pow

private sealed interface Block {
    data class Text(val body: String) : Block
    data class Code(val language: String, val body: String) : Block
    /** Text with maths, typeset with KaTeX. */
    data class Math(val body: String) : Block
    /** A finished mermaid, html or svg block, shown rendered. */
    data class Artifact(val language: String, val body: String) : Block
    data class Table(val header: List<String>, val alignments: List<TextAlign>, val rows: List<List<String>>) : Block
}

private fun cells(line: String): List<String> {
    var row = line.trim()
    if (row.startsWith("|")) row = row.drop(1)
    if (row.endsWith("|") && !row.endsWith("\\|")) row = row.dropLast(1)
    val cells = mutableListOf<String>()
    val current = StringBuilder()
    var previous = ' '
    for (c in row) {
        if (c == '|' && previous != '\\') { cells += current.toString(); current.clear() } else current.append(c)
        previous = c
    }
    cells += current.toString()
    return cells.map { it.replace("\\|", "|").trim() }
}

private val separatorPattern = Regex("""^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$""")

private fun separator(line: String): List<TextAlign>? {
    val trimmed = line.trim()
    if (!trimmed.contains("-") || !separatorPattern.matches(trimmed)) return null
    return cells(trimmed).map {
        when {
            it.startsWith(":") && it.endsWith(":") -> TextAlign.Center
            it.endsWith(":") -> TextAlign.End
            else -> TextAlign.Start
        }
    }
}

private fun parse(text: String): List<Block> {
    val result = mutableListOf<Block>()
    val buffer = mutableListOf<String>()
    var inCode = false
    var language = ""
    fun flush(closed: Boolean = false) {
        if (buffer.isEmpty()) return
        val joined = buffer.joinToString("\n")
        val kind = language.lowercase().trim()
        result += when {
            inCode && closed && kind in setOf("mermaid", "html", "svg") -> Block.Artifact(kind, joined)
            inCode -> Block.Code(language, joined)
            MathDetection.hasInlineMath(joined) -> Block.Math(joined)
            else -> Block.Text(joined)
        }
        buffer.clear()
    }
    val lines = text.split("\n")
    var index = 0
    while (index < lines.size) {
        val line = lines[index]
        val trimmed = line.trim()
        val mathEnd = if (!inCode && (trimmed.startsWith("$$") || trimmed.startsWith("\\["))) displayMathEnd(lines, index) else null
        if (trimmed.startsWith("```")) {
            flush(closed = inCode)
            if (!inCode) language = trimmed.drop(3)
            inCode = !inCode
        } else if (mathEnd != null) {
            // Display maths, one or more lines, up to the closing $$ or \].
            flush()
            result += Block.Math(lines.subList(index, mathEnd + 1).joinToString("\n"))
            index = mathEnd + 1
            continue
        } else if (!inCode && trimmed.contains("|") && index + 1 < lines.size && separator(lines[index + 1]) != null) {
            flush()
            val alignments = separator(lines[index + 1])!!
            val header = cells(trimmed)
            val rows = mutableListOf<List<String>>()
            index += 2
            while (index < lines.size && lines[index].contains("|") && lines[index].isNotBlank()) {
                rows += cells(lines[index]); index++
            }
            val columns = maxOf(header.size, alignments.size)
            fun pad(row: List<String>) = (row + List(columns) { "" }).take(columns)
            result += Block.Table(pad(header), (alignments + List(columns) { TextAlign.Start }).take(columns), rows.map(::pad))
            continue
        } else buffer += line
        index++
    }
    flush()
    return result
}

/** Index of the line that closes display maths opened on [start], or null while it's still being written. */
private fun displayMathEnd(lines: List<String>, start: Int): Int? {
    val first = lines[start].trim()
    val close = if (first.startsWith("$$")) "$$" else "\\]"
    if (first.length > 2 && first.drop(2).contains(close)) return start
    for (index in start + 1 until lines.size) if (lines[index].contains(close)) return index
    return null
}

/** Inline Markdown: **bold**, *italic*, `code`, ~~strike~~ and [links](url). */
fun inline(text: String, codeBackground: androidx.compose.ui.graphics.Color): AnnotatedString = buildAnnotatedString {
    val pattern = Regex("""\*\*(.+?)\*\*|__(.+?)__|(?<![*\w])\*(?!\s)(.+?)(?<!\s)\*(?!\*)|`([^`]+)`|~~(.+?)~~|\[([^\]]+)]\(([^)\s]+)\)|[ \t]?((?:\[\d+])+)(?!\()""")
    var last = 0
    for (match in pattern.findAll(text)) {
        append(text.substring(last, match.range.first))
        val g = match.groupValues
        when {
            g[1].isNotEmpty() || g[2].isNotEmpty() -> withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(inline(g[1].ifEmpty { g[2] }, codeBackground)) }
            g[3].isNotEmpty() -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { append(inline(g[3], codeBackground)) }
            g[4].isNotEmpty() -> withStyle(SpanStyle(fontFamily = FontFamily.Monospace, background = codeBackground)) { append(g[4]) }
            g[5].isNotEmpty() -> withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { append(g[5]) }
            g[6].isNotEmpty() && !isSafeLink(g[7]) -> append(g[6])
            g[6].isNotEmpty() -> withLink(androidx.compose.ui.text.LinkAnnotation.Url(g[7],
                androidx.compose.ui.text.TextLinkStyles(SpanStyle(color = Brand.blue)))) { append(g[6]) }
            // " [27][29][30]" becomes one small raised mark "[27,29,30]".
            g[8].isNotEmpty() -> withStyle(SpanStyle(fontSize = 10.sp, fontWeight = FontWeight.Medium, color = androidx.compose.ui.graphics.Color.Gray,
                baselineShift = androidx.compose.ui.text.style.BaselineShift.Superscript)) { append(citationMark(g[8])) }
        }
        last = match.range.last + 1
    }
    append(text.substring(last))
}

@Composable
fun MarkdownText(text: String, modifier: Modifier = Modifier) {
    val blocks = remember(text) { parse(text) }
    val codeBackground = MaterialTheme.colorScheme.surfaceVariant
    SelectionContainer(modifier) {
        // About 680 dp wide at most (scaled with the text size), so lines stay readable on tablets.
        Column(Modifier.widthIn(max = (680 * androidx.compose.ui.platform.LocalDensity.current.fontScale).dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            // Each block is its own keyed piece taking plain text, so while a reply streams only the block still
            // being written is composed again; finished ones are skipped.
            blocks.forEachIndexed { index, block ->
                key(index) {
                    when (block) {
                        is Block.Text -> TextBlock(block.body, codeBackground)
                        is Block.Code -> CodeBlock(block.language, block.body)
                        is Block.Math -> WebBlock(WebBlockKind.Markdown, block.body)
                        is Block.Artifact -> ArtifactBlock(block.language, block.body)
                        is Block.Table -> MarkdownTable(block, codeBackground)
                    }
                }
            }
        }
    }
}

/** "[27][29][30]" → "[27,29,30]". */
internal fun citationMark(run: String) = "[" + Regex("""\d+""").findAll(run).joinToString(",") { it.value } + "]"

/** A piece of a text block: split at blank lines, headings and rules. */
internal sealed interface Part {
    data class Heading(val level: Int, val text: String) : Part
    data class Paragraph(val text: String) : Part
    data class Quote(val text: String) : Part
    data object Rule : Part
    data class ListItem(val marker: String, val text: String, val depth: Int)
    data class Items(val items: List<ListItem>) : Part
}

internal fun parts(body: String): List<Part> {
    val result = mutableListOf<Part>()
    val paragraph = mutableListOf<String>()
    val quote = mutableListOf<String>()
    val items = mutableListOf<Part.ListItem>()
    fun flushList() { if (items.isNotEmpty()) { result += Part.Items(items.toList()); items.clear() } }
    fun flush() {
        if (paragraph.isNotEmpty()) { result += Part.Paragraph(paragraph.joinToString("\n")); paragraph.clear() }
        if (quote.isNotEmpty()) { result += Part.Quote(quote.joinToString("\n")); quote.clear() }
    }
    for (line in body.split("\n")) {
        val trimmed = line.trim()
        val heading = Regex("""^(#{1,6})\s+(.*)$""").find(trimmed)
        val item = Regex("""^([-*+•]|\d+[.)])\s+(.*)$""").find(trimmed)
        val boldLine = Regex("""^\*\*([^*]{1,80})\*\*:?$""").find(trimmed)
        val indent = line.takeWhile { it == ' ' }.length
        // Blank lines between items keep the list together; an indented line continues the previous item.
        if (trimmed.isEmpty() && items.isNotEmpty()) continue
        if (items.isNotEmpty() && item == null && indent >= 2 && !trimmed.startsWith("#") && !trimmed.startsWith(">")) {
            val last = items.removeAt(items.size - 1)
            items += last.copy(text = last.text + " " + trimmed)
            continue
        }
        if (item == null) flushList()
        when {
            trimmed.isEmpty() -> flush()
            Regex("""^(-{3,}|\*{3,}|_{3,})$""").matches(trimmed) -> { flush(); result += Part.Rule }
            item != null -> {
                flush()
                val marker = item.groupValues[1].let { if (it.first().isDigit()) it.dropLast(1) + "." else "•" }
                items += Part.ListItem(marker, item.groupValues[2], minOf(indent / 2, 4))
            }
            boldLine != null -> { flush(); result += Part.Heading(4, boldLine.groupValues[1].trimEnd(':')) }
            heading != null -> { flush(); result += Part.Heading(heading.groupValues[1].length, heading.groupValues[2]) }
            trimmed.startsWith(">") -> {
                if (paragraph.isNotEmpty()) { result += Part.Paragraph(paragraph.joinToString("\n")); paragraph.clear() }
                quote += trimmed.removePrefix(">").trimStart()
            }
            else -> {
                if (quote.isNotEmpty()) { result += Part.Quote(quote.joinToString("\n")); quote.clear() }
                paragraph += line
            }
        }
    }
    flush()
    flushList()
    return result
}

@Composable
private fun TextBlock(body: String, codeBackground: androidx.compose.ui.graphics.Color) {
    val parts = remember(body) { parts(body) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        parts.forEachIndexed { index, part -> key(index) { PartView(part, codeBackground) } }
    }
}

@Composable
private fun PartView(part: Part, codeBackground: androidx.compose.ui.graphics.Color) {
    val body = MaterialTheme.typography.bodyLarge.let { it.copy(lineHeight = (it.lineHeight.value + 3).sp) }
    when (part) {
        is Part.Heading -> Text(remember(part.text, codeBackground) { inline(part.text, codeBackground) },
            style = when (part.level) {
                1 -> MaterialTheme.typography.titleLarge.copy(fontWeight = FontWeight.Bold)
                2 -> MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold, fontSize = 19.sp)
                3 -> MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold)
                else -> MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold)
            },
            modifier = Modifier.padding(top = if (part.level <= 2) 12.dp else 8.dp))
        is Part.Items -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (item in part.items) androidx.compose.foundation.layout.Row(Modifier.padding(start = (20 * item.depth).dp)) {
                // The marker has its own column, so wrapped lines hang under the text.
                Text(item.marker, style = body, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End,
                    modifier = Modifier.widthIn(min = if (item.marker == "•") 10.dp else 20.dp))
                Text(remember(item.text, codeBackground) { inline(item.text, codeBackground) }, style = body, modifier = Modifier.padding(start = 8.dp))
            }
        }
        is Part.Paragraph -> Text(remember(part.text, codeBackground) { paragraphs(part.text, codeBackground) }, style = body)
        is Part.Quote -> androidx.compose.foundation.layout.Row(Modifier.height(androidx.compose.foundation.layout.IntrinsicSize.Min)) {
            androidx.compose.foundation.layout.Box(Modifier.width(3.dp).fillMaxHeight().background(Brand.gradient))
            Text(remember(part.text, codeBackground) { paragraphs(part.text, codeBackground) }, style = body, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 10.dp))
        }
        Part.Rule -> androidx.compose.material3.HorizontalDivider(Modifier.padding(vertical = 6.dp))
    }
}

private fun paragraphs(body: String, codeBackground: androidx.compose.ui.graphics.Color): AnnotatedString = buildAnnotatedString {
    val lines = body.split("\n").filter { it.isNotBlank() }
    lines.forEachIndexed { index, raw ->
        if (index > 0) append("\n")
        val trimmed = raw.trim()
        val heading = Regex("""^(#{1,6})\s+""").find(trimmed)
        val bullet = Regex("""^([-*+]|\d+\.)\s+""").find(trimmed)
        when {
            heading != null -> withStyle(SpanStyle(fontWeight = FontWeight.Bold, fontSize = if (heading.groupValues[1].length <= 2) 20.sp else 17.sp)) {
                append(inline(trimmed.substring(heading.range.last + 1), codeBackground))
            }
            bullet != null -> {
                val marker = bullet.groupValues[1]
                val indent = "    ".repeat(raw.takeWhile { it == ' ' }.length / 2)
                withStyle(SpanStyle(color = androidx.compose.ui.graphics.Color.Gray)) { append(indent + (if (marker.first().isDigit()) marker else "•") + " ") }
                append(inline(trimmed.substring(bullet.range.last + 1), codeBackground))
            }
            else -> append(inline(trimmed, codeBackground))
        }
    }
}

@Composable
private fun CodeBlock(language: String, code: String) {
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
    ) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(language.ifEmpty { "code" }, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f))
            CodeActions(language, code)
        }
        Text(code, fontFamily = FontFamily.Monospace, fontSize = 13.sp,
            modifier = Modifier.horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, bottom = 12.dp))
    }
}

@Composable
private fun MarkdownTable(table: Block.Table, codeBackground: androidx.compose.ui.graphics.Color) {
    val border = MaterialTheme.colorScheme.outlineVariant
    // Columns share the room the reply has instead of taking their natural width, so that a long cell cannot
    // push the last columns off the screen.
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        // The widest word of a column, measured in the font the cells are drawn in: a column narrower than that
        // breaks the word in two.
        val measurer = rememberTextMeasurer()
        val style = MaterialTheme.typography.bodyMedium
        val density = LocalDensity.current
        val wordWidths: List<Float> = remember(table, style, density) {
            table.header.indices.map { column ->
                fun width(text: String, bold: Boolean = false, code: Boolean = false): Float =
                    measurer.measure(text, style.copy(
                        fontWeight = if (bold) FontWeight.SemiBold else null,
                        fontFamily = if (code) FontFamily.Monospace else null,
                    ), density = density).size.width.toFloat()
                // The header is semibold, so its words measure a little wider.
                val header = measuredWordWidth(listOf(table.header[column])) { width(it, true) }
                // So is a word a cell marks **bold**, and a `code` word is drawn monospaced, which is wider:
                // measured at the plain weight the column came out too narrow and the word broke in two.
                val cells = table.rows.map { row ->
                    val cell = row[column]
                    val bold = boldWords(cell)
                    val code = codeWords(cell)
                    plainCell(cell).split(Regex("\\s+")).filter { it.isNotEmpty() }
                        .maxOfOrNull { word ->
                            when {
                                code.contains(word) -> width(word, code = true)
                                bold.contains(word) -> width(word, true)
                                else -> width(word)
                            }
                        } ?: 0f
                }.maxOrNull() ?: 0f
                maxOf(header, cells)
            }
        }
        val widths = remember(table, maxWidth, wordWidths) {
            columnWidths(table.header, table.rows, maxWidth.value) { wordWidths[it] }
        }
        val overflowing = widths.sum() > maxWidth.value + 1
        // The fade belongs to the view the table is seen through, not to the table itself, or it would sit at the
        // far end of the scroll.
        Box(Modifier.then(if (overflowing) Modifier.fadeRightEdge() else Modifier)) {
            Column(
                Modifier.horizontalScroll(rememberScrollState())
                    .clip(RoundedCornerShape(10.dp)).border(1.dp, border, RoundedCornerShape(10.dp))
            ) {
                TableRow(table.header, table.alignments, widths, codeBackground, header = true)
                table.rows.forEach {
                    HorizontalDivider(color = border)
                    TableRow(it, table.alignments, widths, codeBackground, header = false)
                }
            }
        }
    }
}

/** Fades the right edge of a table that continues sideways, so it is plain that it can be scrolled. */
private fun Modifier.fadeRightEdge() = drawWithContent {
    drawContent()
    val fade = 24.dp.toPx()
    if (size.width > fade) {
        drawRect(
            brush = Brush.horizontalGradient(
                colors = listOf(Color.Transparent, Color.Black),
                startX = size.width - fade,
                endX = size.width,
            ),
            size = Size(fade, size.height),
            topLeft = Offset(size.width - fade, 0f),
            blendMode = BlendMode.DstIn,
        )
    }
}

/**
 * How wide each column is in a table [width] points wide: by how much text the column holds, so a column of short
 * values stays narrow and the one with sentences in it gets the room. Every column gets [FLOOR] at least and the
 * table fits, unless there are too many columns for that and it scrolls instead.
 */
internal fun columnWidths(
    header: List<String>,
    rows: List<List<String>>,
    width: Float,
    /** How wide the longest word in a cell is drawn, per column. */
    wordWidths: (column: Int) -> Float = { 0f },
): List<Float> {
    val count = maxOf(header.size, 1)
    // A cell has 10 points of padding on either side, and a column narrower than its longest word breaks that
    // word in two ("Registrati / on fee"): no column is narrower than that.
    val floors = (0 until count).map { column -> maxOf(FLOOR, wordWidths(column) + 2 * CELL_PADDING) }
    val weights = (0 until count).map { column ->
        val longest = (listOf(header[column]) + rows.map { it[column] }).maxOf { it.length }
        minOf(60f, maxOf(4f, longest.toFloat().pow(0.7f)))
    }
    if (count == 1) return listOf(maxOf(width, floors[0]))
    val ceiling = maxOf(floors.max(), width * 0.6f)
    val widths = FloatArray(count)
    var open = (0 until count).toMutableList()
    var left = maxOf(width, floors.sum())
    while (open.isNotEmpty()) {
        val total = open.sumOf { weights[it].toDouble() }.toFloat()
        val done = mutableListOf<Int>()
        for (column in open) {
            val share = left * weights[column] / total
            if (share < floors[column]) { widths[column] = floors[column]; done += column }
            else if (share > ceiling) { widths[column] = ceiling; done += column }
        }
        if (done.isEmpty()) {
            for (column in open) widths[column] = left * weights[column] / total
            return widths.toList()
        }
        for (column in done) left -= widths[column]
        open = open.filterNot { it in done }.toMutableList()
        // What is left would give some column less than its own minimum again: stop here, and the table is wider
        // than the room it has, so it scrolls.
        if (left < open.sumOf { floors[it].toDouble() }) {
            for (column in open) widths[column] = floors[column]
            return widths.toList()
        }
    }
    return widths.toList()
}

/** What a column's cells are padded by on each side, inside the width [columnWidths] gives it. */
internal const val CELL_PADDING = 10f

/** A column narrower than this holds one letter per line, and wider than any word is still one word a line. */
internal const val FLOOR = 76f

/** The widest word in these cells, as [width] measures it. */
internal fun measuredWordWidth(cells: List<String>, width: (String) -> Float): Float =
    cells.flatMap { plainCell(it).split(Regex("\\s+")) }
        .filter { it.isNotEmpty() }
        .maxOfOrNull(width) ?: 0f

/** The words a cell marks semibold with `**…**` or `__…__`, as [plainCell] leaves them. */
internal fun boldWords(cell: String): Set<String> =
    Regex("""\*\*(.+?)\*\*|__(.+?)__""").findAll(cell)
        .flatMap { plainCell(it.groupValues[1].ifEmpty { it.groupValues[2] }).split(Regex("\\s+")) }
        .filter { it.isNotEmpty() }
        .toSet()

/** The words a cell sets in code with backticks, which Compose draws monospaced and wider. */
internal fun codeWords(cell: String): Set<String> =
    Regex("""`([^`]+)`""").findAll(cell)
        .flatMap { it.groupValues[1].split(Regex("\\s+")) }
        .filter { it.isNotEmpty() }
        .toSet()

/** A cell without the markdown around it, so a marker is not counted as part of a word. */
internal fun plainCell(cell: String): String =
    cell.replace(Regex("""<br\s*/?>""", RegexOption.IGNORE_CASE), " ")
        .replace(Regex("""[*_`~#]"""), "")
        .replace(Regex("""\]\([^)]*\)"""), "]")

@Composable
private fun TableRow(cells: List<String>, alignments: List<TextAlign>, widths: List<Float>, codeBackground: androidx.compose.ui.graphics.Color, header: Boolean) {
    Row(
        Modifier.height(IntrinsicSize.Min).fillMaxWidth()
            .then(if (header) Modifier.background(MaterialTheme.colorScheme.surfaceVariant) else Modifier)
    ) {
        cells.forEachIndexed { column, cell ->
            Text(
                inline(cell.replace(Regex("""<br\s*/?>""", RegexOption.IGNORE_CASE), "\n"), codeBackground),
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = if (header) FontWeight.SemiBold else null,
                textAlign = alignments[column],
                modifier = Modifier.width(widths[column].dp).padding(horizontal = 10.dp, vertical = 7.dp),
            )
        }
    }
}


/** Links from model output open only on the web or as email; other schemes (tel:, sms:, content:…) stay plain text. */
internal fun isSafeLink(url: String) = url.trim().substringBefore(':').lowercase() in setOf("http", "https", "mailto")
