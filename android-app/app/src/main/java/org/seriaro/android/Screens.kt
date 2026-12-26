package org.seriaro.android

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import org.seriaro.core.LibraryLayout
import org.seriaro.core.Rating
import org.seriaro.core.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.seriaro.core.Episode
import org.seriaro.core.EpisodeKey
import org.seriaro.core.EpisodeState
import org.seriaro.core.LibraryAction
import org.seriaro.core.NextEpisode
import org.seriaro.core.FollowingFilter
import org.seriaro.core.PersonalNote
import org.seriaro.core.Premiere
import org.seriaro.core.PremiereChange
import org.seriaro.core.PremierePolicy
import org.seriaro.core.Series
import org.seriaro.core.SeriesStatus
import org.seriaro.core.SeriesProgress
import org.seriaro.core.SeriesLabel

internal val screenPadding = PaddingValues(horizontal = 16.dp, vertical = 16.dp)
internal val screenSpacing = Arrangement.spacedBy(12.dp)

@Composable
internal fun ActionButton(label: Int, enabled: Boolean = true, primary: Boolean = false, onClick: () -> Unit) {
    SquareButton(stringResource(label), enabled, primary, onClick)
}

@Composable
internal fun SquareButton(label: String, enabled: Boolean = true, primary: Boolean = false, onClick: () -> Unit) {
    if (primary) {
        Button(
            onClick, enabled = enabled, shape = RectangleShape, elevation = null,
            border = ButtonDefaults.outlinedButtonBorder(enabled),
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
        ) { Text(label) }
    } else {
        OutlinedButton(
            onClick, enabled = enabled, shape = RectangleShape,
            colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
        ) { Text(label) }
    }
}

@Composable
internal fun SectionHeading(title: Int) {
    Text(stringResource(title), style = MaterialTheme.typography.headlineMedium)
}

@Composable
internal fun BorderedPanel(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(
        modifier.fillMaxWidth()
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) { content() }
}

@Composable
internal fun Subtle(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
}

@Composable
internal fun FollowingPage(
    series: List<SeriesProgress>,
    continueWatching: List<NextEpisode>,
    settings: Settings,
    spoilerFree: Boolean,
    query: String,
    changeQuery: (String) -> Unit,
    filter: FollowingFilter,
    changeFilter: (FollowingFilter) -> Unit,
    status: SeriesStatus?,
    genre: String?,
    onStatus: (SeriesStatus?) -> Unit,
    onGenre: (String?) -> Unit,
    labels: List<SeriesLabel>,
    labelId: UInt?,
    onLabelFilter: (UInt?) -> Unit,
    onLabels: () -> Unit,
    model: TrackerViewModel,
    enabled: Boolean,
    open: (Series) -> Unit,
    onSearch: () -> Unit,
    onNewEpisodes: () -> Unit,
    onWatchHistory: () -> Unit,
    onPlanned: () -> Unit,
    onToday: () -> Unit,
    savedViews: @Composable () -> Unit,
) {
    val nextBySeries = remember(continueWatching) { continueWatching.associateBy { it.episode.seriesId } }
    val visible by produceState<List<SeriesProgress>?>(null, series, query, filter, labelId, status, genre) {
        value = model.filteredFollowing(series, query, filter, labelId, status, genre)
    }
    val labelsById = remember(labels) { labels.associateBy { it.id } }
    val statuses = remember(series) { series.map { it.series.status }.distinct() }
    val genres = remember(series) { series.flatMap { it.series.genres }.distinct() }
    var selecting by rememberSaveable(query, filter, labelId, status, genre) { mutableStateOf(false) }
    var selectedIds by rememberSaveable(query, filter, labelId, status, genre) { mutableStateOf(longArrayOf()) }
    var chooseLabel by rememberSaveable(query, filter, labelId, status, genre) { mutableStateOf(false) }
    val selected = visible.orEmpty().filter { it.series.id.toLong() in selectedIds }
    val stopSelecting = {
        chooseLabel = false
        selecting = false
        selectedIds = longArrayOf()
    }
    val apply: (LibraryAction) -> Unit = { action ->
        model.applyLibraryAction(selected.map { it.series.id }, action)
        stopSelecting()
    }
    BackHandler(enabled = selecting, onBack = stopSelecting)
    if (chooseLabel) {
        LibraryLabelDialog(
            labels = labels,
            enabled = enabled && selected.isNotEmpty(),
            onDismiss = { chooseLabel = false },
            onChoose = { apply(LibraryAction.AssignLabel(it)) },
        )
    }
    var display by rememberSaveable { mutableStateOf(false) }
    val layout = settings.libraryLayout
    if (display) {
        AlertDialog(
            onDismissRequest = { display = false },
            shape = RectangleShape,
            tonalElevation = 0.dp,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            title = { Text(stringResource(R.string.library_display)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    LibraryLayout.entries.forEach { option ->
                        val title = when (option) {
                            LibraryLayout.CARDS -> R.string.layout_cards
                            LibraryLayout.COMPACT -> R.string.layout_compact
                            LibraryLayout.GRID -> R.string.layout_grid
                        }
                        ActionButton(title, enabled, layout == option) {
                            model.applySettings(settings.copy(libraryLayout = option), showConfirmation = false)
                        }
                    }
                    ActionButton(R.string.sort_rating, enabled, settings.sortByRating) {
                        model.applySettings(settings.copy(sortByRating = !settings.sortByRating), showConfirmation = false)
                    }
                }
            },
            confirmButton = { ActionButton(R.string.confirm) { display = false } },
        )
    }
    val filterCount = listOf(query.isNotBlank(), filter != FollowingFilter.ACTIVE, labelId != null, status != null, genre != null).count { it }
    LazyVerticalGrid(
        columns = if (layout == LibraryLayout.GRID) GridCells.Adaptive(144.dp) else GridCells.Fixed(1),
        contentPadding = screenPadding,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = screenSpacing,
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Column {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { SectionHeading(R.string.nav_following) }
                    ActionButton(R.string.nav_today, enabled, onClick = onToday)
                    MoreMenu(enabled, buildList {
                        add(Choice(R.string.new_episodes, onNewEpisodes))
                        add(Choice(R.string.watch_history, onWatchHistory))
                        add(Choice(R.string.planned_title, onPlanned))
                        add(Choice(R.string.manage_labels, onLabels))
                        add(Choice(R.string.library_display) { display = true })
                        if (visible.orEmpty().isNotEmpty()) add(Choice(R.string.library_select_series) { selecting = true })
                    })
                }
                if (series.isEmpty()) {
                    Subtle(stringResource(R.string.following_empty))
                    ActionButton(R.string.nav_search, primary = true, onClick = onSearch)
                    savedViews()
                } else if (selecting) {
                    BorderedPanel {
                        Subtle(pluralStringResource(R.plurals.library_selected, selected.size, selected.size))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            ActionButton(R.string.library_assign_label, enabled && selected.isNotEmpty() && labels.isNotEmpty()) {
                                chooseLabel = true
                            }
                            ActionButton(
                                R.string.library_pause_selection,
                                enabled && selected.isNotEmpty() && selected.none { it.archived },
                            ) { apply(LibraryAction.Pause) }
                            ActionButton(
                                R.string.library_archive_selection,
                                enabled && selected.isNotEmpty() && selected.all {
                                    it.archived || (it.episodeCount > 0u && it.episodeCount == it.watchedCount + it.skippedCount)
                                },
                            ) { apply(LibraryAction.Archive) }
                            ActionButton(R.string.cancel, onClick = stopSelecting)
                        }
                    }
                } else {
                    Filters(filterCount) {
                        OutlinedTextField(
                            query,
                            changeQuery,
                            Modifier.fillMaxWidth(),
                            shape = RectangleShape,
                            singleLine = true,
                            label = { Text(stringResource(R.string.following_filter_title)) },
                        )
                        FollowingFilter.entries.forEach { choice ->
                            ActionButton(choice.label, primary = filter == choice) { changeFilter(choice) }
                        }
                        CatalogFilters(statuses, genres, status, genre, enabled, onStatus, onGenre)
                        LabelFilter(labels, labelId, enabled, onLabelFilter)
                        savedViews()
                        if (filterCount > 0) ActionButton(R.string.reset_filters, enabled) {
                            changeQuery("")
                            changeFilter(FollowingFilter.ACTIVE)
                            onStatus(null)
                            onGenre(null)
                            onLabelFilter(null)
                        }
                    }
                }
            }
        }
        if (series.isNotEmpty() && visible?.isEmpty() == true) item(span = { GridItemSpan(maxLineSpan) }) {
            val empty = if (filter == FollowingFilter.ARCHIVED && query.isBlank() && labelId == null) {
                R.string.following_archive_empty
            } else {
                R.string.following_filter_empty
            }
            BorderedPanel { Subtle(stringResource(empty)) }
        }
        items(visible.orEmpty(), key = { it.series.id.toLong() }) { progress ->
            val id = progress.series.id.toLong()
            val checked = id in selectedIds
            val interaction = if (selecting) {
                Modifier.toggleable(checked, enabled = enabled, role = Role.Checkbox) {
                    selectedIds = if (it) selectedIds + id else selectedIds.filterNot { selected -> selected == id }.toLongArray()
                }
            } else {
                Modifier.combinedClickable(
                    enabled = enabled,
                    onClick = { open(progress.series) },
                    onLongClickLabel = stringResource(R.string.library_select_series),
                    onLongClick = { selecting = true; selectedIds = longArrayOf(id) },
                )
            }
            var rating by rememberSaveable { mutableStateOf(false) }
            val next = nextBySeries[progress.series.id]?.episode
            if (rating) {
                RatingDialog(R.string.rate_series, progress.rating, { rating = false }) {
                    rating = false
                    model.rate(progress.series.id, null, null, it)
                }
            }
            val menu: @Composable () -> Unit = {
                if (!selecting) MoreMenu(enabled, buildList {
                    if (next != null && layout != LibraryLayout.CARDS) {
                        add(Choice(R.string.mark_watched) { model.markNextWatched(next) })
                    }
                    add(Choice(R.string.rate_series) { rating = true })
                    add(Choice(if (progress.pinned) R.string.unpin_series else R.string.pin_series) {
                        model.setPinned(progress.series, !progress.pinned)
                    })
                    if (!progress.archived) add(Choice(if (progress.paused) R.string.resume_series else R.string.pause_series) {
                        model.setPaused(progress.series, !progress.paused)
                    })
                    add(Choice(R.string.library_select_series) { selecting = true; selectedIds = longArrayOf(id) })
                })
            }
            BorderedPanel(interaction) {
                if (selecting) {
                    Box(
                        Modifier.size(24.dp).border(1.dp, MaterialTheme.colorScheme.outline),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (checked) Box(Modifier.size(14.dp).background(MaterialTheme.colorScheme.primary))
                    }
                }
                if (layout == LibraryLayout.GRID) {
                    Poster(progress.series, model::loadPoster, Modifier.fillMaxWidth().aspectRatio(2f / 3f))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(progress.series.name, Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                        menu()
                    }
                    progress.rating?.let { RatingLabel(it) }
                    LibraryProgress(progress)
                } else if (layout == LibraryLayout.COMPACT) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Poster(progress.series, model::loadPoster, Modifier.size(42.dp, 63.dp))
                        Column(Modifier.weight(1f)) {
                            Text(progress.series.name, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                            if (next != null) EpisodeCode(next.season, next.number)
                            else if (progress.caughtUp) Subtle(stringResource(R.string.following_caught_up))
                            progress.rating?.let { RatingLabel(it) }
                        }
                        menu()
                    }
                } else {
                    SeriesPosterRow(progress.series, model::loadPoster) {
                        Text(progress.series.name, style = MaterialTheme.typography.titleLarge)
                        CatalogDetails(progress.series)
                        progress.series.firstAirDate?.let { Subtle(dateLabel(it)) }
                        if (progress.archived) Subtle(stringResource(R.string.archived))
                        if (progress.paused) Subtle(stringResource(R.string.following_paused))
                        if (progress.pinned) Subtle(stringResource(R.string.series_pinned))
                        if (progress.caughtUp && !progress.archived && !progress.paused) {
                            Subtle(stringResource(R.string.following_caught_up))
                            val premiere = progress.nextPremiere
                            Subtle(
                                if (premiere == null) stringResource(R.string.premiere_date_unknown)
                                else stringResource(R.string.next_premiere_date, dateLabel(premiere)),
                            )
                        }
                        val names = progress.labelIds.mapNotNull { labelsById[it]?.name }
                        if (names.isNotEmpty()) Subtle(names.joinToString(" · "))
                        progress.rating?.let { RatingLabel(it) }
                        LibraryProgress(progress)
                    }
                    if (next != null && !selecting) {
                        val code = stringResource(R.string.episode_code, next.season.toInt(), next.number.toInt())
                        val label = if (spoilerFree) {
                            stringResource(R.string.continue_episode_hidden, code)
                        } else {
                            val name = next.name.ifBlank { stringResource(R.string.untitled_episode) }
                            stringResource(R.string.continue_episode, code, name)
                        }
                        Text(label, style = MaterialTheme.typography.bodyMedium)
                    }
                    if (!selecting) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        Box(Modifier.weight(1f)) {
                            if (next != null) ActionButton(R.string.mark_watched, enabled) { model.markNextWatched(next) }
                        }
                        menu()
                    }
                }
            }
        }
    }
}

@Composable
private fun LibraryProgress(progress: SeriesProgress) {
    val count = progress.watchedCount.toInt()
    Subtle(pluralStringResource(R.plurals.watched_count, count, count, progress.episodeCount.toInt()))
    if (progress.skippedCount > 0u) {
        Subtle(stringResource(R.string.skipped_total, progress.skippedCount.toInt()))
    }
    val fraction = if (progress.episodeCount == 0u) 0f
        else ((progress.watchedCount + progress.skippedCount).toFloat() / progress.episodeCount.toFloat()).coerceIn(0f, 1f)
    Box(
        Modifier.fillMaxWidth().height(4.dp)
            .background(MaterialTheme.colorScheme.outlineVariant)
            .semantics { progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f) },
    ) {
        Box(Modifier.fillMaxWidth(fraction).height(4.dp).background(MaterialTheme.colorScheme.primary))
    }
}

@Composable
private fun LibraryLabelDialog(
    labels: List<SeriesLabel>,
    enabled: Boolean,
    onDismiss: () -> Unit,
    onChoose: (UInt) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.library_assign_label)) },
        text = {
            LazyColumn(Modifier.heightIn(max = 280.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                items(labels, key = { it.id.toLong() }) { label ->
                    SquareButton(label.name, enabled) { onChoose(label.id) }
                }
            }
        },
        confirmButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
    )
}

private val FollowingFilter.label: Int
    get() = when (this) {
        FollowingFilter.ACTIVE -> R.string.following_active
        FollowingFilter.IN_PROGRESS -> R.string.following_in_progress
        FollowingFilter.COMPLETED -> R.string.following_completed
        FollowingFilter.ARCHIVED -> R.string.following_archive
        FollowingFilter.PAUSED -> R.string.following_paused
        FollowingFilter.CAUGHT_UP -> R.string.following_caught_up
        FollowingFilter.SKIPPED -> R.string.skipped
        FollowingFilter.ALL -> R.string.following_all
    }

@Composable
internal fun PlannedPage(
    planned: List<Series>,
    enabled: Boolean,
    model: TrackerViewModel,
    onBack: () -> Unit,
    onSearch: () -> Unit,
    onFollow: (Series) -> Unit,
) {
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.planned_title)
            ActionButton(R.string.nav_search, enabled, onClick = onSearch)
        }
        if (planned.isEmpty()) item {
            BorderedPanel { Subtle(stringResource(R.string.planned_empty)) }
        }
        items(planned, key = { it.id.toLong() }) { series ->
            BorderedPanel {
                SeriesPosterRow(series, model::loadPoster) {
                    Text(series.name, style = MaterialTheme.typography.titleLarge)
                    CatalogDetails(series)
                    series.firstAirDate?.let { Subtle(dateLabel(it)) }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ActionButton(R.string.follow, enabled, primary = true) { onFollow(series) }
                        MoreMenu(enabled, listOf(Choice(R.string.remove_planned) { model.removePlanned(series) }))
                    }
                }
            }
        }
    }
}

@Composable
private fun SeriesPosterRow(
    series: Series,
    loadPoster: suspend (Series) -> ImageBitmap?,
    posterWidth: Dp = 64.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Poster(series, loadPoster, Modifier.width(posterWidth).height(posterWidth * 1.5f))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp), content = content)
    }
}

@Composable
private fun Poster(series: Series, loadPoster: suspend (Series) -> ImageBitmap?, modifier: Modifier) {
    key(series.id, series.posterUrl) {
        val poster by produceState<ImageBitmap?>(null) { value = loadPoster(series) }
        Box(
            modifier
                .background(MaterialTheme.colorScheme.surfaceContainer)
                .border(1.dp, MaterialTheme.colorScheme.outlineVariant),
            contentAlignment = Alignment.Center,
        ) {
            val image = poster
            if (image != null) {
                Image(
                    image,
                    contentDescription = null,
                    modifier = Modifier.matchParentSize().padding(1.dp),
                    contentScale = ContentScale.Crop,
                )
            } else {
                Icon(
                    painterResource(R.drawable.ic_nav_following),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
internal fun SearchScreen(
    state: ScreenState,
    model: TrackerViewModel,
    legacy: Series?,
    open: (Series) -> Unit,
    follow: (Series) -> Unit,
    pair: (Series) -> Unit,
    cancelPairing: () -> Unit,
    onLibrary: () -> Unit,
) {
    var query by rememberSaveable(legacy?.id?.toLong()) { mutableStateOf(legacy?.name ?: state.lastQuery) }
    val focus = LocalFocusManager.current
    val enabled = !state.busy && query.isNotBlank()
    val submit = {
        if (enabled) {
            focus.clearFocus()
            model.search(query)
        }
    }
    val result = state.search
    val following = state.dashboard?.following.orEmpty().map { it.series.id }.toSet()
    val planned = state.dashboard?.planned.orEmpty().map { it.id }.toSet()
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            SectionHeading(R.string.nav_search)
            if (legacy != null) {
                Subtle(stringResource(R.string.pair_search_hint, legacy.name))
                ActionButton(R.string.cancel, !state.busy, onClick = cancelPairing)
            } else {
                ActionButton(R.string.search_library, !state.busy, onClick = onLibrary)
            }
            OutlinedTextField(
                query,
                { query = it },
                Modifier.fillMaxWidth().padding(top = 12.dp),
                shape = RectangleShape,
                singleLine = true,
                label = { Text(stringResource(R.string.search_label)) },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { submit() }),
            )
            ActionButton(R.string.search_submit, enabled, primary = true, onClick = submit)
            if (!state.busy && result != null && result.isEmpty()) Subtle(stringResource(R.string.search_empty))
        }
        items(result.orEmpty(), key = { it.id.toLong() }) { series ->
            val isFollowing = series.id in following
            BorderedPanel {
                SeriesPosterRow(series, model::loadPoster) {
                    Text(series.name, style = MaterialTheme.typography.titleLarge)
                    CatalogDetails(series)
                    series.firstAirDate?.let { Subtle(dateLabel(it)) }
                    if (series.overview.isNotBlank()) {
                        Text(series.overview, maxLines = 5, overflow = TextOverflow.Ellipsis)
                    }
                    val action = when {
                        legacy != null -> R.string.pair_series
                        isFollowing -> R.string.open_series
                        else -> R.string.follow
                    }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ActionButton(action, !state.busy) {
                            when {
                                legacy != null -> pair(series)
                                isFollowing -> open(series)
                                else -> follow(series)
                            }
                        }
                        if (legacy == null && !isFollowing) {
                            if (series.id in planned) {
                                Subtle(stringResource(R.string.status_planned))
                            } else {
                                MoreMenu(!state.busy, listOf(Choice(R.string.save_for_later) { model.saveForLater(series) }))
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun SeriesDetail(
    series: Series,
    episodes: List<EpisodeState>,
    today: String,
    ratings: List<Rating>,
    onRate: (UInt?, UInt?, UInt?) -> Unit,
    onNextWatched: (Episode) -> Unit,
    onDefer: (EpisodeKey, String?) -> Unit,
    watchedSeasons: List<UInt>,
    selectedSeason: UInt?,
    selectSeason: (UInt) -> Unit,
    enabled: Boolean,
    archived: Boolean,
    paused: Boolean,
    pinned: Boolean,
    labels: List<SeriesLabel>,
    labelIds: List<UInt>,
    onLabelChanged: (UInt, Boolean) -> Unit,
    spoilerFree: Boolean,
    premierePolicy: PremierePolicy,
    focusedEpisode: UInt?,
    onEpisodeFocused: () -> Unit,
    loadPoster: suspend (Series) -> ImageBitmap?,
    onBack: () -> Unit,
    onUnfollow: () -> Unit,
    onRefresh: () -> Unit,
    onPair: () -> Unit,
    onWatch: (EpisodeState) -> Unit,
    onPosition: (EpisodeKey, UInt) -> Unit,
    onSkip: (EpisodeKey, Boolean) -> Unit,
    onRewatch: (Episode) -> Unit,
    notes: List<PersonalNote>,
    onEditNote: (EpisodeKey?) -> Unit,
    onWatchThrough: (Episode) -> Unit,
    onPremierePolicyChange: (PremierePolicy) -> Unit,
    onSetAllWatched: (Boolean) -> Unit,
    onSetSeasonWatched: (UInt, Boolean) -> Unit,
    onArchive: (Boolean) -> Unit,
    onPause: (Boolean) -> Unit,
    onPin: (Boolean) -> Unit,
) {
    val grouped = episodes.groupBy { it.episode.season }
    val notesByEpisode = remember(notes) { notes.associateBy { it.episode } }
    val seasons = (grouped.keys + watchedSeasons).sorted()
    val season = selectedSeason?.takeIf { it in seasons }
        ?: seasons.firstOrNull { it > 0u }
        ?: seasons.firstOrNull()
    var skippedOnly by rememberSaveable(series.id.toLong()) { mutableStateOf(false) }
    val skipped = remember(episodes) { episodes.filter { it.skipped } }
    val showingSkipped = skippedOnly && skipped.isNotEmpty() && focusedEpisode == null
    val seasonEpisodes = if (showingSkipped) skipped else grouped[season].orEmpty()
    LaunchedEffect(skipped.isEmpty(), focusedEpisode) {
        if (skipped.isEmpty() || focusedEpisode != null) skippedOnly = false
    }
    val hasUnwatchedEpisodes = episodes.any { !it.watched }
    val complete = episodes.isNotEmpty() && episodes.all { it.watched || it.skipped }
    val hasSeasonUnwatched = seasonEpisodes.any { !it.watched }
    val hasSeasonWatched = season != null && season in watchedSeasons
    val listState = rememberLazyListState()
    LaunchedEffect(focusedEpisode, season, seasonEpisodes, enabled) {
        if (focusedEpisode == null || !enabled) return@LaunchedEffect
        val index = seasonEpisodes.indexOfFirst { it.episode.number == focusedEpisode }
        if (index >= 0) {
            listState.scrollToItem(2 + index)
        }
        onEpisodeFocused()
    }
    var showLabels by rememberSaveable(series.id.toLong()) { mutableStateOf(false) }
    var policyDialog by rememberSaveable(series.id.toLong()) { mutableStateOf(false) }
    var ratingTarget by rememberSaveable(series.id.toLong()) { mutableStateOf<LongArray?>(null) }
    val scores = remember(ratings) { ratings.associate { (it.season to it.number) to it.score } }
    val uri = LocalUriHandler.current
    if (showLabels) AssignSeriesLabels(labels, labelIds, enabled, onLabelChanged) { showLabels = false }
    if (policyDialog) {
        AlertDialog(
            onDismissRequest = { policyDialog = false },
            shape = RectangleShape,
            tonalElevation = 0.dp,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            title = { Text(stringResource(R.string.notifications)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    PremierePolicy.entries.forEach { policy ->
                        ActionButton(policy.label, enabled, premierePolicy == policy) {
                            policyDialog = false
                            if (premierePolicy != policy) onPremierePolicyChange(policy)
                        }
                    }
                }
            },
            confirmButton = { ActionButton(R.string.cancel) { policyDialog = false } },
        )
    }
    ratingTarget?.let { target ->
        val s = target.getOrNull(0)?.toUInt()
        val n = target.getOrNull(1)?.toUInt()
        val title = when {
            n != null -> R.string.rate_episode
            s != null -> R.string.rate_season
            else -> R.string.rate_series
        }
        RatingDialog(title, scores[s to n], { ratingTarget = null }) {
            ratingTarget = null
            onRate(s, n, it)
        }
    }
    LazyColumn(state = listState, contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                ActionButton(R.string.back, enabled, onClick = onBack)
                MoreMenu(enabled, buildList {
                    add(Choice(R.string.rate_series) { ratingTarget = longArrayOf() })
                    add(Choice(R.string.edit_note) { onEditNote(null) })
                    add(Choice(if (pinned) R.string.unpin_series else R.string.pin_series) { onPin(!pinned) })
                    if (!archived) add(Choice(if (paused) R.string.resume_series else R.string.pause_series) { onPause(!paused) })
                    if (labels.isNotEmpty()) add(Choice(R.string.series_labels) { showLabels = true })
                    add(Choice(R.string.notifications) { policyDialog = true })
                    if (hasUnwatchedEpisodes) add(Choice(R.string.mark_all_watched) { onSetAllWatched(true) })
                    if (watchedSeasons.isNotEmpty()) add(Choice(R.string.mark_all_unwatched) { onSetAllWatched(false) })
                    if (archived || complete) add(Choice(if (archived) R.string.unarchive else R.string.archive) { onArchive(!archived) })
                    val catalogUrl = series.catalogUrl
                    if (catalogUrl == null) add(Choice(R.string.pair_series, onPair))
                    else {
                        add(Choice(R.string.refresh, onRefresh))
                        add(Choice(R.string.tvmaze_show) { uri.openUri(catalogUrl) })
                    }
                    add(Choice(R.string.unfollow, onUnfollow))
                })
            }
            SeriesPosterRow(series, loadPoster, posterWidth = 92.dp) {
                Text(series.name, style = MaterialTheme.typography.headlineMedium)
                CatalogDetails(series)
                scores[null to null]?.let { RatingLabel(it) }
                series.firstAirDate?.let { Subtle(dateLabel(it)) }
                if (archived) Subtle(stringResource(R.string.archived))
                if (paused) Subtle(stringResource(R.string.following_paused))
                if (pinned) Subtle(stringResource(R.string.series_pinned))
                if (series.catalogUrl == null) Subtle(stringResource(R.string.legacy_series))
                val names = labels.filter { it.id in labelIds }.map { it.name }
                if (names.isNotEmpty()) Subtle(names.joinToString(" · "))
            }
            if (series.overview.isNotBlank()) {
                var expanded by rememberSaveable(series.id.toLong()) { mutableStateOf(false) }
                Text(
                    series.overview, Modifier.clickable { expanded = !expanded }.padding(vertical = 8.dp),
                    maxLines = if (expanded) Int.MAX_VALUE else 3,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            notesByEpisode[null]?.let { Text(it.text) }
        }
        if (season != null) item {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (skipped.isNotEmpty()) {
                        ActionButton(R.string.skipped, enabled, primary = showingSkipped) { skippedOnly = !showingSkipped }
                    }
                    seasons.forEach { number ->
                        val label = if (number == 0u) stringResource(R.string.specials)
                            else stringResource(R.string.season_n, number.toInt())
                        SquareButton(label, enabled, primary = !showingSkipped && number == season) {
                            skippedOnly = false
                            selectSeason(number)
                        }
                    }
                }
                if (!showingSkipped) {
                    scores[season to null]?.let { RatingLabel(it) }
                    MoreMenu(enabled, buildList {
                        if (seasonEpisodes.isNotEmpty()) add(Choice(R.string.rate_season) { ratingTarget = longArrayOf(season.toLong()) })
                        if (hasSeasonUnwatched) {
                            val label = if (season == 0u) R.string.mark_specials_watched else R.string.mark_season_watched
                            add(Choice(label) { onSetSeasonWatched(season, true) })
                        }
                        if (hasSeasonWatched) {
                            val label = if (season == 0u) R.string.mark_specials_unwatched else R.string.mark_season_unwatched
                            add(Choice(label) { onSetSeasonWatched(season, false) })
                        }
                    })
                }
            }
        }
        if (seasonEpisodes.isEmpty()) item { Subtle(stringResource(R.string.episodes_empty)) }
        items(seasonEpisodes, key = { "${series.id}-${it.episode.season}-${it.episode.number}" }) { item ->
            val ep = item.episode
            val key = EpisodeKey(ep.seriesId, ep.season, ep.number)
            var expanded by rememberSaveable(spoilerFree, item.watched) { mutableStateOf(false) }
            var editing by rememberSaveable { mutableStateOf(false) }
            val hidden = spoilerFree && !item.watched && !expanded
            val pending = !item.watched && !item.skipped
            val eligible = pending && !paused && !archived && ep.airDate?.let { it <= today } == true
            val toggle = { if (pending) onNextWatched(ep) else onWatch(item) }
            if (editing) PositionDialog(item, key, enabled, onPosition) { editing = false }
            EpisodePanel(
                enabled,
                onOpen = { expanded = !expanded },
                onWatch = if (pending) toggle else null,
                onDefer = if (eligible) ({ onDefer(key, it) }) else null,
                actions = buildList {
                    if (hidden) add(Choice(R.string.reveal_episode_details) { expanded = true })
                    add(Choice(R.string.rate_episode) { ratingTarget = longArrayOf(ep.season.toLong(), ep.number.toLong()) })
                    add(Choice(R.string.edit_note) { onEditNote(key) })
                    if (pending) add(Choice(R.string.position_edit) { editing = true })
                    if (item.watched) add(Choice(R.string.record_rewatch) { onRewatch(ep) })
                    else add(Choice(if (item.skipped) R.string.unskip else R.string.skip) { onSkip(key, !item.skipped) })
                    if (!showingSkipped) add(Choice(R.string.mark_watched_through) { onWatchThrough(ep) })
                },
                primary = {
                    ActionButton(if (item.watched) R.string.mark_unwatched else R.string.mark_watched, enabled, onClick = toggle)
                },
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    EpisodeCode(ep.season, ep.number)
                    scores[ep.season to ep.number]?.let { RatingLabel(it) }
                }
                if (!hidden) Text(ep.name.ifBlank { stringResource(R.string.untitled_episode) }, style = MaterialTheme.typography.titleLarge)
                ep.airDate?.let { Subtle(dateLabel(it)) }
                ep.runtimeMinutes?.let { RuntimeLabel(it) }
                if (item.skipped) Text(stringResource(R.string.skipped), color = MaterialTheme.colorScheme.primary)
                if (item.watched) Subtle(stringResource(R.string.watched))
                item.positionMinutes?.let { PositionBar(it, ep.runtimeMinutes) }
                if (expanded && ep.overview.isNotBlank()) Text(ep.overview)
                notesByEpisode[key]?.let { Text(it.text) }
            }
        }
    }
}

private val PremierePolicy.label: Int
    get() = when (this) {
        PremierePolicy.EVERY_EPISODE -> R.string.premiere_every_episode
        PremierePolicy.SEASON_PREMIERE -> R.string.premiere_season_only
        PremierePolicy.MUTED -> R.string.premiere_muted
    }

@Composable
internal fun CalendarScreen(
    premieres: List<Premiere>,
    changes: List<PremiereChange>,
    spoilerFree: Boolean,
    weekOnly: Boolean,
    hidePaused: Boolean,
    enabled: Boolean,
    refresh: () -> Unit,
    changeOptions: (Boolean, Boolean) -> Unit,
    onExport: (EpisodeKey?) -> Unit,
    open: (EpisodeKey) -> Unit,
) {
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { SectionHeading(R.string.nav_calendar) }
                MoreMenu(enabled, buildList {
                    add(Choice(R.string.refresh, refresh))
                    if (weekOnly && premieres.isNotEmpty()) add(Choice(R.string.export_calendar_week) { onExport(null) })
                })
            }
            val days = if (weekOnly) 7 else 90
            Subtle(pluralStringResource(R.plurals.calendar_range, days, days))
            Filters(listOf(weekOnly, hidePaused).count { it }) {
                SquareButton(pluralStringResource(R.plurals.calendar_days, 7, 7), enabled, primary = weekOnly) {
                    if (!weekOnly) changeOptions(true, hidePaused)
                }
                SquareButton(pluralStringResource(R.plurals.calendar_days, 90, 90), enabled, primary = !weekOnly) {
                    if (weekOnly) changeOptions(false, hidePaused)
                }
                ActionButton(R.string.calendar_hide_paused, enabled, primary = hidePaused) {
                    changeOptions(weekOnly, !hidePaused)
                }
            }
        }
        if (changes.isNotEmpty()) {
            item { Text(stringResource(R.string.premiere_changes), style = MaterialTheme.typography.titleMedium) }
            items(changes, key = { "change-${it.id}" }) { change ->
                BorderedPanel(Modifier.clickable(enabled = enabled) { open(change.key) }) {
                    Text(change.seriesName, style = MaterialTheme.typography.titleLarge)
                    EpisodeCode(change.key.season, change.key.number)
                    Subtle(premiereChangeLabel(LocalContext.current, change))
                }
            }
        }
        if (premieres.isEmpty()) item {
            BorderedPanel { Subtle(stringResource(R.string.calendar_empty)) }
        }
        premieres.groupBy { it.episode.airDate }.forEach { (date, entries) ->
            item {
                if (date != null) {
                    Text(dateLabel(date), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 6.dp))
                }
            }
            items(entries, key = { "${it.episode.seriesId}-${it.episode.season}-${it.episode.number}" }) { entry ->
                val ep = entry.episode
                val key = EpisodeKey(ep.seriesId, ep.season, ep.number)
                BorderedPanel(Modifier.clickable(enabled = enabled) { open(key) }) {
                    Text(entry.seriesName, style = MaterialTheme.typography.titleLarge)
                    EpisodeCode(ep.season, ep.number)
                    if (!spoilerFree || entry.watched) {
                        Text(ep.name.ifBlank { stringResource(R.string.untitled_episode) })
                    }
                    if (entry.watched) Subtle(stringResource(R.string.watched))
                    ActionButton(R.string.export_calendar_episode, enabled) { onExport(key) }
                }
            }
        }
    }
}

@Composable
internal fun EpisodeCode(season: UInt, number: UInt) {
    Text(
        stringResource(R.string.episode_code, season.toInt(), number.toInt()),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        fontFamily = FontFamily.Monospace,
    )
}

@Composable
internal fun dateLabel(date: String): String = dateLabel(date, LocalConfiguration.current.locales[0])
