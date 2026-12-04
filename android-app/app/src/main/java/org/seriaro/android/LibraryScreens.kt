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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NewEpisodesPage(
    entries: List<NextEpisode>?,
    newestFirst: Boolean,
    pinnedOnly: Boolean,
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
) {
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
                LabelFilter(labels, labelId, enabled, onLabelFilter)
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
                    labelId != null -> R.string.labeled_episodes_empty
                    pinnedOnly -> R.string.pinned_episodes_empty
                    else -> R.string.new_episodes_empty
                }
                BorderedPanel { Subtle(stringResource(emptyMessage)) }
            }
        }
        items(entries.orEmpty(), key = { episodeKey(EpisodeKey(it.episode.seriesId, it.episode.season, it.episode.number)) }) { entry ->
            val episode = entry.episode
            BorderedPanel(Modifier.clickable(enabled = enabled) {
                onOpen(EpisodeKey(episode.seriesId, episode.season, episode.number))
            }) {
                Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                EpisodeCode(episode.season, episode.number)
                if (!spoilerFree) {
                    Text(episode.name.ifBlank { stringResource(R.string.untitled_episode) })
                }
                episode.airDate?.let { Subtle(dateLabel(it)) }
                ActionButton(R.string.mark_watched, enabled) { onWatch(episode) }
            }
        }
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
                    ActionButton(filter.label, enabled, primary = state.historyFilter == filter) {
                        if (state.historyFilter != filter) model.loadWatchHistory(filter)
                    }
                }
            }
        }
        if (entries == null) {
            item {
                if (enabled) ActionButton(R.string.retry) { model.loadWatchHistory() }
                else Subtle(stringResource(R.string.loading))
            }
        } else if (entries.isEmpty()) {
            item { BorderedPanel { Subtle(stringResource(R.string.watch_history_empty)) } }
        }
        items(entries.orEmpty(), key = { episodeKey(it.key) }) { entry ->
            BorderedPanel {
                Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                EpisodeCode(entry.key.season, entry.key.number)
                if (entry.episodeName.isNotBlank()) Text(entry.episodeName)
                Subtle(entry.watchedOn?.let { dateLabel(it) } ?: stringResource(R.string.history_undated))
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
) {
    var date by rememberSaveable(episodeKey(entry.key)) { mutableStateOf(entry.watchedOn.orEmpty()) }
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
        dismissButton = { ActionButton(R.string.cancel, enabled, onClick = onCancel) },
    )
}

private val WatchHistoryFilter.label: Int
    get() = when (this) {
        WatchHistoryFilter.THIS_WEEK -> R.string.history_this_week
        WatchHistoryFilter.ALL -> R.string.following_all
        WatchHistoryFilter.UNDATED -> R.string.history_undated
    }

private fun episodeKey(key: EpisodeKey) = "${key.seriesId}-${key.season}-${key.number}"
