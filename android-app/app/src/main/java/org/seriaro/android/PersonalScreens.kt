package org.seriaro.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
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
import org.seriaro.core.TodaySection
import org.seriaro.core.PersonalNote
import org.seriaro.core.SavedView
import org.seriaro.core.SeasonReturn
import org.seriaro.core.TodayOverview
import org.seriaro.core.ViewingOptions
import org.seriaro.core.ViewingPlan

@Composable
internal fun TodayPage(
    today: TodayOverview,
    returns: List<SeasonReturn>,
    onRestore: (UInt) -> Unit,
    sections: List<TodaySection>,
    timeBudget: UInt?,
    viewingOptions: ViewingOptions?,
    onTimeBudget: (UInt?) -> Unit,
    spoilerFree: Boolean,
    enabled: Boolean,
    onBack: () -> Unit,
    onOpen: (EpisodeKey) -> Unit,
    onWatch: (Episode) -> Unit,
    onDefer: (EpisodeKey, String?) -> Unit,
) {
    var pickingTime by rememberSaveable { mutableStateOf(value = false) }
    if (pickingTime) {
        TimeBudgetDialog(
            timeBudget,
            enabled,
            onChoose = {
                pickingTime = false
                onTimeBudget(it)
            },
            onDismiss = { pickingTime = false },
        )
    }

    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.nav_today)
            Subtle(dateLabel(today.date))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (timeBudget == null) {
                    ActionButton(R.string.plan_time, enabled) { pickingTime = true }
                } else {
                    SquareButton(stringResource(R.string.plan_time_selected, timeBudget.toInt()), enabled, primary = true) {
                        pickingTime = true
                    }
                    ActionButton(R.string.plan_time_clear, enabled) { onTimeBudget(null) }
                }
            }
        }
        if (timeBudget != null) {
            val timeChoices = viewingOptions?.choices.orEmpty()
            val plans = viewingOptions?.plans.orEmpty()
            if (plans.isNotEmpty()) {
                item { Text(stringResource(R.string.viewing_plans), style = MaterialTheme.typography.titleMedium) }
                items(plans, key = { "plan-${it.episodes.first().seriesId}" }) {
                    ViewingPlanCard(it, spoilerFree, enabled, onOpen)
                }
                item { Text(stringResource(R.string.viewing_single_episodes), style = MaterialTheme.typography.titleMedium) }
            }
            if (timeChoices.isEmpty()) item {
                BorderedPanel { Subtle(stringResource(R.string.plan_time_empty)) }
            }
            items(timeChoices, key = { "timed-${it.episode.todayKey()}" }) { entry ->
                TodayEpisode(
                    entry.seriesName, entry.episode, false, spoilerFree, enabled, onOpen, onWatch,
                    onDefer, entry.positionMinutes, entry.remainingMinutes,
                )
            }
        } else {
            val shown = sections.filter { section ->
                when (section) {
                    TodaySection.CONTINUE_WATCHING -> today.continuing.isNotEmpty()
                    TodaySection.PREMIERES -> today.premieres.isNotEmpty()
                    TodaySection.TONIGHT -> today.tonight != null
                    TodaySection.REDISCOVER -> today.rediscover.isNotEmpty()
                    TodaySection.SEASON_RETURNS -> returns.isNotEmpty()
                    TodaySection.RETURNED -> today.returned.isNotEmpty()
                }
            }
            if (shown.isEmpty()) item { BorderedPanel { Subtle(stringResource(R.string.today_empty)) } }
            for (section in shown) {
                item(key = section.name) { Text(stringResource(section.label), style = MaterialTheme.typography.titleMedium) }
                when (section) {
                    TodaySection.SEASON_RETURNS -> items(returns, key = { "return-${it.key.seriesId}" }) { entry ->
                        BorderedPanel(Modifier.clickable(enabled = enabled) { onOpen(entry.key) }) {
                            Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                            Subtle(stringResource(R.string.season_return, entry.key.season.toInt()))
                            entry.airDate?.let { Subtle(dateLabel(it)) }
                            ActionButton(R.string.unarchive, enabled) { onRestore(entry.key.seriesId) }
                        }
                    }
                    TodaySection.PREMIERES -> items(today.premieres, key = { "premiere-${it.episode.todayKey()}" }) { entry ->
                        TodayEpisode(
                            entry.seriesName, entry.episode, entry.watched, spoilerFree, enabled, onOpen, onWatch,
                            onDefer, entry.positionMinutes, entry.remainingMinutes,
                        )
                    }
                    else -> {
                        val entries = when (section) {
                            TodaySection.CONTINUE_WATCHING -> today.continuing
                            TodaySection.REDISCOVER -> today.rediscover
                            TodaySection.TONIGHT -> listOfNotNull(today.tonight)
                            else -> today.returned
                        }
                        items(entries, key = { "${section.name}-${it.episode.todayKey()}" }) { entry ->
                            TodayEpisode(
                                entry.seriesName, entry.episode, false, spoilerFree, enabled, onOpen, onWatch,
                                onDefer, entry.positionMinutes, entry.remainingMinutes,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ViewingPlanCard(
    plan: ViewingPlan,
    spoilerFree: Boolean,
    enabled: Boolean,
    onOpen: (EpisodeKey) -> Unit,
) {
    BorderedPanel {
        Text(plan.seriesName, style = MaterialTheme.typography.titleLarge)
        Subtle(stringResource(R.string.viewing_plan_total, plan.totalMinutes.toInt()))
        for (episode in plan.episodes) {
            val code = stringResource(R.string.episode_code, episode.season.toInt(), episode.number.toInt())
            val label = when {
                spoilerFree || episode.name.isBlank() -> code
                else -> stringResource(R.string.notification_episode, code, episode.name)
            }
            Text(label, Modifier.fillMaxWidth().clickable(enabled) { onOpen(episode.todayKey()) }.padding(vertical = 12.dp))
        }
    }
}

internal val TodaySection.label: Int
    get() = when (this) {
        TodaySection.CONTINUE_WATCHING -> R.string.continue_watching
        TodaySection.PREMIERES -> R.string.today_premieres
        TodaySection.REDISCOVER -> R.string.today_rediscover
        TodaySection.TONIGHT -> R.string.today_tonight
        TodaySection.SEASON_RETURNS -> R.string.returning_shows
        TodaySection.RETURNED -> R.string.today_returned
    }

@Composable
private fun TimeBudgetDialog(
    budget: UInt?,
    enabled: Boolean,
    onChoose: (UInt) -> Unit,
    onDismiss: () -> Unit,
) {
    var value by rememberSaveable(budget?.toInt()) { mutableStateOf(budget?.toString() ?: "45") }
    val minutes = value.toUIntOrNull()?.takeIf { it in 1u..1440u }
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.plan_time)) },
        text = {
            OutlinedTextField(
                value = value,
                onValueChange = { value = it.filter { char -> char in '0'..'9' }.take(4) },
                modifier = Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.plan_time_minutes)) },
                enabled = enabled,
                shape = RectangleShape,
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            )
        },
        confirmButton = {
            ActionButton(R.string.confirm, enabled && minutes != null, primary = true) {
                minutes?.let(onChoose)
            }
        },
        dismissButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
    )
}

@Composable
private fun TodayEpisode(
    seriesName: String,
    episode: Episode,
    watched: Boolean,
    spoilerFree: Boolean,
    enabled: Boolean,
    onOpen: (EpisodeKey) -> Unit,
    onWatch: (Episode) -> Unit,
    onDefer: (EpisodeKey, String?) -> Unit,
    positionMinutes: UInt?,
    remainingMinutes: UInt?,
) {
    val key = episode.todayKey()
    EpisodePanel(
        enabled, { onOpen(key) },
        onWatch = if (watched) null else ({ onWatch(episode) }),
        onDefer = if (watched) null else ({ onDefer(key, it) }),
        actions = listOf(Choice(R.string.open_series) { onOpen(key) }),
        primary = {
            if (watched) Subtle(stringResource(R.string.watched))
            else ActionButton(R.string.mark_watched, enabled) { onWatch(episode) }
        },
    ) {
        Text(seriesName, style = MaterialTheme.typography.titleLarge)
        EpisodeCode(episode.season, episode.number)
        if (positionMinutes != null) {
            PositionBar(positionMinutes, episode.runtimeMinutes)
            remainingMinutes?.let { Subtle(stringResource(R.string.remaining_minutes, it.toInt())) }
        } else episode.runtimeMinutes?.let { RuntimeLabel(it) }
        if (!spoilerFree || watched) {
            Text(episode.name.ifBlank { stringResource(R.string.untitled_episode) })
        }
    }
}

private fun Episode.todayKey() = EpisodeKey(seriesId, season, number)

@Composable
internal fun SavedViewsControl(
    views: List<SavedView>,
    enabled: Boolean,
    onApply: (SavedView) -> Unit,
    onSave: (String) -> Unit,
    onRemove: (SavedView) -> Unit,
) {
    var open by rememberSaveable { mutableStateOf(false) }
    var naming by rememberSaveable { mutableStateOf(false) }
    var name by rememberSaveable { mutableStateOf("") }
    val close = {
        open = false
        naming = false
        name = ""
    }
    ActionButton(R.string.saved_views, enabled) { open = true }
    if (!open) return

    val trimmed = name.trim()
    val duplicate = views.any { it.name.equals(trimmed, ignoreCase = true) }
    val invalid = Character.codePointCount(trimmed, 0, trimmed.length) > 50 || trimmed.any { it.isISOControl() }
    AlertDialog(
        onDismissRequest = close,
        shape = RectangleShape,
        title = { Text(stringResource(if (naming) R.string.save_view else R.string.saved_views)) },
        text = {
            if (naming) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    modifier = Modifier.fillMaxWidth(),
                    label = { Text(stringResource(R.string.view_name)) },
                    singleLine = true,
                    enabled = enabled,
                    shape = RectangleShape,
                    isError = duplicate || invalid,
                    supportingText = {
                        if (duplicate) Text(stringResource(R.string.error_view_duplicate))
                        else if (invalid) Text(stringResource(R.string.error_view_name))
                    },
                )
            } else if (views.isEmpty()) {
                Subtle(stringResource(R.string.views_empty))
            } else {
                LazyColumn(Modifier.heightIn(max = 280.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(views, key = { it.id.toLong() }) { view ->
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            SquareButton(view.name, enabled, primary = true) {
                                onApply(view)
                                close()
                            }
                            MoreMenu(enabled, listOf(Choice(R.string.remove_view) { onRemove(view) }))
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (naming) {
                ActionButton(R.string.confirm, enabled && trimmed.isNotEmpty() && !duplicate && !invalid, primary = true) {
                    onSave(trimmed)
                    close()
                }
            } else {
                ActionButton(R.string.save_view, enabled, primary = true) { naming = true }
            }
        },
        dismissButton = { ActionButton(R.string.cancel, onClick = close) },
    )
}

@Composable
internal fun NoteEditor(
    note: PersonalNote,
    enabled: Boolean,
    onSave: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    var text by rememberSaveable(note.seriesId.toLong(), note.episode?.season?.toLong(), note.episode?.number?.toLong()) {
        mutableStateOf(note.text)
    }
    val trimmed = text.trim()
    val tooLong = Character.codePointCount(trimmed, 0, trimmed.length) > 2000
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.personal_note)) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                modifier = Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.personal_note)) },
                supportingText = {
                    Text(stringResource(if (tooLong) R.string.error_note else R.string.note_hint))
                },
                shape = RectangleShape,
                enabled = enabled,
                isError = tooLong,
                minLines = 3,
                maxLines = 7,
            )
        },
        confirmButton = {
            ActionButton(R.string.confirm, enabled && !tooLong && trimmed != note.text, primary = true) { onSave(text) }
        },
        dismissButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
    )
}
