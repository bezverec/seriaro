package org.seriaro.android

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.seriaro.core.RankedItem
import org.seriaro.core.YearReview
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.time.LocalDate

@Composable
internal fun YearReviewPanel(review: YearReview, enabled: Boolean, onYear: (Int) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val layer = rememberGraphicsLayer()
    var saving by remember { mutableStateOf(value = false) }
    var confirming by remember(review) { mutableStateOf(false) }
    fun exportImage(destination: Uri?) {
        saving = true
        scope.launch {
            try {
                val bitmap = layer.toImageBitmap().asAndroidBitmap()
                if (destination == null) {
                    val chooser = withContext(Dispatchers.IO) { reviewChooser(context, review.year, bitmap) }
                    context.startActivity(chooser)
                } else {
                    withContext(Dispatchers.IO) {
                        val stream = context.contentResolver.openOutputStream(destination, "wt") ?: throw IOException()
                        writePng(bitmap, stream)
                    }
                    Toast.makeText(context, R.string.status_saved, Toast.LENGTH_SHORT).show()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                Toast.makeText(context, R.string.error_general, Toast.LENGTH_SHORT).show()
            } finally {
                saving = false
            }
        }
    }
    val saveImage = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("image/png")) { uri ->
        uri?.let(::exportImage)
    }
    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            shape = RectangleShape,
            tonalElevation = 0.dp,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            title = { Text(stringResource(R.string.review_share)) },
            text = { Text(stringResource(R.string.review_share_confirm, review.year.toString())) },
            confirmButton = {
                ActionButton(R.string.confirm, enabled && !saving, primary = true) {
                    confirming = false
                    exportImage(null)
                }
            },
            dismissButton = { ActionButton(R.string.cancel) { confirming = false } },
        )
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        ActionButton(R.string.year_previous, enabled && !saving && review.year > 1) { onYear(review.year - 1) }
        ActionButton(R.string.year_next, enabled && !saving && review.year < LocalDate.now().year) { onYear(review.year + 1) }
    }
    Column(
        Modifier.fillMaxWidth().drawWithContent {
            layer.record { this@drawWithContent.drawContent() }
            drawLayer(layer)
        }.background(MaterialTheme.colorScheme.surface).padding(1.dp),
    ) {
        BorderedPanel {
            Text(
                stringResource(R.string.app_name),
                color = MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                stringResource(R.string.notification_episode, stringResource(R.string.year_review), review.year.toString()),
                style = MaterialTheme.typography.headlineSmall,
            )
            if (review.total == 0u) {
                Subtle(stringResource(R.string.review_empty))
                return@BorderedPanel
            }
            Text(
                stringResource(R.string.history_known_time, (review.minutes / 60uL).toLong(), (review.minutes % 60uL).toInt()),
                style = MaterialTheme.typography.titleMedium,
            )
            Subtle(stringResource(R.string.review_total, review.total.toInt()))
            val unknown = review.unknown.toInt()
            if (unknown > 0) Subtle(pluralStringResource(R.plurals.history_unknown_duration, unknown, unknown))
            val streak = review.longestStreak.toInt()
            Text(stringResource(R.string.review_streak, pluralStringResource(R.plurals.calendar_days, streak, streak)))
            Subtle(stringResource(R.string.review_activity))
            ActivityCalendar(review)
            Ranking(stringResource(R.string.stats_top_series), review.series)
            Ranking(stringResource(R.string.review_genres), review.genres)
            Text(stringResource(R.string.tvmaze_license), style = MaterialTheme.typography.labelSmall)
        }
    }
    if (review.total > 0u) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            ActionButton(R.string.review_export, enabled && !saving, primary = true) {
                saveImage.launch("seriaro-${review.year}.png")
            }
            MoreMenu(enabled && !saving, listOf(Choice(R.string.review_share) { confirming = true }))
        }
    }
}

private fun writePng(bitmap: Bitmap, stream: OutputStream) {
    stream.use {
        if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) throw IOException()
    }
}

private fun reviewChooser(context: Context, year: Int, bitmap: Bitmap): Intent {
    val directory = File(context.cacheDir, "year-reviews").apply { mkdirs() }
    val cutoff = System.currentTimeMillis() - 86_400_000L
    directory.listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.delete() }
    val file = File.createTempFile("seriaro-$year-", ".png", directory)
    writePng(bitmap, file.outputStream())
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.reviews", file)
    val share = Intent(Intent.ACTION_SEND).apply {
        type = "image/png"
        putExtra(Intent.EXTRA_STREAM, uri)
        clipData = ClipData.newRawUri(file.name, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    return Intent.createChooser(share, context.getString(R.string.review_share))
}

@Composable
private fun Ranking(title: String, items: List<RankedItem>) {
    if (items.isEmpty()) return
    Text(title, style = MaterialTheme.typography.titleMedium)
    items.forEach { (name, count) ->
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(count.toString(), style = MaterialTheme.typography.titleSmall)
        }
    }
}

@Composable
private fun ActivityCalendar(review: YearReview) {
    val accent = MaterialTheme.colorScheme.primary
    val empty = MaterialTheme.colorScheme.outlineVariant
    val offset = LocalDate.of(review.year, 1, 1).dayOfWeek.value - 1
    val columns = (offset + review.dailyCounts.size + 6) / 7
    Canvas(Modifier.fillMaxWidth().aspectRatio(columns / 7f)) {
        val step = size.width / columns
        val cell = Size(step * 0.83f, step * 0.83f)
        review.dailyCounts.forEachIndexed { index, count ->
            val x = ((index + offset) / 7) * step
            val y = ((index + offset) % 7) * step
            val color = when (count) {
                0u -> empty
                1u -> accent.copy(alpha = 0.42f)
                2u -> accent.copy(alpha = 0.64f)
                3u -> accent.copy(alpha = 0.82f)
                else -> accent
            }
            drawRect(color, Offset(x, y), cell)
        }
    }
}
