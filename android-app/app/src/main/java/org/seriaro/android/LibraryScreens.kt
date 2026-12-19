package org.seriaro.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import org.seriaro.core.Episode
import org.seriaro.core.EpisodeKey
import org.seriaro.core.NextEpisode
import org.seriaro.core.SeriesLabel
import org.seriaro.core.WatchHistoryEntry
import org.seriaro.core.WatchHistoryFilter
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NewEpisodesPage(
    entries: List<NextEpisode>?,
    newestFirst: Boolean,
    pinnedOnly: Boolean,
    showDeferred: Boolean,
    onShowDeferred: (Boolean) -> Unit,
    savedViews: @Composable () -> Unit,
    labels: List<SeriesLabel>,
    labelId: UInt?,
    onLabelFilter: (UInt?) -> Unit,
    spoilerFree: Boolean,
    enabled: Boolean,
    onBack: () -> Unit,
    onSort: (Boolean) -> Unit,
    onFilter: (Boolean) -> Unit,
    onOpen: (EpisodeKey) -> Unit,
    onWatch: (Episode) -> Unit,
    onDefer: (EpisodeKey, String?) -> Unit,
    onResume: (EpisodeKey) -> Unit,
) {
    var deferralTarget by rememberSaveable { mutableStateOf<LongArray?>(null) }
    deferralTarget?.let { target ->
        val key = EpisodeKey(target[0].toUInt(), target[1].toUInt(), target[2].toUInt())
        DeferEpisodeDialog(
            enabled = enabled,
            onChoose = { until ->
                deferralTarget = null
                onDefer(key, until)
            },
            onDismiss = { deferralTarget = null },
        )
    }
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.new_episodes)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                ActionButton(R.string.newest_first, enabled, primary = newestFirst) {
                    if (!newestFirst) onSort(true)
                }
                ActionButton(R.string.oldest_first, enabled, primary = !newestFirst) {
                    if (newestFirst) onSort(false)
                }
                ActionButton(R.string.only_pinned, enabled, primary = pinnedOnly) { onFilter(!pinnedOnly) }
                ActionButton(R.string.queue_deferred, enabled, primary = showDeferred) {
                    onShowDeferred(!showDeferred)
                }
                LabelFilter(labels, labelId, enabled, onLabelFilter)
                savedViews()
            }
        }
        if (entries == null) {
            item {
                if (enabled) ActionButton(R.string.retry) { onSort(newestFirst) }
                else Subtle(stringResource(R.string.loading))
            }
        } else if (entries.isEmpty()) {
            item {
                val emptyMessage = when {
                    showDeferred -> R.string.queue_deferred_empty
                    labelId != null -> R.string.labeled_episodes_empty
                    pinnedOnly -> R.string.pinned_episodes_empty
                    else -> R.string.new_episodes_empty
                }
                BorderedPanel { Subtle(stringResource(emptyMessage)) }
            }
        }
        items(entries.orEmpty(), key = { episodeKey(EpisodeKey(it.episode.seriesId, it.episode.season, it.episode.number)) }) { entry ->
            val episode = entry.episode
            val key = EpisodeKey(episode.seriesId, episode.season, episode.number)
            BorderedPanel(Modifier.clickable(enabled = enabled) { onOpen(key) }) {
                Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                EpisodeCode(episode.season, episode.number)
                if (!spoilerFree) {
                    Text(episode.name.ifBlank { stringResource(R.string.untitled_episode) })
                }
                episode.airDate?.let { Subtle(dateLabel(it)) }
                entry.positionMinutes?.let { PositionBar(it, episode.runtimeMinutes) }
                entry.deferredUntil?.let { Subtle(stringResource(R.string.deferred_until, dateLabel(it))) }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    ActionButton(R.string.mark_watched, enabled) { onWatch(episode) }
                    if (showDeferred) {
                        ActionButton(R.string.resume_episode, enabled) { onResume(key) }
                    } else {
                        ActionButton(R.string.defer_episode, enabled) {
                            deferralTarget = longArrayOf(key.seriesId.toLong(), key.season.toLong(), key.number.toLong())
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DeferEpisodeDialog(
    enabled: Boolean,
    onChoose: (String?) -> Unit,
    onDismiss: () -> Unit,
) {
    var chooseDate by rememberSaveable { mutableStateOf(false) }
    if (chooseDate) {
        val today = LocalDate.now()
        val state = rememberDatePickerState(
            initialDisplayedMonthMillis = today.atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli(),
            selectableDates = object : SelectableDates {
                override fun isSelectableDate(utcTimeMillis: Long): Boolean =
                    Instant.ofEpochMilli(utcTimeMillis).atOffset(ZoneOffset.UTC).toLocalDate().isAfter(today)

                override fun isSelectableYear(year: Int): Boolean = year >= today.year
            },
        )
        DatePickerDialog(
            onDismissRequest = onDismiss,
            shape = RectangleShape,
            confirmButton = {
                ActionButton(R.string.confirm, enabled && state.selectedDateMillis != null, primary = true) {
                    state.selectedDateMillis?.let {
                        onChoose(Instant.ofEpochMilli(it).atOffset(ZoneOffset.UTC).toLocalDate().toString())
                    }
                }
            },
            dismissButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
        ) {
            DatePicker(state)
        }
    } else {
        AlertDialog(
            onDismissRequest = onDismiss,
            shape = RectangleShape,
            title = { Text(stringResource(R.string.defer_episode)) },
            text = { ActionButton(R.string.defer_weekend, enabled) { onChoose(null) } },
            confirmButton = { ActionButton(R.string.choose_date, enabled, primary = true) { chooseDate = true } },
            dismissButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WatchHistoryPage(
    state: ScreenState,
    model: TrackerViewModel,
    onBack: () -> Unit,
    onStatistics: () -> Unit,
    onExport: () -> Unit,
) {
    val enabled = !state.busy
    val entries = state.watchHistory
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.watch_history)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                ActionButton(R.string.watch_statistics, enabled, onClick = onStatistics)
                ActionButton(R.string.export_watch_history, enabled, onClick = onExport)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                WatchHistoryFilter.entries.forEach { filter ->
                    val active = state.historyPeriod == null && state.historyFilter == filter
                    ActionButton(filter.label, enabled, primary = active) {
                        if (!active) model.loadWatchHistory(filter)
                    }
                }
                HistoryPeriodButton(enabled, state.historyPeriod != null, model::loadHistoryPeriod)
            }
        }
        state.periodHistory?.let { period -> item { HistoryPeriodSummary(period) } }
        if (entries == null) {
            item {
                if (enabled) ActionButton(R.string.retry) { model.loadWatchHistory() }
                else Subtle(stringResource(R.string.loading))
            }
        } else if (entries.isEmpty()) {
            item { BorderedPanel { Subtle(stringResource(R.string.watch_history_empty)) } }
        }
        items(entries.orEmpty(), key = { historyKey(it) }) { entry ->
            BorderedPanel {
                Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                EpisodeCode(entry.key.season, entry.key.number)
                if (entry.episodeName.isNotBlank()) Text(entry.episodeName)
                Subtle(entry.watchedOn?.let { dateLabel(it) } ?: stringResource(R.string.history_undated))
                if (entry.rewatchId != null) Subtle(stringResource(R.string.history_rewatch))
                if (state.historyPeriod != null) entry.runtimeMinutes?.let { RuntimeLabel(it) }
                ActionButton(R.string.edit_watch_date, enabled) { model.editWatchDate(entry) }
            }
        }
    }
    state.editingWatchDate?.let { entry ->
        EditWatchDateDialog(
            entry,
            enabled,
            state.watchDateError,
            onSave = { model.saveWatchDate(entry, it) },
            onCancel = { model.editWatchDate(null) },
            onRemove = { model.removeRewatch(entry) },
        )
    }
}

@Composable
private fun EditWatchDateDialog(
    entry: WatchHistoryEntry,
    enabled: Boolean,
    invalidDate: Boolean,
    onSave: (String?) -> Unit,
    onCancel: () -> Unit,
    onRemove: () -> Unit,
) {
    var date by rememberSaveable(historyKey(entry)) { mutableStateOf(entry.watchedOn.orEmpty()) }
    AlertDialog(
        onDismissRequest = onCancel,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.edit_watch_date)) },
        text = {
            OutlinedTextField(
                value = date,
                onValueChange = { date = it },
                modifier = Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.watch_date)) },
                placeholder = { Text(stringResource(R.string.watch_date_format)) },
                supportingText = {
                    val hint = if (invalidDate) R.string.watch_date_invalid else R.string.watch_date_hint
                    Text(stringResource(hint))
                },
                shape = RectangleShape,
                enabled = enabled,
                singleLine = true,
                isError = invalidDate,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii),
            )
        },
        confirmButton = {
            ActionButton(R.string.confirm, enabled, primary = true) {
                onSave(date.trim().ifBlank { null })
            }
        },
        dismissButton = {
            ActionButton(R.string.cancel, enabled, onClick = onCancel)
            if (entry.rewatchId != null) ActionButton(R.string.remove_rewatch, enabled, onClick = onRemove)
        },
    )
}

private val WatchHistoryFilter.label: Int
    get() = when (this) {
        WatchHistoryFilter.THIS_WEEK -> R.string.history_this_week
        WatchHistoryFilter.ALL -> R.string.following_all
        WatchHistoryFilter.UNDATED -> R.string.history_undated
    }

private fun historyKey(entry: WatchHistoryEntry) = entry.rewatchId ?: episodeKey(entry.key)

private fun episodeKey(key: EpisodeKey) = "${key.seriesId}-${key.season}-${key.number}"
