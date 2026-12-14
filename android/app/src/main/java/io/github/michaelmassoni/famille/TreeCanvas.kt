package io.github.michaelmassoni.famille

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.vector.PathParser
import io.github.michaelmassoni.famille.core.BoxFill
import io.github.michaelmassoni.famille.core.BoxRole
import io.github.michaelmassoni.famille.core.FoldToggle
import io.github.michaelmassoni.famille.core.PersonBox
import io.github.michaelmassoni.famille.core.TreeLayout
import io.github.michaelmassoni.famille.core.dovePath
import io.github.michaelmassoni.famille.core.sizes
import kotlinx.coroutines.launch

/**
 * Draws a core [TreeLayout]: the whole family around the home person, with fold toggles. Layout
 * units are drawn as dp at zoom 1. Drag to pan, pinch to zoom, tap a box to select that person
 * (the drawing stays put), tap a toggle to fold or open a branch. When the layout changes, the
 * [anchor] person's box stays where it was on screen and the change is animated: boxes in both
 * layouts slide to their new places, the rest fade, and the lines cross-fade. A [centre] request
 * glides someone into the middle.
 */
@Composable
fun TreeCanvas(
    layout: TreeLayout,
    selected: String?,
    anchor: String?,
    centre: Centre?,
    fit: Long,
    photos: Map<String, ImageBitmap>,
    onSelect: (String) -> Unit,
    onToggle: (FoldToggle) -> Unit,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val palette = if (isSystemInDarkTheme()) DarkPalette else LightPalette
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val drawn = remember(layout, measurer) {
        Drawn(layout, measureTexts(layout, measurer), measureToggles(layout, measurer))
    }

    var viewSize by remember { mutableStateOf(IntSize.Zero) }
    // Start a little smaller than desktop size: a phone shows more of the tree that way.
    var scale by remember { mutableFloatStateOf(0.75f * density.density) }
    val minScale = 0.15f * density.density
    val maxScale = 4f * density.density
    val offset = remember { Animatable(Offset.Zero, Offset.VectorConverter) }
    // The layout drawn before this one, to keep the anchor's box still and animate from.
    var previous by remember { mutableStateOf<Drawn?>(null) }
    // How far the change from `previous` has gone, 0 to 1.
    val progress = remember { Animatable(1f) }
    val scope = rememberCoroutineScope()
    // Worked out while composing, so the first frame of a new layout already has its anchor in
    // place: waiting for the effect below would draw one frame at the old offset (a flash of
    // some other part of the tree).
    val change = remember(drawn) {
        val old = previous
        if (old == null || old.layout === layout) {
            null
        } else {
            val before = old.layout.boxes.firstOrNull { it.person == anchor && it.role != BoxRole.GHOST }
            val now = layout.boxes.firstOrNull { it.person == anchor && it.role != BoxRole.GHOST }
            val shift = if (before != null && now != null) {
                Offset((before.x - now.x).toFloat(), (before.y - now.y).toFloat())
            } else {
                Offset.Zero
            }
            Change(old, drawn, shift)
        }
    }

    fun target(b: PersonBox) = Offset(viewSize.width / 2f, viewSize.height / 2f) - Offset(
        (b.x + b.width / 2).toFloat(),
        (b.y + b.height / 2).toFloat(),
    ) * scale

    // Zoom out (no further than half the starting size) so the whole tree fits, centred; when it
    // can't, the home person (or whoever is selected) in the middle at that size.
    suspend fun fitTree() {
        val b = layout.boxes.firstOrNull { it.person == selected && it.role != BoxRole.GHOST }
            ?: layout.boxes.firstOrNull { it.role == BoxRole.HOME }
            ?: return
        val start = 0.75f * density.density
        val margin = 24f
        val want = minOf(
            viewSize.width / (layout.width.toFloat() + 2 * margin),
            viewSize.height / (layout.height.toFloat() + 2 * margin),
        )
        scale = want.coerceIn(start / 2, start)
        if (want >= start / 2) {
            offset.snapTo(
                Offset(
                    (viewSize.width - layout.width.toFloat() * scale) / 2,
                    (viewSize.height - layout.height.toFloat() * scale) / 2,
                ),
            )
        } else {
            offset.snapTo(target(b))
        }
    }

    LaunchedEffect(drawn, viewSize) {
        if (viewSize == IntSize.Zero || previous === drawn) return@LaunchedEffect
        if (previous == null) {
            previous = drawn
            fitTree()
            return@LaunchedEffect
        }
        // Until `previous` is set, drawing adds the shift itself: apply both in the same step.
        progress.snapTo(0f)
        change?.let { offset.snapTo(offset.value + it.shift * scale) }
        previous = drawn
        progress.animateTo(1f, tween(durationMillis = 300, easing = FastOutSlowInEasing))
    }
    // After the effect above, so its keeping the anchor still doesn't undo the fit.
    LaunchedEffect(fit) {
        if (viewSize == IntSize.Zero || fit == 0L) return@LaunchedEffect
        fitTree()
    }
    LaunchedEffect(centre, viewSize) {
        if (viewSize == IntSize.Zero || centre == null) return@LaunchedEffect
        val b = layout.boxes.firstOrNull { it.person == centre.person && it.role != BoxRole.GHOST }
            ?: return@LaunchedEffect
        offset.animateTo(target(b), tween(durationMillis = 350))
    }

    Canvas(
        modifier
            .onSizeChanged { viewSize = it }
            .pointerInput(Unit) {
                detectTransformGestures { centroid, pan, zoom, _ ->
                    val newScale = (scale * zoom).coerceIn(minScale, maxScale)
                    val factor = newScale / scale
                    scale = newScale
                    scope.launch {
                        offset.snapTo(centroid - (centroid - offset.value) * factor + pan)
                    }
                }
            }
            .pointerInput(layout) {
                detectTapGestures { p ->
                    val world = (p - offset.value) / scale
                    // Toggles are small: accept a finger-sized area around them.
                    val slop = 14.dp.toPx() / scale
                    val r = SIZES.toggleSize / 2 + slop
                    val toggle = layout.toggles.firstOrNull { t ->
                        kotlin.math.abs(world.x - t.x) <= r && kotlin.math.abs(world.y - t.y) <= r
                    }
                    if (toggle != null) {
                        onToggle(toggle)
                        return@detectTapGestures
                    }
                    layout.boxes.lastOrNull { b ->
                        world.x >= b.x && world.x <= b.x + b.width &&
                            world.y >= b.y && world.y <= b.y + b.height
                    }?.let { onSelect(it.person) }
                }
            },
    ) {
        drawRect(palette.background)
        // A new layout whose shift the effect above hasn't applied yet is drawn as if it had.
        val pending = change != null && previous !== drawn
        val o = offset.value + if (pending) change!!.shift * scale else Offset.Zero
        val t = when {
            change == null -> 1f
            pending -> 0f
            else -> progress.value
        }
        // The visible part of the tree, in layout units, for skipping off-screen boxes.
        val visible = Rect(-o / scale, Size(size.width, size.height) / scale)
        withTransform({
            translate(o.x, o.y)
            scale(scale, scale, pivot = Offset.Zero)
        }) {
            if (change == null || t >= 1f) {
                drawLayout(drawn, visible, selected, photos, palette)
            } else {
                drawChange(change, t, visible, selected, photos, palette)
            }
        }
    }
}

/** A layout with its text measured, and its boxes and toggles keyed to match them across layouts. */
private class Drawn(
    val layout: TreeLayout,
    val texts: List<BoxTexts>,
    val toggleTexts: List<TextLayoutResult>,
) {
    val boxKeys: List<String> = keys(layout.boxes) { "${it.person}/${it.role}" }
    val toggleKeys: List<String> = keys(layout.toggles) { it.key }
}

/** Each item's key, numbered when it repeats (someone drawn twice) so every key is unique. */
private fun <T> keys(items: List<T>, key: (T) -> String): List<String> {
    val seen = HashMap<String, Int>()
    return items.map {
        val k = key(it)
        val n = (seen[k] ?: 0) + 1
        seen[k] = n
        "$k#$n"
    }
}

/**
 * The change from one drawn layout to the next. [shift] takes a point of the old layout to the
 * new one's coordinates (the anchor's box stays still on screen).
 */
private class Change(val from: Drawn, val to: Drawn, val shift: Offset) {
    /** For each new box, the same box in the old layout, or -1. */
    val boxFrom: IntArray = match(from.boxKeys, to.boxKeys)
    val toggleFrom: IntArray = match(from.toggleKeys, to.toggleKeys)

    /** Old boxes and toggles with no counterpart: they fade out where they were. */
    val boxesGone: List<Int> = gone(from.boxKeys.size, boxFrom)
    val togglesGone: List<Int> = gone(from.toggleKeys.size, toggleFrom)

    private fun match(old: List<String>, new: List<String>): IntArray {
        val index = old.withIndex().associate { it.value to it.index }
        return IntArray(new.size) { index[new[it]] ?: -1 }
    }

    private fun gone(count: Int, matched: IntArray): List<Int> {
        val kept = BooleanArray(count)
        for (i in matched) if (i >= 0) kept[i] = true
        return (0 until count).filter { !kept[it] }
    }
}

private fun boxRect(b: PersonBox, at: Offset = Offset(b.x.toFloat(), b.y.toFloat())) =
    Rect(at, Size(b.width.toFloat(), b.height.toFloat()))

private fun DrawScope.drawLayout(
    d: Drawn,
    visible: Rect,
    selected: String?,
    photos: Map<String, ImageBitmap>,
    palette: Palette,
) {
    val layout = d.layout
    drawLines(layout, palette)
    for ((i, b) in layout.boxes.withIndex()) {
        val r = boxRect(b)
        if (!r.overlaps(visible)) continue
        val isSelected = b.person == selected && b.role != BoxRole.GHOST
        translate(r.left, r.top) {
            drawBox(b, d.texts[i], palette, photos, layout.showPhotos, isSelected)
        }
    }
    for ((i, t) in layout.toggles.withIndex()) {
        val at = Offset(t.x.toFloat(), t.y.toFloat())
        if (!visible.inflate(20f).contains(at)) continue
        drawToggle(t, at, d.toggleTexts[i], palette)
    }
}

/**
 * The layout part way ([t], 0 to 1) through [c]: lines cross-fade, boxes and toggles in both
 * layouts slide from their old places to their new ones, the rest fade out or in.
 */
private fun DrawScope.drawChange(
    c: Change,
    t: Float,
    visible: Rect,
    selected: String?,
    photos: Map<String, ImageBitmap>,
    palette: Palette,
) {
    val old = c.from.layout
    val new = c.to.layout
    translate(-c.shift.x, -c.shift.y) { drawLines(old, palette, 1f - t) }
    drawLines(new, palette, t)

    for (i in c.boxesGone) {
        val b = old.boxes[i]
        val r = boxRect(b).translate(-c.shift)
        if (!r.overlaps(visible)) continue
        faded(1f - t, r) {
            val isSelected = b.person == selected && b.role != BoxRole.GHOST
            translate(r.left, r.top) {
                drawBox(b, c.from.texts[i], palette, photos, old.showPhotos, isSelected)
            }
        }
    }
    for ((i, b) in new.boxes.withIndex()) {
        val j = c.boxFrom[i]
        val r = if (j < 0) {
            boxRect(b)
        } else {
            val o = old.boxes[j]
            boxRect(b, lerp(Offset(o.x.toFloat(), o.y.toFloat()) - c.shift, Offset(b.x.toFloat(), b.y.toFloat()), t))
        }
        if (!r.overlaps(visible)) continue
        faded(if (j < 0) t else 1f, r) {
            val isSelected = b.person == selected && b.role != BoxRole.GHOST
            translate(r.left, r.top) {
                drawBox(b, c.to.texts[i], palette, photos, new.showPhotos, isSelected)
            }
        }
    }

    val near = visible.inflate(20f)
    for (i in c.togglesGone) {
        val g = old.toggles[i]
        val at = Offset(g.x.toFloat(), g.y.toFloat()) - c.shift
        if (!near.contains(at)) continue
        faded(1f - t, Rect(at, 40f)) { drawToggle(g, at, c.from.toggleTexts[i], palette) }
    }
    for ((i, g) in new.toggles.withIndex()) {
        val j = c.toggleFrom[i]
        val to = Offset(g.x.toFloat(), g.y.toFloat())
        val at = if (j < 0) {
            to
        } else {
            val o = old.toggles[j]
            lerp(Offset(o.x.toFloat(), o.y.toFloat()) - c.shift, to, t)
        }
        if (!near.contains(at)) continue
        faded(if (j < 0) t else 1f, Rect(at, 40f)) { drawToggle(g, at, c.to.toggleTexts[i], palette) }
    }
}

/** Draws [block] at [alpha] as one layer, so a box's fill doesn't show through its border. */
private inline fun DrawScope.faded(alpha: Float, bounds: Rect, block: DrawScope.() -> Unit) {
    if (alpha <= 0f) return
    if (alpha >= 1f) {
        block()
        return
    }
    // A little room for a photo's dove badge and the border's stroke.
    drawIntoCanvas { it.saveLayer(bounds.inflate(8f), Paint().apply { this.alpha = alpha }) }
    block()
    drawIntoCanvas { it.restore() }
}

// ---- Colours (the desktop's palettes, desktop/src/canvas.rs) ----------------------------------

data class Palette(
    val dark: Boolean,
    val background: Color,
    val text: Color,
    val dim: Color,
    val line: Color,
    val border: Color,
    val accent: Color,
)

private val LightPalette = Palette(
    dark = false,
    background = Color(0xFFFAFAFA),
    text = Color(0xFF1A1A1A),
    dim = Color(0xFF5E5E5E),
    line = Color(0xFF7A7A7A),
    border = Color(0xFF9A9A9A),
    accent = Color(0xFF1C71D8),
)

private val DarkPalette = Palette(
    dark = true,
    background = Color(0xFF242424),
    text = Color(0xFFF0F0F0),
    dim = Color(0xFFB0B0B0),
    line = Color(0xFF8A8A8A),
    border = Color(0xFF6A6A6A),
    accent = Color(0xFF78AEED),
)

private fun rgb(hex: UInt) = Color(0xFF000000.toInt() or hex.toInt())

private fun boxFill(b: PersonBox, p: Palette): Color {
    val fill = if (!p.dark) b.lightRgb else when (val f = b.fill) {
        BoxFill.Female -> 0x4d3440u
        BoxFill.Male -> 0x2f3d50u
        BoxFill.OtherGender -> 0x3f3552u
        BoxFill.UnknownGender, BoxFill.Plain -> 0x3a3a3au
        BoxFill.Living -> 0x2f4630u
        BoxFill.Deceased -> 0x403d39u
        is BoxFill.Label -> f.rgb
    }
    return rgb(fill)
}

// ---- Drawing -----------------------------------------------------------------------------------

private val SIZES = sizes()

private fun DrawScope.drawLines(layout: TreeLayout, p: Palette, fade: Float = 1f) {
    if (fade <= 0f) return
    for (line in layout.lines) {
        if (line.points.size < 2) continue
        // The core decides how each kind of line looks (layout.md).
        val dash = line.dash.takeIf { it.isNotEmpty() }?.map { it.toFloat() }?.toFloatArray()
        val width = line.width.toFloat()
        val alpha = line.opacity.toFloat() * fade
        val path = Path().apply {
            moveTo(line.points[0].x.toFloat(), line.points[0].y.toFloat())
            for (pt in line.points.drop(1)) lineTo(pt.x.toFloat(), pt.y.toFloat())
        }
        drawPath(
            path,
            p.line.copy(alpha = alpha),
            style = Stroke(
                width = width,
                cap = StrokeCap.Square,
                join = StrokeJoin.Miter,
                pathEffect = dash?.let { PathEffect.dashPathEffect(it) },
            ),
        )
    }
}

/** A box's text, measured once per layout: two name lines, years, label, and initials. */
private class BoxTexts(val lines: List<TextLayoutResult?>, val initials: TextLayoutResult?)

private const val NAME_SIZE = 13.5f
private const val SMALL_SIZE = 11.5f

/**
 * Text is measured at density 1 and font scale 1, so one text pixel is one layout unit and the
 * canvas transform scales it: boxes have a fixed size, like on the desktop.
 */
private val UNIT = Density(1f, 1f)

private fun measureTexts(layout: TreeLayout, m: TextMeasurer): List<BoxTexts> {
    fun measure(t: String, size: Float, bold: Boolean, italic: Boolean, width: Int): TextLayoutResult? {
        if (t.isEmpty()) return null
        return m.measure(
            t,
            TextStyle(
                fontSize = size.sp,
                fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal,
                fontStyle = if (italic) FontStyle.Italic else FontStyle.Normal,
                textAlign = TextAlign.Center,
            ),
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            softWrap = false,
            constraints = Constraints.fixedWidth(width.coerceAtLeast(1)),
            density = UNIT,
        )
    }
    return layout.boxes.map { b ->
        val w = (b.width - 12).toInt()
        // Names leave room for the dove in the corner (the core says how much).
        val nw = b.textWidth.toInt()
        BoxTexts(
            lines = listOf(
                // Unnamed people's lines say who they are ("Ann Smith’s mother"): a hint, in italics.
                measure(b.nameLines.getOrElse(0) { "" }, NAME_SIZE, !b.unnamed, b.unnamed, nw),
                measure(b.nameLines.getOrElse(1) { "" }, NAME_SIZE, !b.unnamed, b.unnamed, nw),
                measure(b.years, SMALL_SIZE, false, false, w),
                measure(b.label, SMALL_SIZE, false, true, w),
            ),
            initials = if (layout.showPhotos) {
                measure(b.initials, 18f, true, false, SIZES.photoSize.toInt())
            } else {
                null
            },
        )
    }
}

private fun DrawScope.drawBox(
    b: PersonBox,
    texts: BoxTexts,
    p: Palette,
    photos: Map<String, ImageBitmap>,
    showPhotos: Boolean,
    selected: Boolean,
) {
    val w = b.width.toFloat()
    val h = b.height.toFloat()
    drawRoundRect(boxFill(b, p), size = Size(w, h), cornerRadius = CornerRadius(8f))
    // The selected box is outlined in the accent colour, the home person's more heavily.
    val (border, bw) = when {
        selected -> p.accent to 3f
        b.role == BoxRole.HOME -> p.text to 2f
        else -> p.border to 1f
    }
    drawRoundRect(
        border,
        topLeft = Offset(bw / 2, bw / 2),
        size = Size(w - bw, h - bw),
        cornerRadius = CornerRadius(8f - bw / 2),
        style = Stroke(bw),
    )

    val text = if (b.fill is BoxFill.Label) rgb(0x1a1a1au) else p.text
    var y = 8f
    if (showPhotos) {
        drawPhoto(b, p, photos, texts.initials)
        y += SIZES.photoSpace.toFloat()
    }
    val colours = listOf(text, text, text, p.dim)
    val sizes = listOf(NAME_SIZE, NAME_SIZE, SMALL_SIZE, SMALL_SIZE)
    for (i in 0 until 4) {
        texts.lines[i]?.let { drawText(it, colours[i], topLeft = Offset((w - it.size.width) / 2, y)) }
        y += sizes[i] + 5f
    }
    // Deceased people get a dove: in the corner, or as a badge on the photo (layout.md).
    b.dove?.let { d ->
        val size = SIZES.doveSize.toFloat()
        val x = (d.x - b.x).toFloat()
        val top = (d.y - b.y).toFloat()
        if (d.badge) {
            val c = Offset(x + size / 2, top + size / 2)
            drawCircle(boxFill(b, p), radius = size / 2 + 3, center = c)
            drawCircle(p.border, radius = size / 2 + 3, center = c, style = Stroke(1f))
        }
        translate(x, top) {
            withTransform({ scale(size / 24f, size / 24f, pivot = Offset.Zero) }) {
                drawPath(DOVE, p.dim)
            }
        }
    }
}

/** The core's dove, in a 24 × 24 square. */
private val DOVE: Path = PathParser().parsePathString(dovePath()).toPath()

/** Each toggle's text, measured once per layout. */
private fun measureToggles(layout: TreeLayout, m: TextMeasurer): List<TextLayoutResult> =
    layout.toggles.map { t ->
        m.measure(
            t.text,
            TextStyle(fontSize = 10.sp, fontWeight = FontWeight.Bold),
            maxLines = 1,
            softWrap = false,
            density = UNIT,
        )
    }

/**
 * A fold toggle: a pill `toggleSize` high (wider for "+12"), outlined when open, filled with
 * the accent colour when folded so hidden branches stand out.
 */
private fun DrawScope.drawToggle(t: FoldToggle, at: Offset, text: TextLayoutResult, p: Palette) {
    val h = SIZES.toggleSize.toFloat()
    val w = maxOf(h, text.size.width + 8f)
    val topLeft = Offset(at.x - w / 2, at.y - h / 2)
    val radius = CornerRadius(h / 2)
    drawRoundRect(if (t.open) p.background else p.accent, topLeft, Size(w, h), radius)
    drawRoundRect(if (t.open) p.line else p.accent, topLeft, Size(w, h), radius, style = Stroke(1f))
    drawText(
        text,
        if (t.open) p.text else Color.White,
        topLeft = Offset(at.x - text.size.width / 2f, at.y - text.size.height / 2f),
    )
}

/** The round photo at the top of a box, or the person's initials when there is none. */
private fun DrawScope.drawPhoto(
    b: PersonBox,
    p: Palette,
    photos: Map<String, ImageBitmap>,
    initials: TextLayoutResult?,
) {
    val size = SIZES.photoSize.toFloat()
    val left = ((b.width - SIZES.photoSize) / 2).toFloat()
    val top = 8f
    val circle = Path().apply { addOval(Rect(left, top, left + size, top + size)) }
    val image = b.photo?.let { photos[it] }
    if (image != null) {
        // Cover the circle, cropping the longer side.
        val scale = maxOf(size / image.width, size / image.height)
        val iw = image.width * scale
        val ih = image.height * scale
        clipPath(circle) {
            drawImage(
                image,
                dstOffset = IntOffset((left + (size - iw) / 2).toInt(), (top + (size - ih) / 2).toInt()),
                dstSize = IntSize(iw.toInt(), ih.toInt()),
            )
        }
        return
    }
    drawPath(circle, Color.White.copy(alpha = if (p.dark) 0.12f else 0.6f))
    val t = initials ?: return
    drawText(
        t,
        if (p.dark) rgb(0xd0d0d0u) else rgb(0x555555u),
        topLeft = Offset(left, top + (size - t.size.height) / 2),
    )
}
