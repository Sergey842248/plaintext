package com.borodutch.plaintext

import android.graphics.BitmapFactory
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import uniffi.plaintext_ffi.BrandTile
import uniffi.plaintext_ffi.brandTile

/**
 * Which sites to ask for their icons, and when (DESIGN.md "Website icons"), as linux/src/icons.rs: each host once since
 * the last [clear], [atOnce] at a time, the open item's first, then the list's rows in the order they're drawn (the top
 * of the list first). Apart from Android, so a test can drive it.
 */
class IconQueue(private val atOnce: Int = 4) {
    private val asked = HashSet<String>()
    private val waiting = ArrayDeque<Pair<String, String>>()
    private var running = 0
    /** Fetched since the last save. */
    private var unsaved = 0
    /** Moved by [clear]: a fetch that started before it keeps nothing. */
    var run = 0
        private set

    /** Queue [host]; true the first time since the last [clear] (look up the copy kept here). [first]: the open item. */
    fun want(account: String, host: String, first: Boolean): Boolean {
        if (asked.add(host)) {
            if (first) waiting.addFirst(account to host) else waiting.addLast(account to host)
            return true
        }
        // Still waiting behind the list's rows: the open item goes first.
        val i = if (first) waiting.indexOfFirst { it.second == host } else -1
        if (i > 0) waiting.addFirst(waiting.removeAt(i))
        return false
    }

    /** The next (account, host) to fetch, while fewer than [atOnce] run. */
    fun next(): Pair<String, String>? = if (running < atOnce) waiting.removeFirstOrNull()?.also { running++ } else null

    /**
     * A fetch begun in [run] ended. Null when a [clear] came since (keep nothing), else whether to save: every 16, so a
     * process Android kills before a long list is done loses little, and once nothing is left to fetch.
     */
    fun done(run: Int): Boolean? {
        if (run != this.run) return null
        running--
        unsaved++
        val save = (running == 0 && waiting.isEmpty()) || unsaved >= 16
        if (save) unsaved = 0
        return save
    }

    fun clear() {
        run++
        asked.clear()
        waiting.clear()
        running = 0
        unsaved = 0
    }
}

/**
 * The website icons fetched since the last unlock, by host (null: the site had none), for [ItemTile]. The Rust side
 * (`fetch_site_icon`) does the asking, the decoding and the sealed copy on disk; only the PNG it made is decoded here,
 * never the site's own bytes. Main thread only.
 */
class SiteIcons(private val model: Model) {
    val icons = mutableStateMapOf<String, ImageBitmap?>()
    /** Moved by [clear], so the tiles on screen ask again. */
    var generation by mutableIntStateOf(0)
        private set
    private val queue = IconQueue()

    /** Forget every icon and stop asking: a lock, or the setting changed. */
    fun clear() {
        queue.clear()
        icons.clear()
        generation++
    }

    fun want(account: String, host: String, first: Boolean) {
        if (model.locked || !model.siteIcons || host.isEmpty()) return
        if (queue.want(account, host, first)) {
            val run = queue.run
            model.scope.launch {
                // The copy kept here, however old, while the site is asked again (when it's due).
                val kept = runCatching { model.call { it.siteIcon(account, host)?.let(::bitmap) } }.getOrNull()
                // Not over what the site sent meanwhile.
                if (run == queue.run && kept != null && host !in icons) icons[host] = kept
            }
        }
        pump()
    }

    private fun pump() {
        while (true) {
            val (account, host) = queue.next() ?: return
            val run = queue.run
            model.scope.launch {
                val icon = runCatching { model.call { it.fetchSiteIcon(account, host)?.let(::bitmap) } }.getOrNull()
                val save = queue.done(run) ?: return@launch
                if (icon != null) icons[host] = icon else if (host !in icons) icons[host] = null
                pump()
                if (save) runCatching { model.call { it.saveSiteIcons() } }
            }
        }
    }

    private fun bitmap(png: ByteArray) = BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap()
}

/**
 * An item's tile (UI.md "Icons"), first match wins: its built-in brand logo ([brand], an `ItemSummary.brand`), its
 * website's own icon ([host], an `ItemSummary.iconHost`) while Settings' *Website icons* is on, then the monogram.
 * [first]: the item on screen in full, asked before the list's rows.
 */
@Composable
fun ItemTile(title: String, brand: String, account: String, host: String, size: Int = 40, first: Boolean = false) {
    val model = LocalContext.current.model
    val dark = P.dark
    val tile = remember(brand, dark) { if (brand.isEmpty()) null else brandTile(brand, dark) }
    val ask = tile == null && host.isNotEmpty() && model.siteIcons
    if (ask) LaunchedEffect(account, host, model.icons.generation) { model.icons.want(account, host, first) }
    val icon = if (ask) model.icons.icons[host] else null
    val shape = RoundedCornerShape((size / 4).dp)
    when {
        tile != null -> {
            var m = Modifier.size(size.dp).clip(shape).background(rgb(tile.fill))
            tile.border?.let { m = m.border(1.dp, rgb(it), shape) }
            Canvas(m.clearAndSetSemantics {}) { drawLogo(tile) }
        }
        icon != null -> {
            var m = Modifier.size(size.dp).clip(shape).background(Color.White)
            if (!dark) m = m.border(1.dp, rgb(0xe4e3dcu), shape)
            Box(m.clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
                Image(icon, null, Modifier.fillMaxSize(0.66f), filterQuality = FilterQuality.Medium)
            }
        }
        else -> Monogram(title, size)
    }
}

private fun rgb(c: UInt) = Color(0xff000000.toInt() or c.toInt())

/** Logos' parsed paths, by slug (and `slug#layer`): rows ask on every redraw. */
private val paths = HashMap<String, Path?>()

/** The logo at 56% of the tile, in the colors the shared Rust picked, so every app draws it alike. */
private fun androidx.compose.ui.graphics.drawscope.DrawScope.drawLogo(t: BrandTile) {
    val s = size.minDimension
    val k = s * 0.56f / maxOf(t.w, t.h)
    translate((s - t.w * k) / 2, (s - t.h * k) / 2) {
        scale(k, k, pivot = androidx.compose.ui.geometry.Offset.Zero) {
            val layers = if (t.layers.isEmpty()) listOf(Triple(t.slug, t.path, t.glyph)) else t.layers.mapIndexed { i, l -> Triple("${t.slug}#$i", l.path, l.color) }
            for ((key, d, color) in layers) {
                val p = paths.getOrPut(key) { runCatching { PathParser().parsePathString(d).toPath() }.getOrNull() } ?: continue
                drawPath(p, rgb(color))
            }
        }
    }
}
