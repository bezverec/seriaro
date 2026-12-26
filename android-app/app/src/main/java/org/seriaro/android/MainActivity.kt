package org.seriaro.android

import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings as AndroidSettings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds
import org.seriaro.core.EpisodeKey
import org.seriaro.core.FollowingFilter
import org.seriaro.core.Language
import org.seriaro.core.NavigationTab
import org.seriaro.core.PremierePolicy
import org.seriaro.core.Series
import org.seriaro.core.ViewOptions
import org.seriaro.core.SeriesStatus
import org.seriaro.core.ThemeMode
import org.seriaro.core.ThemeSettings

class MainActivity : ComponentActivity() {
    private val model by viewModels<TrackerViewModel>()
    private var episodeLink by mutableStateOf<EpisodeKey?>(null)
    private var openBackupSettings by mutableStateOf(false)
    private var openWeeklyCalendar by mutableStateOf(false)
    private var sharedSeriesText by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState?.getBoolean("episode_link_consumed") != true) {
            episodeLink = intent.readEpisodeLink()
        }
        openBackupSettings = savedInstanceState?.getBoolean("backup_settings_pending")
            ?: (intent.action == PremiereWorker.OPEN_BACKUP_SETTINGS)
        openWeeklyCalendar = savedInstanceState?.getBoolean("weekly_calendar_pending")
            ?: (intent.action == PremiereWorker.OPEN_WEEKLY_CALENDAR)
        sharedSeriesText = if (savedInstanceState == null) intent.readSharedSeriesText()
        else savedInstanceState.getString("shared_series_text")
        enableEdgeToEdge()
        PremiereWorker.schedule(this)
        setContent {
            val state by model.state.collectAsStateWithLifecycle()
            val settings = state.dashboard?.settings
            val baseContext = LocalContext.current
            val baseConfiguration = LocalConfiguration.current
            val localized = remember(baseContext, baseConfiguration, settings?.language) {
                val configured = baseContext.localized(settings?.language ?: Language.EN)
                object : ContextWrapper(baseContext) {
                    override fun getResources() = configured.resources
                }
            }
            val theme = settings?.theme ?: ThemeSettings(ThemeMode.SYSTEM, "#F97316")
            val dark = useDarkTheme(theme.mode)
            SideEffect {
                val controller = WindowCompat.getInsetsController(window, window.decorView)
                controller.isAppearanceLightStatusBars = !dark
                controller.isAppearanceLightNavigationBars = !dark
            }
            CompositionLocalProvider(
                LocalContext provides localized,
                LocalConfiguration provides localized.resources.configuration,
            ) {
                SeriesTheme(theme, state.darkAccentText) {
                    TrackerScreen(
                        state, model, episodeLink,
                        onLinkConsumed = { episodeLink = null },
                        openBackupSettings = openBackupSettings,
                        onBackupSettingsOpened = { openBackupSettings = false },
                        openWeeklyCalendar = openWeeklyCalendar,
                        onWeeklyCalendarOpened = { openWeeklyCalendar = false },
                        sharedSeriesText = sharedSeriesText,
                        onSharedSeriesDismissed = { sharedSeriesText = null },
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        episodeLink = intent.readEpisodeLink()
        openBackupSettings = intent.action == PremiereWorker.OPEN_BACKUP_SETTINGS
        openWeeklyCalendar = intent.action == PremiereWorker.OPEN_WEEKLY_CALENDAR
        sharedSeriesText = intent.readSharedSeriesText()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean("episode_link_consumed", episodeLink == null)
        outState.putBoolean("backup_settings_pending", openBackupSettings)
        outState.putBoolean("weekly_calendar_pending", openWeeklyCalendar)
        outState.putString("shared_series_text", sharedSeriesText)
        super.onSaveInstanceState(outState)
    }

    override fun onResume() {
        super.onResume()
        model.updateFromLocal()
    }
}

internal val NavigationTab.label: Int
    get() = when (this) {
        NavigationTab.CALENDAR -> R.string.nav_calendar
        NavigationTab.SEARCH -> R.string.nav_search
        NavigationTab.FOLLOWING -> R.string.nav_following
        NavigationTab.SETTINGS -> R.string.nav_settings
    }

private val NavigationTab.icon: Int
    get() = when (this) {
        NavigationTab.CALENDAR -> R.drawable.ic_nav_calendar
        NavigationTab.SEARCH -> R.drawable.ic_nav_search
        NavigationTab.FOLLOWING -> R.drawable.ic_nav_following
        NavigationTab.SETTINGS -> R.drawable.ic_nav_settings
    }

private enum class PendingAction(val message: Int) {
    UPLOAD_DAV(R.string.confirm_upload),
    UNFOLLOW(R.string.confirm_unfollow),
    MARK_ALL_WATCHED(R.string.confirm_mark_all_watched),
    MARK_ALL_UNWATCHED(R.string.confirm_mark_all_unwatched),
    MARK_SEASON_WATCHED(R.string.confirm_mark_season_watched),
    MARK_SEASON_UNWATCHED(R.string.confirm_mark_season_unwatched),
    WATCH_THROUGH(R.string.confirm_mark_watched_through),
}

private enum class LibraryPage { FOLLOWING, TODAY, NEW_EPISODES, WATCH_HISTORY, WATCH_STATISTICS, LABELS, PLANNED }

private enum class LibraryExport { CALENDAR, HISTORY }

@Composable
private fun TrackerScreen(
    state: ScreenState,
    model: TrackerViewModel,
    episodeLink: EpisodeKey?,
    onLinkConsumed: () -> Unit,
    openBackupSettings: Boolean,
    onBackupSettingsOpened: () -> Unit,
    openWeeklyCalendar: Boolean,
    onWeeklyCalendarOpened: () -> Unit,
    sharedSeriesText: String?,
    onSharedSeriesDismissed: () -> Unit,
) {
    var page by rememberSaveable { mutableStateOf(NavigationTab.FOLLOWING) }
    var pairingOrigin by rememberSaveable { mutableStateOf(NavigationTab.FOLLOWING) }
    var followingQuery by rememberSaveable { mutableStateOf("") }
    var followingFilter by rememberSaveable { mutableStateOf(FollowingFilter.ACTIVE) }
    var followingLabel by rememberSaveable { mutableStateOf<Long?>(null) }
    var followingStatus by rememberSaveable { mutableStateOf<SeriesStatus?>(null) }
    var followingGenre by rememberSaveable { mutableStateOf<String?>(null) }
    var offlineSearch by rememberSaveable { mutableStateOf(false) }
    var offlineQuery by rememberSaveable { mutableStateOf("") }
    var plannedMatch by rememberSaveable { mutableStateOf<Long?>(null) }
    var libraryPage by rememberSaveable { mutableStateOf(LibraryPage.FOLLOWING) }
    var initialPageChosen by rememberSaveable { mutableStateOf(false) }
    var action by rememberSaveable { mutableStateOf<PendingAction?>(null) }
    var mergeFile by rememberSaveable { mutableStateOf(true) }
    var backupUri by rememberSaveable { mutableStateOf<Uri?>(null) }
    var libraryExportUri by rememberSaveable { mutableStateOf<Uri?>(null) }
    var libraryExport by rememberSaveable { mutableStateOf<LibraryExport?>(null) }
    var calendarExportEpisode by rememberSaveable { mutableStateOf<LongArray?>(null) }
    var calendarExportHidePaused by rememberSaveable { mutableStateOf(false) }
    var legacyId by rememberSaveable { mutableStateOf<Long?>(null) }
    var pairingId by rememberSaveable { mutableStateOf<Long?>(null) }
    val legacy = state.dashboard?.following?.firstOrNull { it.series.id.toLong() == legacyId }?.series
    val selected = state.search?.firstOrNull { it.id.toLong() == pairingId }
    var showDetail by rememberSaveable { mutableStateOf(false) }
    var selectedSeason by rememberSaveable { mutableStateOf<Int?>(null) }
    var throughNumber by rememberSaveable { mutableStateOf<Int?>(null) }
    var focusSeriesId by rememberSaveable { mutableStateOf<Long?>(null) }
    var focusEpisodeNumber by rememberSaveable { mutableStateOf<Int?>(null) }
    val closeDetail = {
        showDetail = false
        model.closeDetail()
    }
    val openSeries: (Series) -> Unit = {
        selectedSeason = null
        focusEpisodeNumber = null
        showDetail = true
        model.show(it)
    }
    val openEpisode: (Series, EpisodeKey) -> Unit = { series, key ->
        openSeries(series)
        selectedSeason = key.season.toInt()
        focusSeriesId = key.seriesId.toLong()
        focusEpisodeNumber = key.number.toInt()
    }
    var expandBackup by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(openBackupSettings) {
        if (openBackupSettings) {
            page = NavigationTab.SETTINGS
            showDetail = false
            action = null
            expandBackup = true
            onBackupSettingsOpened()
        }
    }
    val hasDashboard = state.dashboard != null
    LaunchedEffect(openWeeklyCalendar, hasDashboard, state.busy) {
        if (openWeeklyCalendar && hasDashboard && !state.busy) {
            page = NavigationTab.CALENDAR
            libraryPage = LibraryPage.FOLLOWING
            closeDetail()
            action = null
            legacyId = null
            pairingId = null
            onWeeklyCalendarOpened()
            model.setCalendarOptions(weekOnly = true, hidePaused = state.calendarHidePaused)
        }
    }
    LaunchedEffect(hasDashboard) {
        if (hasDashboard && !initialPageChosen) {
            initialPageChosen = true
            if (state.dashboard.settings.startOnToday &&
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.FOLLOWING &&
                episodeLink == null && !openBackupSettings && !openWeeklyCalendar
            ) {
                libraryPage = LibraryPage.TODAY
            }
        }
    }
    LaunchedEffect(libraryPage, hasDashboard) {
        if (!hasDashboard) return@LaunchedEffect
        when (libraryPage) {
            LibraryPage.NEW_EPISODES -> model.loadNewEpisodes()
            LibraryPage.WATCH_HISTORY -> model.loadWatchHistory()
            LibraryPage.WATCH_STATISTICS -> model.loadWatchStatistics()
            LibraryPage.FOLLOWING, LibraryPage.TODAY, LibraryPage.LABELS, LibraryPage.PLANNED -> Unit
        }
    }
    LaunchedEffect(episodeLink, state.dashboard, state.busy) {
        if (episodeLink == null || state.busy || state.dashboard == null) return@LaunchedEffect
        val series = state.dashboard.following.firstOrNull { it.series.id == episodeLink.seriesId }?.series
        if (series != null) {
            page = NavigationTab.FOLLOWING
            libraryPage = LibraryPage.FOLLOWING
            action = null
            legacyId = null
            pairingId = null
            openEpisode(series, episodeLink)
        }
        onLinkConsumed()
    }
    val cancelPairing = {
        page = pairingOrigin
        legacyId = null
        pairingId = null
        if (legacy != null && !state.busy) openSeries(legacy)
    }
    val closePlanned = {
        if (plannedMatch != null) page = NavigationTab.SEARCH
        plannedMatch = null
        libraryPage = LibraryPage.FOLLOWING
    }
    val hasInternalBack = action != null || pairingId != null || showDetail ||
        legacy != null || page != NavigationTab.FOLLOWING || libraryPage != LibraryPage.FOLLOWING
    BackHandler(enabled = hasInternalBack) {
        when {
            action != null -> action = null
            pairingId != null -> pairingId = null
            showDetail -> closeDetail()
            legacy != null -> cancelPairing()
            page != NavigationTab.FOLLOWING -> page = NavigationTab.FOLLOWING
            libraryPage == LibraryPage.PLANNED -> closePlanned()
            libraryPage == LibraryPage.WATCH_STATISTICS -> libraryPage = LibraryPage.WATCH_HISTORY
            libraryPage != LibraryPage.FOLLOWING -> libraryPage = LibraryPage.FOLLOWING
        }
    }
    val context = LocalContext.current
    val exportName = stringResource(R.string.backup_filename)
    val openBackup = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        backupUri = uri
    }
    LaunchedEffect(backupUri, state.busy, hasDashboard) {
        val uri = backupUri ?: return@LaunchedEffect
        if (!state.busy && hasDashboard) {
            backupUri = null
            model.previewDocument(uri, mergeFile)
        }
    }
    val createBackup = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri != null) model.exportDocument(uri)
    }
    val createCalendar = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/calendar")) { uri ->
        libraryExport = LibraryExport.CALENDAR
        libraryExportUri = uri
    }
    val createHistoryCsv = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/csv")) { uri ->
        libraryExport = LibraryExport.HISTORY
        libraryExportUri = uri
    }
    LaunchedEffect(libraryExportUri, libraryExport, state.busy, hasDashboard) {
        val uri = libraryExportUri ?: return@LaunchedEffect
        val export = libraryExport ?: return@LaunchedEffect
        if (!state.busy && hasDashboard) {
            libraryExportUri = null
            libraryExport = null
            when (export) {
                LibraryExport.CALENDAR -> {
                    val key = calendarExportEpisode?.let { EpisodeKey(it[0].toUInt(), it[1].toUInt(), it[2].toUInt()) }
                    model.exportCalendar(uri, key, calendarExportHidePaused)
                }
                LibraryExport.HISTORY -> model.exportWatchHistory(uri)
            }
        }
    }
    val notificationSettings = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        PremiereWorker.checkSoon(context)
    }

    state.editingNote?.takeIf { showDetail && state.detail?.id == it.seriesId }?.let { note ->
        NoteEditor(note, !state.busy, model::saveNote, model::dismissNote)
    }

    state.reviewedBackup?.let { backup ->
        BackupPreviewDialog(
            backup = backup,
            enabled = !state.busy,
            error = state.message?.takeUnless { it.autoDismiss },
            onDismiss = model::dismissBackupPreview,
            onRestore = model::restoreReviewedBackup,
        )
    }

    action?.let { pending ->
        AlertDialog(
            onDismissRequest = { action = null },
            title = { Text(stringResource(R.string.confirm_title)) },
            text = { Text(stringResource(pending.message)) },
            shape = RectangleShape,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            tonalElevation = 0.dp,
            confirmButton = {
                ActionButton(R.string.confirm, !state.busy, primary = true) {
                    action = null
                    when (pending) {
                        PendingAction.UPLOAD_DAV -> model.uploadWebDav()
                        PendingAction.MARK_ALL_WATCHED, PendingAction.MARK_ALL_UNWATCHED -> {
                            state.detail?.let { model.setEpisodesWatched(it, null, pending == PendingAction.MARK_ALL_WATCHED) }
                        }
                        PendingAction.MARK_SEASON_WATCHED, PendingAction.MARK_SEASON_UNWATCHED -> {
                            val series = state.detail
                            val season = selectedSeason?.toUInt()
                            if (series != null && season != null) {
                                model.setEpisodesWatched(series, season, pending == PendingAction.MARK_SEASON_WATCHED)
                            }
                        }
                        PendingAction.WATCH_THROUGH -> {
                            val series = state.detail
                            val season = selectedSeason?.toUInt()
                            val number = throughNumber?.toUInt()
                            if (series != null && season != null && number != null) {
                                model.markWatchedThrough(EpisodeKey(series.id, season, number))
                            }
                        }
                        PendingAction.UNFOLLOW -> {
                            state.detail?.let(model::unfollow)
                            showDetail = false
                        }
                    }
                }
            },
            dismissButton = { ActionButton(R.string.cancel) { action = null } },
        )
    }

    if (legacy != null && selected != null) {
        AlertDialog(
            onDismissRequest = { pairingId = null },
            title = { Text(stringResource(R.string.pair_series)) },
            text = { Text(stringResource(R.string.pair_confirm, legacy.name, selected.name)) },
            shape = RectangleShape,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            tonalElevation = 0.dp,
            confirmButton = {
                ActionButton(R.string.confirm, !state.busy, primary = true) {
                    pairingId = null
                    selectedSeason = null
                    showDetail = true
                    model.relink(legacy, selected)
                }
            },
            dismissButton = { ActionButton(R.string.cancel) { pairingId = null } },
        )
    }

    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(Modifier.windowInsetsPadding(WindowInsets.safeDrawing)) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleMedium)
                Row(
                    Modifier.fillMaxWidth().selectableGroup(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val order = state.dashboard?.settings?.navigationOrder ?: NavigationTab.entries
                    order.forEach { candidate ->
                        val active = page == candidate
                        val colors = MaterialTheme.colorScheme
                        Box(
                            Modifier.weight(1f).height(48.dp)
                                .border(1.dp, colors.outline)
                                .background(if (active) colors.primary else colors.surface)
                                .selectable(selected = active, role = Role.Tab) {
                                    page = candidate
                                    libraryPage = LibraryPage.FOLLOWING
                                    plannedMatch = null
                                    showDetail = false
                                    legacyId = null
                                    pairingId = null
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                painterResource(candidate.icon),
                                contentDescription = stringResource(candidate.label),
                                tint = if (active) colors.onPrimary else colors.onSurface,
                            )
                        }
                    }
                }
            }
            if (state.busy) {
                Box(Modifier.fillMaxWidth().height(2.dp).background(MaterialTheme.colorScheme.primary))
            } else {
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            }
            state.message?.let { message ->
                StatusMessageBanner(message, !state.busy, model::dismissMessage, model::undoWatchChange)
            }

            val dashboard = state.dashboard
            val detail = state.detail
            val detailProgress = dashboard?.following?.firstOrNull { it.series.id == detail?.id }
            val canAct = !state.busy
            val followSeries: (Series) -> Unit = {
                selectedSeason = null
                showDetail = true
                model.follow(it)
            }
            if (sharedSeriesText != null && dashboard != null) {
                key(sharedSeriesText) {
                    SharedSeriesDialog(
                        text = sharedSeriesText,
                        following = dashboard.following,
                        planned = dashboard.planned,
                        enabled = canAct,
                        load = model::sharedSeries,
                        onDismiss = onSharedSeriesDismissed,
                        onOpen = { series ->
                            onSharedSeriesDismissed()
                            openSeries(series)
                        },
                        onFollow = { series ->
                            onSharedSeriesDismissed()
                            followSeries(series)
                        },
                        onPlan = { series ->
                            onSharedSeriesDismissed()
                            model.saveForLater(series)
                        },
                    )
                }
            }
            when {
                dashboard == null -> Column(Modifier.padding(16.dp)) {
                    if (state.busy) Text(stringResource(R.string.loading))
                    else ActionButton(R.string.retry, onClick = model::reload)
                }
                showDetail && detail != null -> SeriesDetail(
                    series = detail,
                    episodes = state.episodes,
                    ratings = state.ratings,
                    today = dashboard.today.date,
                    onRate = { season, number, score -> model.rate(detail.id, season, number, score) },
                    onNextWatched = model::markNextWatched,
                    onDefer = model::deferEpisode,
                    watchedSeasons = state.watchedSeasons,
                    selectedSeason = selectedSeason?.toUInt(),
                    selectSeason = { selectedSeason = it.toInt() },
                    enabled = canAct,
                    archived = detailProgress?.archived == true,
                    paused = detailProgress?.paused == true,
                    pinned = detailProgress?.pinned == true,
                    labels = dashboard.labels,
                    labelIds = detailProgress?.labelIds.orEmpty(),
                    onLabelChanged = { id, assigned -> model.setSeriesLabel(detail, id, assigned) },
                    spoilerFree = dashboard.settings.spoilerFree,
                    premierePolicy = detailProgress?.premierePolicy ?: PremierePolicy.EVERY_EPISODE,
                    focusedEpisode = focusEpisodeNumber?.toUInt()?.takeIf { focusSeriesId == detail.id.toLong() },
                    onEpisodeFocused = { focusEpisodeNumber = null },
                    loadPoster = model::loadPoster,
                    onBack = closeDetail,
                    onUnfollow = { action = PendingAction.UNFOLLOW },
                    onRefresh = { model.refresh(detail) },
                    onPair = {
                        pairingOrigin = page
                        legacyId = detail.id.toLong()
                        page = NavigationTab.SEARCH
                        showDetail = false
                        model.search(detail.name)
                    },
                    onWatch = model::watched,
                    onPosition = model::setPosition,
                    onSkip = model::setSkipped,
                    onRewatch = model::recordRewatch,
                    notes = state.notes,
                    onEditNote = { model.editNote(detail.id, it) },
                    onWatchThrough = { episode ->
                        selectedSeason = episode.season.toInt()
                        throughNumber = episode.number.toInt()
                        action = PendingAction.WATCH_THROUGH
                    },
                    onPremierePolicyChange = { model.setPremierePolicy(detail, it) },
                    onSetAllWatched = { watched ->
                        action = if (watched) PendingAction.MARK_ALL_WATCHED else PendingAction.MARK_ALL_UNWATCHED
                    },
                    onSetSeasonWatched = { season, watched ->
                        selectedSeason = season.toInt()
                        action = if (watched) PendingAction.MARK_SEASON_WATCHED else PendingAction.MARK_SEASON_UNWATCHED
                    },
                    onArchive = { model.setArchived(detail, it) },
                    onPause = { model.setPaused(detail, it) },
                    onPin = { model.setPinned(detail, it) },
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.TODAY -> TodayPage(
                    today = dashboard.today,
                    returns = dashboard.seasonReturns,
                    onRestore = { id ->
                        dashboard.following.firstOrNull { it.series.id == id }?.let {
                            model.setArchived(it.series, false)
                        }
                    },
                    sections = dashboard.settings.todaySections,
                    onDefer = model::deferEpisode,
                    timeBudget = state.timeBudget,
                    viewingOptions = state.viewingOptions,
                    onTimeBudget = model::setTimeBudget,
                    spoilerFree = dashboard.settings.spoilerFree,
                    enabled = canAct,
                    onBack = { libraryPage = LibraryPage.FOLLOWING },
                    onOpen = { key ->
                        dashboard.following.firstOrNull { it.series.id == key.seriesId }?.let {
                            openEpisode(it.series, key)
                        }
                    },
                    onWatch = model::markNextWatched,
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.NEW_EPISODES -> NewEpisodesPage(
                    entries = state.newEpisodes,
                    newestFirst = state.newestFirst,
                    pinnedOnly = state.pinnedOnly,
                    showDeferred = state.showDeferred,
                    onShowDeferred = { model.loadNewEpisodes(deferred = it) },
                    savedViews = {
                        SavedViewsControl(
                            views = dashboard.savedViews.filter { it.options is ViewOptions.Queue },
                            enabled = canAct,
                            onApply = { view ->
                                val options = view.options as ViewOptions.Queue
                                model.loadNewEpisodes(options.newestFirst, options.pinnedOnly, view.labelId, options.deferred)
                            },
                            onSave = { name ->
                                model.saveView(name, state.queueLabel, ViewOptions.Queue(state.newestFirst, state.pinnedOnly, state.showDeferred))
                            },
                            onRemove = model::removeView,
                        )
                    },
                    labels = dashboard.labels,
                    labelId = state.queueLabel,
                    onLabelFilter = { model.loadNewEpisodes(labelId = it) },
                    spoilerFree = dashboard.settings.spoilerFree,
                    enabled = canAct,
                    onBack = { libraryPage = LibraryPage.FOLLOWING },
                    onSort = { model.loadNewEpisodes(newestFirst = it) },
                    onFilter = { model.loadNewEpisodes(pinnedOnly = it) },
                    onOpen = { key ->
                        dashboard.following.firstOrNull { it.series.id == key.seriesId }?.let {
                            openEpisode(it.series, key)
                        }
                    },
                    onWatch = model::markNextWatched,
                    onDefer = model::deferEpisode,
                    onResume = model::resumeEpisode,
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.WATCH_STATISTICS -> WatchStatisticsPage(
                    statistics = state.watchStatistics,
                    topRated = dashboard.topRated,
                    review = state.yearReview,
                    onYear = model::loadYear,
                    enabled = canAct,
                    onBack = { libraryPage = LibraryPage.WATCH_HISTORY },
                    onRetry = model::loadWatchStatistics,
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.WATCH_HISTORY -> WatchHistoryPage(
                    state = state,
                    model = model,
                    onBack = { libraryPage = LibraryPage.FOLLOWING },
                    onStatistics = { libraryPage = LibraryPage.WATCH_STATISTICS },
                    onExport = { createHistoryCsv.launch("seriaro-watch-history.csv") },
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.LABELS -> LabelsPage(
                    labels = dashboard.labels,
                    editor = state.labelEditor,
                    enabled = canAct,
                    model = model,
                    onBack = { libraryPage = LibraryPage.FOLLOWING },
                )
                page == NavigationTab.FOLLOWING && libraryPage == LibraryPage.PLANNED -> PlannedPage(
                    planned = plannedMatch?.let { id -> dashboard.planned.filter { it.id.toLong() == id } } ?: dashboard.planned,
                    enabled = canAct,
                    model = model,
                    onBack = closePlanned,
                    onSearch = { page = NavigationTab.SEARCH },
                    onFollow = followSeries,
                )
                page == NavigationTab.FOLLOWING -> FollowingPage(
                    series = dashboard.following,
                    continueWatching = dashboard.continueWatching,
                    settings = dashboard.settings,
                    spoilerFree = dashboard.settings.spoilerFree,
                    query = followingQuery,
                    changeQuery = { followingQuery = it },
                    filter = followingFilter,
                    changeFilter = { followingFilter = it },
                    status = followingStatus,
                    genre = followingGenre,
                    onStatus = { followingStatus = it },
                    onGenre = { followingGenre = it },
                    labels = dashboard.labels,
                    labelId = followingLabel?.toUInt()?.takeIf { id -> dashboard.labels.any { it.id == id } },
                    onLabelFilter = { followingLabel = it?.toLong() },
                    onLabels = { libraryPage = LibraryPage.LABELS },
                    model = model,
                    enabled = canAct,
                    open = openSeries,
                    onSearch = {
                        page = NavigationTab.SEARCH
                        showDetail = false
                    },
                    onNewEpisodes = { libraryPage = LibraryPage.NEW_EPISODES },
                    onWatchHistory = { libraryPage = LibraryPage.WATCH_HISTORY },
                    onPlanned = {
                        plannedMatch = null
                        libraryPage = LibraryPage.PLANNED
                    },
                    onToday = { libraryPage = LibraryPage.TODAY },
                    savedViews = {
                        SavedViewsControl(
                            views = dashboard.savedViews.filter { it.options is ViewOptions.Following },
                            enabled = canAct,
                            onApply = { view ->
                                val options = view.options as ViewOptions.Following
                                followingQuery = options.query
                                followingFilter = options.filter
                                followingLabel = view.labelId?.toLong()
                                followingStatus = options.status
                                followingGenre = options.genre
                            },
                            onSave = { name ->
                                val activeLabel = followingLabel?.toUInt()?.takeIf { id -> dashboard.labels.any { it.id == id } }
                                model.saveView(
                                    name,
                                    activeLabel,
                                    ViewOptions.Following(followingQuery, followingFilter, followingStatus, followingGenre),
                                )
                            },
                            onRemove = model::removeView,
                        )
                    },
                )
                page == NavigationTab.SEARCH && offlineSearch && legacy == null -> OfflineSearchPage(
                    query = offlineQuery,
                    onQuery = { offlineQuery = it },
                    spoilerFree = dashboard.settings.spoilerFree,
                    enabled = canAct,
                    model = model,
                    onCatalog = { offlineSearch = false },
                    onOpen = { match ->
                        if (match.planned) {
                            plannedMatch = match.seriesId.toLong()
                            page = NavigationTab.FOLLOWING
                            libraryPage = LibraryPage.PLANNED
                        } else {
                            val series = dashboard.following.firstOrNull { it.series.id == match.seriesId }?.series
                            if (series != null) {
                                val key = match.episode
                                if (key == null) openSeries(series) else openEpisode(series, key)
                            }
                        }
                    },
                )
                page == NavigationTab.SEARCH -> SearchScreen(
                    state, model, legacy, openSeries, followSeries,
                    pair = { pairingId = it.id.toLong() },
                    cancelPairing = cancelPairing,
                    onLibrary = { offlineSearch = true },
                )
                page == NavigationTab.CALENDAR -> CalendarScreen(
                    premieres = dashboard.upcoming,
                    changes = dashboard.premiereChanges,
                    spoilerFree = dashboard.settings.spoilerFree,
                    weekOnly = state.calendarWeekOnly,
                    hidePaused = state.calendarHidePaused,
                    enabled = canAct,
                    refresh = model::refreshCalendar,
                    changeOptions = model::setCalendarOptions,
                    onExport = { key ->
                        calendarExportEpisode = key?.let {
                            longArrayOf(it.seriesId.toLong(), it.season.toLong(), it.number.toLong())
                        }
                        calendarExportHidePaused = state.calendarHidePaused
                        createCalendar.launch("seriaro-premieres.ics")
                    },
                    open = { key ->
                        dashboard.following.firstOrNull { it.series.id == key.seriesId }?.let {
                            openEpisode(it.series, key)
                        }
                    },
                )
                page == NavigationTab.SETTINGS -> SettingsScreen(
                    expandBackup = expandBackup,
                    onExpanded = { expandBackup = false },
                    settings = dashboard.settings,
                    state = state,
                    model = model,
                    onExport = { createBackup.launch(exportName) },
                    onImport = { merge ->
                        mergeFile = merge
                        openBackup.launch(arrayOf("*/*"))
                    },
                    onUpload = { action = PendingAction.UPLOAD_DAV },
                    onDownload = model::previewWebDav,
                    onNotifications = {
                        notificationSettings.launch(
                            Intent(AndroidSettings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(AndroidSettings.EXTRA_APP_PACKAGE, context.packageName),
                        )
                    },
                )
            }
        }
    }
}

private const val STATUS_MESSAGE_TIMEOUT_MILLIS = 5_000L
private const val UNDO_TIMEOUT_MILLIS = 8_000L

@Composable
private fun StatusMessageBanner(
    message: UiMessage,
    enabled: Boolean,
    onDismiss: (UiMessage) -> Unit,
    onUndo: (UiMessage) -> Unit,
) {
    val accessibility = LocalAccessibilityManager.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val dismiss by rememberUpdatedState(onDismiss)
    LaunchedEffect(message, accessibility, lifecycle) {
        if (!message.autoDismiss) return@LaunchedEffect
        val baseTimeout = if (message.canUndo) UNDO_TIMEOUT_MILLIS else STATUS_MESSAGE_TIMEOUT_MILLIS
        val timeout = accessibility?.calculateRecommendedTimeoutMillis(
            baseTimeout,
            containsText = true,
            containsControls = true,
        ) ?: baseTimeout
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            delay(timeout.milliseconds)
            dismiss(message)
        }
    }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(message.text),
            Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
        )
        if (message.canUndo) {
            ActionButton(R.string.undo_action, enabled) { onUndo(message) }
        } else {
            ActionButton(R.string.dismiss) { onDismiss(message) }
        }
    }
}
