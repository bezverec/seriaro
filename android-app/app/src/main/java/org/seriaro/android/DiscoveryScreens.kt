package org.seriaro.android

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import org.seriaro.core.HistoryPeriod
import org.seriaro.core.LibraryMatch
import org.seriaro.core.PeriodHistory
import org.seriaro.core.Series
import org.seriaro.core.SeriesStatus
import java.time.LocalDate

@Composable
internal fun OfflineSearchPage(
    query: String,
    onQuery: (String) -> Unit,
    spoilerFree: Boolean,
    enabled: Boolean,
    model: TrackerViewModel,
    onCatalog: () -> Unit,
    onOpen: (LibraryMatch) -> Unit,
) {
    val result by produceState<Result<List<LibraryMatch>>?>(null, query, spoilerFree) {
        value = null
        if (query.isBlank()) return@produceState
        delay(250)
        value = try {
            Result.success(model.searchLibrary(query, spoilerFree))
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Result.failure(error)
        }
    }
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            SectionHeading(R.string.search_library)
            ActionButton(R.string.search_catalog, enabled, onClick = onCatalog)
            OutlinedTextField(
                value = query,
                onValueChange = onQuery,
                modifier = Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.search_library_hint)) },
                shape = RectangleShape,
                singleLine = true,
            )
        }
        if (query.isNotBlank()) {
            val current = result
            val matches = current?.getOrNull()
            if (matches.isNullOrEmpty()) item {
                val text = when {
                    current == null -> R.string.loading
                    current.isFailure -> R.string.error_database
                    else -> R.string.search_library_empty
                }
                Subtle(stringResource(text))
            }
            items(matches.orEmpty(), key = { hit ->
                val key = hit.episode
                if (key == null) hit.seriesId.toString() else "${key.seriesId}-${key.season}-${key.number}"
            }) { hit ->
                BorderedPanel(Modifier.clickable(enabled = enabled) { onOpen(hit) }) {
                    Text(hit.seriesName, style = MaterialTheme.typography.titleLarge)
                    if (hit.planned) Subtle(stringResource(R.string.status_planned))
                    if (hit.archived) Subtle(stringResource(R.string.archived))
                    hit.episode?.let { EpisodeCode(it.season, it.number) }
                    hit.episodeName?.let { Text(it) }
                    hit.note?.let { Text(it, maxLines = 3, overflow = TextOverflow.Ellipsis) }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CatalogFilters(
    statuses: List<SeriesStatus>,
    genres: List<String>,
    status: SeriesStatus?,
    genre: String?,
    enabled: Boolean,
    onStatus: (SeriesStatus?) -> Unit,
    onGenre: (String?) -> Unit,
) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        CatalogDropdown(
            R.string.catalog_status_filter,
            (statuses + listOfNotNull(status)).distinct().sorted().map { it to stringResource(it.label) },
            status,
            enabled,
            onStatus,
        )
        CatalogDropdown(
            R.string.catalog_genre_filter,
            (genres + listOfNotNull(genre)).distinct().sorted().map { it to it },
            genre,
            enabled,
            onGenre,
        )
    }
}

@Composable
private fun <T : Any> CatalogDropdown(
    label: Int,
    items: List<Pair<T, String>>,
    selected: T?,
    enabled: Boolean,
    onChoose: (T?) -> Unit,
) {
    if (items.isEmpty()) return
    var expanded by rememberSaveable { mutableStateOf(false) }
    val all = stringResource(R.string.following_all)
    val selection = items.firstOrNull { it.first == selected }?.second ?: all
    Box {
        SquareButton(stringResource(label, selection), enabled, primary = selected != null) { expanded = true }
        DropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            shape = RectangleShape,
            tonalElevation = 0.dp,
            shadowElevation = 0.dp,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
        ) {
            DropdownMenuItem(text = { Text(all) }, onClick = {
                expanded = false
                onChoose(null)
            })
            for ((option, title) in items) {
                DropdownMenuItem(text = { Text(title) }, onClick = {
                    expanded = false
                    onChoose(option)
                })
            }
        }
    }
}

private val SeriesStatus.label: Int
    get() = when (this) {
        SeriesStatus.UNKNOWN -> R.string.catalog_status_unknown
        SeriesStatus.RUNNING -> R.string.catalog_status_running
        SeriesStatus.ENDED -> R.string.catalog_status_ended
        SeriesStatus.TO_BE_DETERMINED -> R.string.catalog_status_undecided
        SeriesStatus.IN_DEVELOPMENT -> R.string.catalog_status_development
    }

@Composable
internal fun CatalogDetails(series: Series) {
    if (series.status != SeriesStatus.UNKNOWN) Subtle(stringResource(series.status.label))
    if (series.genres.isNotEmpty()) Subtle(series.genres.joinToString(" · "))
}

@Composable
internal fun RuntimeLabel(minutes: UInt) {
    Subtle(stringResource(R.string.runtime_minutes, minutes.toInt()))
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HistoryPeriodButton(
    enabled: Boolean,
    selected: Boolean,
    onChoose: (HistoryPeriod) -> Unit,
) {
    var open by rememberSaveable { mutableStateOf(false) }
    var start by rememberSaveable { mutableStateOf("") }
    var end by rememberSaveable { mutableStateOf("") }
    val close = {
        open = false
        start = ""
        end = ""
    }
    ActionButton(R.string.history_period, enabled, primary = selected) { open = true }
    if (!open) return

    val startDate = parseInputDate(start)
    val endDate = parseInputDate(end)
    val valid = startDate != null && endDate != null && startDate <= endDate && endDate <= LocalDate.now()
    AlertDialog(
        onDismissRequest = close,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.history_period)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    ActionButton(R.string.history_month, enabled) {
                        onChoose(HistoryPeriod.Month)
                        close()
                    }
                    ActionButton(R.string.history_year, enabled) {
                        onChoose(HistoryPeriod.Year)
                        close()
                    }
                }
                HistoryDateField(start, { start = it }, R.string.history_from)
                HistoryDateField(end, { end = it }, R.string.history_until)
                if (start.isNotBlank() && end.isNotBlank() && !valid) {
                    Subtle(stringResource(R.string.error_history_period))
                }
            }
        },
        confirmButton = {
            ActionButton(R.string.confirm, enabled && valid, primary = true) {
                if (startDate != null && endDate != null) {
                    onChoose(HistoryPeriod.Custom(startDate.toString(), endDate.toString()))
                    close()
                }
            }
        },
        dismissButton = { ActionButton(R.string.cancel, onClick = close) },
    )
}

@Composable
private fun HistoryDateField(value: String, onChange: (String) -> Unit, label: Int) {
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(label)) },
        placeholder = { Text(stringResource(R.string.watch_date_format)) },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii),
        singleLine = true,
        shape = RectangleShape,
    )
}

private fun parseInputDate(value: String): LocalDate? {
    val text = value.trim()
    return runCatching { LocalDate.parse(text) }.getOrNull()?.takeIf { it.year in 1..9999 && it.toString() == text }
}

@Composable
internal fun HistoryPeriodSummary(period: PeriodHistory) {
    val unknown = period.unknownDurations.toInt()
    val minutes = period.knownMinutes.toLong()
    BorderedPanel {
        Text(stringResource(R.string.history_range, dateLabel(period.start), dateLabel(period.end)))
        Subtle(stringResource(R.string.history_first_count, period.firstViewings.toInt()))
        Subtle(stringResource(R.string.history_repeat_count, period.repeatViewings.toInt()))
        if (minutes > 0) Subtle(stringResource(R.string.history_known_time, minutes / 60, minutes % 60))
        if (unknown > 0) Subtle(pluralStringResource(R.plurals.history_unknown_duration, unknown, unknown))
    }
}
