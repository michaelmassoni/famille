package io.github.michaelmassoni.famille

import androidx.compose.animation.core.Animatable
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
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
 * [anchor] person's box stays where it was on screen; a [centre] request glides someone into
 * the middle.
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
    val texts = remember(layout, measurer) { measureTexts(layout, measurer) }
    val toggleTexts = remember(layout, measurer) { measureToggles(layout, measurer) }

    var viewSize by remember { mutableStateOf(IntSize.Zero) }
    // Start a little smaller than desktop size: a phone shows more of the tree that way.
    var scale by remember { mutableFloatStateOf(0.75f * density.density) }
    val minScale = 0.15f * density.density
    val maxScale = 4f * density.density
    val offset = remember { Animatable(Offset.Zero, Offset.VectorConverter) }
    // The layout drawn before this one, to keep the anchor's box still.
    var previous by remember { mutableStateOf<TreeLayout?>(null) }
    val scope = rememberCoroutineScope()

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

    LaunchedEffect(layout, viewSize) {
        if (viewSize == IntSize.Zero) return@LaunchedEffect
        val old = previous
        previous = layout
        if (old == null) {
            fitTree()
            return@LaunchedEffect
        }
        val before = old.boxes.firstOrNull { it.person == anchor && it.role != BoxRole.GHOST }
        val now = layout.boxes.firstOrNull { it.person == anchor && it.role != BoxRole.GHOST }
        if (before != null && now != null && old !== layout) {
            offset.snapTo(offset.value + Offset((before.x - now.x).toFloat(), (before.y - now.y).toFloat()) * scale)
        }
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
        val o = offset.value
        // The visible part of the tree, in layout units, for skipping off-screen boxes.
        val visible = Rect(-o / scale, Size(size.width, size.height) / scale)
        withTransform({
            translate(o.x, o.y)
            scale(scale, scale, pivot = Offset.Zero)
        }) {
            drawLines(layout, palette)
            for ((i, b) in layout.boxes.withIndex()) {
                val r = Rect(
                    b.x.toFloat(), b.y.toFloat(),
                    (b.x + b.width).toFloat(), (b.y + b.height).toFloat(),
                )
                if (!r.overlaps(visible)) continue
                val isSelected = b.person == selected && b.role != BoxRole.GHOST
                translate(r.left, r.top) {
                    drawBox(b, texts[i], palette, photos, layout.showPhotos, isSelected)
                }
            }
            for ((i, t) in layout.toggles.withIndex()) {
                if (!visible.inflate(20f).contains(Offset(t.x.toFloat(), t.y.toFloat()))) continue
                drawToggle(t, toggleTexts[i], palette)
            }
        }
    }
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

private fun DrawScope.drawLines(layout: TreeLayout, p: Palette) {
    for (line in layout.lines) {
        if (line.points.size < 2) continue
        // The core decides how each kind of line looks (layout.md).
        val dash = line.dash.takeIf { it.isNotEmpty() }?.map { it.toFloat() }?.toFloatArray()
        val width = line.width.toFloat()
        val alpha = line.opacity.toFloat()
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
private fun DrawScope.drawToggle(t: FoldToggle, text: TextLayoutResult, p: Palette) {
    val h = SIZES.toggleSize.toFloat()
    val w = maxOf(h, text.size.width + 8f)
    val topLeft = Offset(t.x.toFloat() - w / 2, t.y.toFloat() - h / 2)
    val radius = CornerRadius(h / 2)
    drawRoundRect(if (t.open) p.background else p.accent, topLeft, Size(w, h), radius)
    drawRoundRect(if (t.open) p.line else p.accent, topLeft, Size(w, h), radius, style = Stroke(1f))
    drawText(
        text,
        if (t.open) p.text else Color.White,
        topLeft = Offset(t.x.toFloat() - text.size.width / 2f, t.y.toFloat() - text.size.height / 2f),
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
