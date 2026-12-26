package org.seriaro.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.seriaro.core.WatchStatistics
import org.seriaro.core.YearReview

@Composable
internal fun WatchStatisticsPage(
    statistics: WatchStatistics?,
    topRated: List<org.seriaro.core.RankedItem>,
    review: YearReview?,
    onYear: (Int) -> Unit,
    enabled: Boolean,
    onBack: () -> Unit,
    onRetry: () -> Unit,
) {
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.watch_statistics)
        }
        if (review != null) item { YearReviewPanel(review, enabled, onYear) }
        if (topRated.isNotEmpty()) item {
            BorderedPanel {
                Text(stringResource(R.string.top_rated), style = MaterialTheme.typography.titleMedium)
                topRated.forEach { entry ->
                    Row(Modifier.fillMaxWidth()) {
                        Text(entry.name, Modifier.weight(1f))
                        RatingLabel(entry.count)
                    }
                }
            }
        }
        if (statistics == null) {
            item {
                if (enabled) ActionButton(R.string.retry, onClick = onRetry)
                else Subtle(stringResource(R.string.loading))
            }
        } else {
            item {
                BorderedPanel {
                    CountRow(stringResource(R.string.stats_this_month), statistics.thisMonth)
                    CountRow(stringResource(R.string.stats_total), statistics.total)
                    CountRow(stringResource(R.string.history_undated), statistics.undated)
                }
            }
            item {
                BorderedPanel {
                    Text(stringResource(R.string.stats_weekly), style = MaterialTheme.typography.titleMedium)
                    val maximum = statistics.weeks.maxOfOrNull { it.count }?.coerceAtLeast(1u) ?: 1u
                    for (week in statistics.weeks) {
                        CountRow(dateLabel(week.startsOn), week.count)
                        Box(
                            Modifier.fillMaxWidth().height(4.dp)
                                .background(MaterialTheme.colorScheme.outlineVariant),
                        ) {
                            Box(
                                Modifier.fillMaxWidth(week.count.toFloat() / maximum.toFloat())
                                    .height(4.dp).background(MaterialTheme.colorScheme.primary),
                            )
                        }
                    }
                }
            }
            if (statistics.topSeries.isNotEmpty()) item {
                Text(stringResource(R.string.stats_top_series), style = MaterialTheme.typography.titleMedium)
            }
            items(statistics.topSeries, key = { it.seriesId.toLong() }) { entry ->
                BorderedPanel { CountRow(entry.seriesName, entry.count) }
            }
        }
    }
}

@Composable
internal fun BackupPreviewDialog(
    backup: ReviewedBackup,
    enabled: Boolean,
    error: UiMessage?,
    onDismiss: () -> Unit,
    onRestore: () -> Unit,
) {
    val preview = backup.preview
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
        tonalElevation = 0.dp,
        title = { Text(stringResource(R.string.backup_preview)) },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (backup.changed) {
                    Text(stringResource(R.string.backup_preview_changed), color = MaterialTheme.colorScheme.primary)
                }
                CountRow(stringResource(R.string.backup_series_added), preview.seriesAdded)
                CountRow(stringResource(R.string.backup_watched_added), preview.watchedAdded)
                if (backup.merge) {
                    CountRow(stringResource(R.string.backup_dates_filled), preview.datesFilled)
                    CountRow(stringResource(R.string.backup_date_conflicts), preview.dateConflicts)
                    Subtle(stringResource(R.string.backup_merge_dates))
                } else {
                    CountRow(stringResource(R.string.backup_series_replaced), preview.seriesReplaced)
                    CountRow(stringResource(R.string.backup_watched_replaced), preview.watchedReplaced)
                    CountRow(stringResource(R.string.backup_series_removed), preview.seriesRemoved)
                    CountRow(stringResource(R.string.backup_watched_removed), preview.watchedRemoved)
                    Subtle(stringResource(R.string.confirm_replace))
                }
                if (!enabled) Subtle(stringResource(R.string.loading))
                if (error != null) {
                    Text(stringResource(error.text), color = MaterialTheme.colorScheme.error)
                }
            }
        },
        confirmButton = {
            ActionButton(
                if (backup.merge) R.string.backup_merge_confirm else R.string.backup_replace_confirm,
                enabled,
                primary = true,
                onClick = onRestore,
            )
        },
        dismissButton = { ActionButton(R.string.cancel, enabled, onClick = onDismiss) },
    )
}

@Composable
private fun CountRow(label: String, count: UInt) {
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(label, Modifier.weight(1f))
        Text(count.toString(), style = MaterialTheme.typography.titleSmall)
    }
}
