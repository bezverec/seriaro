package org.seriaro.android

import android.app.Application
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.annotation.StringRes
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.seriaro.core.BackupPreview
import org.seriaro.core.BulkWatchUndo
import org.seriaro.core.CoreException
import org.seriaro.core.Dashboard
import org.seriaro.core.Episode
import org.seriaro.core.EpisodeKey
import org.seriaro.core.DeferralUndo
import org.seriaro.core.Rating
import org.seriaro.core.EpisodeState
import org.seriaro.core.FollowingFilter
import org.seriaro.core.HistoryPeriod
import org.seriaro.core.LibraryMatch
import org.seriaro.core.PeriodHistory
import org.seriaro.core.LibraryAction
import org.seriaro.core.PersonalNote
import org.seriaro.core.PremierePolicy
import org.seriaro.core.SeriesStatus
import org.seriaro.core.SeriesProgress
import org.seriaro.core.SeriesLabel
import org.seriaro.core.SavedView
import org.seriaro.core.Series
import org.seriaro.core.Settings
import org.seriaro.core.NextEpisode
import org.seriaro.core.ViewOptions
import org.seriaro.core.WatchHistoryEntry
import org.seriaro.core.WatchHistoryFilter
import org.seriaro.core.WatchStatistics
import org.seriaro.core.YearReview
import org.seriaro.core.ViewingOptions
import org.seriaro.core.accentUsesDarkText
import org.seriaro.core.filterFollowingCatalog
import java.io.ByteArrayOutputStream
import java.io.IOException

internal data class CredentialsSummary(
    val webDavUrl: String = "",
    val webDavUsername: String = "",
)

internal class UiMessage private constructor(
    @StringRes val text: Int,
    val autoDismiss: Boolean,
    val bulkUndo: BulkWatchUndo? = null,
    val undoRewatch: String? = null,
    val undoDeferral: DeferralUndo? = null,
) {
    val canUndo get() = bulkUndo != null || undoRewatch != null || undoDeferral != null

    companion object {
        fun status(
            @StringRes text: Int,
            bulkUndo: BulkWatchUndo? = null,
            undoRewatch: String? = null,
            undoDeferral: DeferralUndo? = null,
        ) = UiMessage(text, autoDismiss = true, bulkUndo, undoRewatch, undoDeferral)
        fun error(@StringRes text: Int) = UiMessage(text, autoDismiss = false)
    }
}

internal class ReviewedBackup(
    val bytes: ByteArray,
    val merge: Boolean,
    val preview: BackupPreview,
    val changed: Boolean = false,
)

internal data class LabelEditor(val label: SeriesLabel?, @StringRes val error: Int? = null)

internal data class ScreenState(
    val dashboard: Dashboard? = null,
    val darkAccentText: Boolean = true,
    val search: List<Series>? = null,
    val lastQuery: String = "",
    val detail: Series? = null,
    val episodes: List<EpisodeState> = emptyList(),
    val watchedSeasons: List<UInt> = emptyList(),
    val notes: List<PersonalNote> = emptyList(),
    val ratings: List<Rating> = emptyList(),
    val editingNote: PersonalNote? = null,
    val newEpisodes: List<NextEpisode>? = null,
    val newestFirst: Boolean = true,
    val pinnedOnly: Boolean = false,
    val queueLabel: UInt? = null,
    val showDeferred: Boolean = false,
    val labelEditor: LabelEditor? = null,
    val calendarWeekOnly: Boolean = false,
    val calendarHidePaused: Boolean = false,
    val watchStatistics: WatchStatistics? = null,
    val yearReview: YearReview? = null,
    val reviewedBackup: ReviewedBackup? = null,
    val watchHistory: List<WatchHistoryEntry>? = null,
    val historyFilter: WatchHistoryFilter = WatchHistoryFilter.THIS_WEEK,
    val historyPeriod: HistoryPeriod? = null,
    val periodHistory: PeriodHistory? = null,
    val timeBudget: UInt? = null,
    val viewingOptions: ViewingOptions? = null,
    val editingWatchDate: WatchHistoryEntry? = null,
    val watchDateError: Boolean = false,
    val credentials: CredentialsSummary = CredentialsSummary(),
    val busy: Boolean = false,
    val message: UiMessage? = null,
)

internal class TrackerViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as TrackerApplication
    private val mutable = MutableStateFlow(ScreenState())
    val state = mutable.asStateFlow()

    init {
        reload()
        viewModelScope.launch {
            app.notificationWatchUpdates.collect {
                state.first { !it.busy }
                updateFromLocal()
            }
        }
    }

    fun reload() = operation {
        val snapshot = snapshot()
        try {
            snapshot.copy(credentials = credentials())
        } catch (_: Exception) {
            snapshot.copy(message = UiMessage.error(R.string.error_credentials))
        }
    }

    fun search(query: String) = operation {
        val cleared = copy(
            search = null, lastQuery = query, detail = null, episodes = emptyList(), watchedSeasons = emptyList(),
        )
        try {
            cleared.copy(search = app.tracker.search(query))
        } catch (error: CoreException) {
            cleared.copy(message = UiMessage.error(errorMessage(error)))
        }
    }

    suspend fun sharedSeries(text: String): Series = withContext(Dispatchers.IO) {
        app.tracker.sharedSeries(text)
    }

    fun follow(series: Series) = operation {
        app.tracker.follow(series.id, localDate())
        snapshot(series).copy(message = UiMessage.status(R.string.status_following))
    }

    fun saveForLater(series: Series) = operation {
        app.tracker.saveForLater(series)
        snapshot().copy(message = UiMessage.status(R.string.status_planned))
    }

    fun removePlanned(series: Series) = operation {
        app.tracker.removePlanned(series.id)
        snapshot().copy(message = UiMessage.status(R.string.status_removed_from_plan))
    }

    fun relink(legacy: Series, selected: Series) = operation {
        app.tracker.relink(legacy.id, selected.id, localDate())
        snapshot(selected).copy(message = UiMessage.status(R.string.status_linked))
    }

    fun show(series: Series) = operation { snapshot(series) }

    fun closeDetail() = mutable.update {
        it.copy(detail = null, episodes = emptyList(), watchedSeasons = emptyList(), notes = emptyList(), editingNote = null)
    }

    fun unfollow(series: Series) = operation {
        app.tracker.unfollow(series.id)
        snapshot(null).copy(message = UiMessage.status(R.string.status_unfollowed))
    }

    fun rate(id: UInt, season: UInt?, number: UInt?, score: UInt?) = operation {
        app.tracker.setRating(id, season, number, score)
        snapshot()
    }

    fun watched(state: EpisodeState) = operation {
        val episode = state.episode
        app.tracker.setWatchedOn(
            EpisodeKey(episode.seriesId, episode.season, episode.number), !state.watched, localDate(),
        )
        snapshot()
    }

    fun markNextWatched(episode: Episode) = operation {
        val key = EpisodeKey(episode.seriesId, episode.season, episode.number)
        val undo = app.tracker.watchWithUndo(key, localDate())
        snapshot().copy(message = undo?.let { UiMessage.status(R.string.status_next_watched, bulkUndo = it) })
    }

    fun setPosition(key: EpisodeKey, minutes: UInt) = operation {
        app.tracker.setEpisodePosition(key, minutes)
        snapshot()
    }

    fun setSkipped(key: EpisodeKey, skipped: Boolean) = operation {
        synchronized(app.premiereNotificationLock) {
            app.tracker.setSkipped(key, skipped)
            if (skipped) PremiereWorker.cancelForEpisode(app, key)
        }
        snapshot()
    }

    fun recordRewatch(episode: Episode) = operation {
        val key = EpisodeKey(episode.seriesId, episode.season, episode.number)
        val id = app.tracker.recordRewatch(key, localDate())
        snapshot().copy(message = UiMessage.status(R.string.status_rewatch_saved, undoRewatch = id))
    }

    fun editNote(seriesId: UInt, episode: EpisodeKey?) = mutable.update { current ->
        if (current.busy || current.detail?.id != seriesId) current else {
            val existing = current.notes.firstOrNull { it.episode == episode }
            current.copy(editingNote = existing ?: PersonalNote(seriesId, episode, ""))
        }
    }

    fun dismissNote() = mutable.update { if (it.busy) it else it.copy(editingNote = null) }

    fun saveNote(text: String) = operation {
        val note = editingNote ?: return@operation this
        app.tracker.setNote(note.copy(text = text))
        snapshot().copy(editingNote = null, message = UiMessage.status(R.string.status_note_saved))
    }

    fun saveView(name: String, label: UInt?, options: ViewOptions) = operation {
        app.tracker.saveView(name, label, options)
        snapshot().copy(message = UiMessage.status(R.string.status_view_saved))
    }

    fun removeView(view: SavedView) = operation {
        app.tracker.removeView(view.id)
        snapshot().copy(message = UiMessage.status(R.string.status_view_removed))
    }

    fun undoWatchChange(message: UiMessage) {
        if (state.value.message !== message || !message.canUndo) return
        operation {
            message.undoDeferral?.let {
                app.tracker.undoDeferral(it)
                return@operation snapshot().copy(message = UiMessage.status(R.string.status_episode_resumed))
            }
            message.bulkUndo?.let(app.tracker::undoBulkWatch)
            message.undoRewatch?.let(app.tracker::removeRewatch)
            snapshot().copy(message = UiMessage.status(R.string.status_watch_undone))
        }
    }

    fun markWatchedThrough(key: EpisodeKey) = operation {
        val undo = app.tracker.markWatchedThroughWithUndo(key, localDate())
        snapshot().copy(message = UiMessage.status(R.string.status_watched_through, bulkUndo = undo))
    }

    fun setPremierePolicy(series: Series, policy: PremierePolicy) = operation {
        synchronized(app.premiereNotificationLock) {
            app.tracker.setPremierePolicy(series.id, policy)
            PremiereWorker.cancelForSeries(app, series.id)
        }
        if (policy != PremierePolicy.MUTED) PremiereWorker.checkSoon(app)
        snapshot()
    }

    fun setEpisodesWatched(series: Series, season: UInt?, watched: Boolean) = operation {
        val undo = app.tracker.setEpisodesWatchedWithUndo(series.id, season, watched, localDate())
        val status = if (season == null) {
            if (watched) R.string.status_marked_all_watched else R.string.status_marked_all_unwatched
        } else {
            if (watched) R.string.status_marked_season_watched else R.string.status_marked_season_unwatched
        }
        snapshot().copy(message = UiMessage.status(status, bulkUndo = undo))
    }

    fun setArchived(series: Series, archived: Boolean) = operation {
        synchronized(app.premiereNotificationLock) {
            app.tracker.setArchived(series.id, archived)
            if (!archived) PremiereWorker.cancelSeasonReturn(app, series.id)
        }
        snapshot().copy(message = UiMessage.status(if (archived) R.string.status_archived else R.string.status_unarchived))
    }

    fun setPaused(series: Series, paused: Boolean) = operation {
        app.tracker.setPaused(series.id, paused)
        snapshot()
    }

    fun setPinned(series: Series, pinned: Boolean) = operation {
        app.tracker.setPinned(series.id, pinned)
        snapshot()
    }

    fun loadNewEpisodes(
        newestFirst: Boolean = state.value.newestFirst,
        pinnedOnly: Boolean = state.value.pinnedOnly,
        labelId: UInt? = state.value.queueLabel,
        deferred: Boolean = state.value.showDeferred,
    ) = operation {
        copy(
            newestFirst = newestFirst,
            pinnedOnly = pinnedOnly,
            queueLabel = labelId,
            showDeferred = deferred,
        ).loadQueue(localDate())
    }

    fun deferEpisode(key: EpisodeKey, until: String?) = operation {
        val today = localDate()
        val undo = app.tracker.deferWithUndo(key, until, today)
        snapshot().copy(message = UiMessage.status(R.string.status_episode_deferred, undoDeferral = undo))
    }

    fun resumeEpisode(key: EpisodeKey) = operation {
        app.tracker.resumeEpisode(key, localDate())
        snapshot().copy(message = UiMessage.status(R.string.status_episode_resumed))
    }

    fun applyLibraryAction(ids: List<UInt>, action: LibraryAction) = operation {
        app.tracker.applyLibraryAction(ids, action)
        if (action == LibraryAction.Pause || action == LibraryAction.Archive) {
            synchronized(app.premiereNotificationLock) {
                ids.forEach { PremiereWorker.cancelForSeries(app, it) }
            }
        }
        snapshot().copy(message = UiMessage.status(R.string.status_library_updated))
    }

    fun editLabel(label: SeriesLabel?) = mutable.update {
        if (it.busy) it else it.copy(labelEditor = LabelEditor(label))
    }

    fun dismissLabelEditor() = mutable.update {
        if (it.busy) it else it.copy(labelEditor = null)
    }

    fun saveLabel(name: String) = operation {
        val editor = labelEditor ?: return@operation this
        try {
            val label = editor.label
            if (label == null) app.tracker.createLabel(name) else app.tracker.renameLabel(label.id, name)
            snapshot().copy(labelEditor = null)
        } catch (error: CoreException) {
            copy(labelEditor = editor.copy(error = errorMessage(error)))
        }
    }

    fun deleteLabel(label: SeriesLabel) = operation {
        app.tracker.deleteLabel(label.id)
        snapshot()
    }

    fun setSeriesLabel(series: Series, labelId: UInt, assigned: Boolean) = operation {
        app.tracker.setSeriesLabel(series.id, labelId, assigned)
        snapshot()
    }

    fun setCalendarOptions(weekOnly: Boolean, hidePaused: Boolean) = operation {
        copy(calendarWeekOnly = weekOnly, calendarHidePaused = hidePaused).snapshot()
    }

    fun loadWatchStatistics() = operation {
        val today = localDate()
        copy(
            watchStatistics = app.tracker.watchStatistics(today),
            yearReview = app.tracker.yearReview(yearReview?.year ?: today.take(4).toInt()),
        )
    }

    fun loadYear(year: Int) = operation {
        copy(yearReview = app.tracker.yearReview(year))
    }

    fun loadWatchHistory(filter: WatchHistoryFilter? = null) = operation {
        val requested = if (filter == null) this else copy(historyFilter = filter, historyPeriod = null)
        requested.readHistory(localDate())
    }

    fun loadHistoryPeriod(period: HistoryPeriod) = operation {
        try {
            copy(historyPeriod = period).readHistory(localDate())
        } catch (_: CoreException.InvalidDate) {
            copy(message = UiMessage.error(R.string.error_history_period))
        }
    }

    fun setTimeBudget(minutes: UInt?) = operation {
        copy(timeBudget = minutes, viewingOptions = minutes?.let { app.tracker.viewingOptions(localDate(), it) })
    }

    suspend fun searchLibrary(query: String, spoilerFree: Boolean): List<LibraryMatch> =
        withContext(Dispatchers.IO) { app.tracker.searchLibrary(query, spoilerFree) }


    fun editWatchDate(entry: WatchHistoryEntry?) = mutable.update {
        if (it.busy) it else it.copy(editingWatchDate = entry, watchDateError = false)
    }

    fun saveWatchDate(entry: WatchHistoryEntry, date: String?) = operation {
        try {
            val id = entry.rewatchId
            if (id == null) app.tracker.updateWatchDate(entry.key, date, localDate())
            else app.tracker.updateRewatchDate(id, date, localDate())
            readHistory(localDate()).copy(editingWatchDate = null, watchDateError = false)
        } catch (_: CoreException.InvalidDate) {
            copy(watchDateError = true)
        }
    }

    fun removeRewatch(entry: WatchHistoryEntry) = operation {
        val id = entry.rewatchId ?: return@operation this
        app.tracker.removeRewatch(id)
        snapshot().copy(
            editingWatchDate = null,
            watchDateError = false,
            message = UiMessage.status(R.string.status_rewatch_removed),
        )
    }

    suspend fun filteredFollowing(
        entries: List<SeriesProgress>,
        query: String,
        filter: FollowingFilter,
        labelId: UInt?,
        status: SeriesStatus?,
        genre: String?,
    ) = withContext(Dispatchers.Default) { filterFollowingCatalog(entries, query, filter, labelId, status, genre) }

    suspend fun loadPoster(series: Series): ImageBitmap? = withContext(Dispatchers.IO) {
        try {
            val bytes = app.tracker.posterForSeries(series.id, series.posterUrl) ?: return@withContext null
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth !in 1..2048 || bounds.outHeight !in 1..2048) return@withContext null
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
        } catch (_: CoreException) {
            null
        }
    }

    fun refresh(series: Series) = operation {
        app.tracker.refresh(series.id, localDate())
        if (dashboard?.settings?.premiereChangeNotifications == true) PremiereWorker.checkSoon(app)
        snapshot().copy(message = UiMessage.status(R.string.status_refreshed))
    }

    fun refreshCalendar() = operation {
        val message = try {
            app.tracker.refreshCalendar(localDate())
            UiMessage.status(R.string.status_refreshed)
        } catch (error: CoreException) {
            UiMessage.error(errorMessage(error))
        }
        if (dashboard?.settings?.premiereChangeNotifications == true) PremiereWorker.checkSoon(app)
        snapshot().copy(message = message)
    }

    fun applySettings(settings: Settings, showConfirmation: Boolean = true) = operation {
        synchronized(app.premiereNotificationLock) {
            app.tracker.setSettings(settings)
            if (settings.spoilerFree && dashboard?.settings?.spoilerFree != true) {
                PremiereWorker.clearPostedPremieres(app)
            }
        }
        PremiereWorker.applyNotificationPreferences(app, dashboard?.settings, settings)
        snapshot().copy(message = if (showConfirmation) UiMessage.status(R.string.status_saved) else null)
    }

    fun saveWebDav(url: String, username: String, password: String) = operation {
        app.secrets.saveWebDav(url, username, password)
        copy(credentials = credentials(), message = UiMessage.status(R.string.status_saved))
    }

    fun clearWebDav() = operation {
        app.secrets.clearWebDav()
        copy(credentials = credentials(), message = UiMessage.status(R.string.status_saved))
    }

    fun exportDocument(uri: Uri) = operation {
        val backup = app.tracker.prepareBackup()
        writeDocument(uri, backup.data)
        synchronized(app.premiereNotificationLock) {
            app.tracker.recordBackupSaved(backup.revision, localDate())
            PremiereWorker.clearBackupReminder(app)
        }
        snapshot().copy(message = UiMessage.status(R.string.status_exported))
    }

    fun exportCalendar(uri: Uri, episode: EpisodeKey?, hidePaused: Boolean) = operation {
        writeDocument(uri, app.tracker.exportCalendar(localDate(), episode, hidePaused))
        copy(message = UiMessage.status(R.string.status_calendar_exported))
    }

    fun exportWatchHistory(uri: Uri) = operation {
        writeDocument(uri, app.tracker.exportWatchHistoryCsv(localDate()))
        copy(message = UiMessage.status(R.string.status_history_exported))
    }

    private fun writeDocument(uri: Uri, data: ByteArray) {
        val stream = app.contentResolver.openOutputStream(uri, "wt") ?: throw IOException()
        stream.use { it.write(data) }
    }

    fun previewDocument(uri: Uri, merge: Boolean) = operation {
        val stream = app.contentResolver.openInputStream(uri) ?: throw IOException()
        val data = stream.use { input ->
            val buffer = ByteArray(8192)
            val output = ByteArrayOutputStream()
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                if (output.size() + count > MAX_BACKUP_BYTES) return@operation copy(message = UiMessage.error(R.string.error_too_large))
                output.write(buffer, 0, count)
            }
            output.toByteArray()
        }
        copy(reviewedBackup = ReviewedBackup(data, merge, app.tracker.previewBackup(data, merge)))
    }

    fun uploadWebDav() = operation {
        val config = app.secrets.readWebDav() ?: return@operation copy(message = UiMessage.error(R.string.error_webdav_missing))
        app.tracker.saveWebdavBackup(config.url, config.username, config.password, localDate())
        synchronized(app.premiereNotificationLock) { PremiereWorker.clearBackupReminder(app) }
        snapshot().copy(message = UiMessage.status(R.string.status_exported))
    }

    fun previewWebDav(merge: Boolean) = operation {
        val config = app.secrets.readWebDav() ?: return@operation copy(message = UiMessage.error(R.string.error_webdav_missing))
        val data = app.tracker.fetchWebdavBackup(config.url, config.username, config.password)
        copy(reviewedBackup = ReviewedBackup(data, merge, app.tracker.previewBackup(data, merge)))
    }

    fun dismissBackupPreview() = mutable.update {
        if (it.busy) it else it.copy(reviewedBackup = null)
    }

    fun restoreReviewedBackup() = operation {
        val backup = reviewedBackup ?: return@operation this
        val updatedPreview = synchronized(app.premiereNotificationLock) {
            app.tracker.importReviewedBackup(backup.bytes, backup.merge, backup.preview)
        }
        if (updatedPreview == null) {
            snapshotAfterImport()
        } else {
            copy(reviewedBackup = ReviewedBackup(backup.bytes, backup.merge, updatedPreview, changed = true))
        }
    }

    private fun ScreenState.snapshotAfterImport(): ScreenState {
        val updated = snapshot(null)
        updated.dashboard?.settings?.let {
            if (it.spoilerFree && dashboard?.settings?.spoilerFree != true) {
                synchronized(app.premiereNotificationLock) { PremiereWorker.clearPostedPremieres(app) }
            }
            PremiereWorker.applyNotificationPreferences(app, dashboard?.settings, it)
        }
        return updated.copy(reviewedBackup = null, message = UiMessage.status(R.string.status_imported))
    }

    fun dismissMessage(message: UiMessage) = mutable.update {
        if (it.message === message) it.copy(message = null) else it
    }

    fun updateFromLocal() {
        if (state.value.dashboard != null) operation(clearMessage = false) { snapshot() }
    }

    private fun operation(clearMessage: Boolean = true, block: ScreenState.() -> ScreenState) {
        val initial = mutable.value
        if (initial.busy) return
        val working = initial.copy(busy = true, message = if (clearMessage) null else initial.message)
        mutable.value = working
        viewModelScope.launch {
            val updated = try {
                withContext(Dispatchers.IO) { working.block() }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                working.copy(message = UiMessage.error(errorMessage(error)))
            }
            mutable.update { current ->
                val message = if (updated.message === working.message) current.message else updated.message
                updated.copy(busy = false, message = message)
            }
            if (initial.dashboard?.continueWatching != updated.dashboard?.continueWatching ||
                initial.dashboard?.settings?.language != updated.dashboard?.settings?.language ||
                initial.dashboard?.settings?.spoilerFree != updated.dashboard?.settings?.spoilerFree
            ) {
                ContinueWatchingWidget.scheduleUpdate(app)
            }
        }
    }

    private fun ScreenState.snapshot(preferredDetail: Series? = detail): ScreenState {
        val today = localDate()
        val updated = app.tracker.dashboardWithCalendar(today, calendarWeekOnly, calendarHidePaused)
        val updatedDetail = updated.following.firstOrNull { it.series.id == preferredDetail?.id }?.series
        val activeQueueLabel = queueLabel?.takeIf { id -> updated.labels.any { it.id == id } }
        val refreshed = copy(
            dashboard = updated,
            darkAccentText = accentUsesDarkText(updated.settings.theme.accentHex),
            detail = updatedDetail,
            episodes = updatedDetail?.let { app.tracker.episodes(it.id) }.orEmpty(),
            watchedSeasons = updatedDetail?.let { app.tracker.watchedSeasons(it.id) }.orEmpty(),
            notes = updatedDetail?.let { app.tracker.seriesNotes(it.id) }.orEmpty(),
            ratings = updatedDetail?.let { app.tracker.ratings(it.id) }.orEmpty(),
            editingNote = editingNote?.takeIf { it.seriesId == updatedDetail?.id },
            queueLabel = activeQueueLabel,
            watchStatistics = watchStatistics?.let { app.tracker.watchStatistics(today) },
            yearReview = yearReview?.let { app.tracker.yearReview(it.year) },
            viewingOptions = timeBudget?.let { app.tracker.viewingOptions(today, it) },
        )
        val withHistory = if (watchHistory == null) refreshed else refreshed.readHistory(today)
        return if (newEpisodes == null) withHistory else withHistory.loadQueue(today)
    }

    private fun ScreenState.readHistory(today: String): ScreenState {
        val period = historyPeriod?.let { app.tracker.historyForPeriod(today, it) }
        return copy(
            watchHistory = period?.entries ?: app.tracker.watchHistory(today, historyFilter),
            periodHistory = period,
        )
    }

    private fun ScreenState.loadQueue(today: String): ScreenState {
        val entries = if (showDeferred) {
            app.tracker.deferredEpisodes(today, newestFirst, pinnedOnly, queueLabel)
        } else {
            app.tracker.newEpisodesWithLabel(today, newestFirst, pinnedOnly, queueLabel)
        }
        return copy(newEpisodes = entries)
    }

    private fun credentials(): CredentialsSummary {
        val config = app.secrets.readWebDav()
        return CredentialsSummary(config?.url.orEmpty(), config?.username.orEmpty())
    }

    private companion object {
        const val MAX_BACKUP_BYTES = 32 * 1024 * 1024

        fun errorMessage(error: Exception): Int = when (error) {
            is CoreException.Database, is CoreException.DatabaseVersion -> R.string.error_database
            is CoreException.InvalidItem, is CoreException.InvalidDate -> R.string.error_item
            is CoreException.UndoUnavailable -> R.string.error_undo_unavailable
            is CoreException.InvalidLabel -> R.string.error_label_name
            is CoreException.DuplicateLabel -> R.string.error_duplicate_label
            is CoreException.InvalidViewName -> R.string.error_view_name
            is CoreException.DuplicateSavedView -> R.string.error_view_duplicate
            is CoreException.InvalidNote -> R.string.error_note
            is CoreException.IncompleteSeries -> R.string.error_archive_incomplete
            is CoreException.InvalidAccent -> R.string.error_accent
            is CoreException.InvalidBackup -> R.string.error_backup
            is CoreException.BackupVersion -> R.string.error_backup_version
            is CoreException.Unauthorized -> R.string.error_auth
            is CoreException.Network -> R.string.error_network
            is CoreException.Remote -> R.string.error_remote
            is CoreException.InvalidWebDavUrl -> R.string.error_webdav_url
            is CoreException.FileTooLarge -> R.string.error_too_large
            is IOException -> R.string.error_file
            is java.security.GeneralSecurityException -> R.string.error_credentials
            else -> R.string.error_general
        }
    }
}
