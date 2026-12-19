package org.seriaro.android

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.view.View
import android.widget.RemoteViews
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.seriaro.core.CoreException
import org.seriaro.core.EpisodeKey

class ContinueWatchingWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, appWidgetIds: IntArray) {
        scheduleUpdate(context)
    }

    companion object {
        internal fun scheduleUpdate(context: Context) {
            val provider = ComponentName(context, ContinueWatchingWidget::class.java)
            if (AppWidgetManager.getInstance(context).getAppWidgetIds(provider).isEmpty()) return
            WorkManager.getInstance(context).enqueueUniqueWork(
                "continue-watching-widget",
                ExistingWorkPolicy.APPEND_OR_REPLACE,
                OneTimeWorkRequestBuilder<ContinueWatchingWidgetWorker>().build(),
            )
        }
    }
}

class ContinueWatchingWidgetWorker(context: Context, parameters: WorkerParameters) :
    CoroutineWorker(context, parameters) {

    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val app = applicationContext as TrackerApplication
        val manager = AppWidgetManager.getInstance(app)
        val provider = ComponentName(app, ContinueWatchingWidget::class.java)
        val widgetIds = manager.getAppWidgetIds(provider)
        if (widgetIds.isEmpty()) return@withContext Result.success()

        try {
            val settings = app.tracker.settings()
            val localized = app.localized(settings.language)
            val entries = app.tracker.continueWatching(localDate(), episodeRows.size.toUInt())
            val home = PendingIntent.getActivity(app, 0, mainActivityIntent(app), PendingIntent.FLAG_IMMUTABLE)
            val views = RemoteViews(app.packageName, R.layout.continue_watching_widget).apply {
                setTextViewText(R.id.widget_title, localized.getString(R.string.continue_watching))
                setTextViewText(R.id.widget_empty, localized.getString(R.string.continue_widget_empty))
                setViewVisibility(R.id.widget_empty, if (entries.isEmpty()) View.VISIBLE else View.GONE)
                setOnClickPendingIntent(R.id.widget_root, home)
                episodeRows.forEachIndexed { index, row ->
                    val entry = entries.getOrNull(index)
                    setViewVisibility(row.container, if (entry == null) View.GONE else View.VISIBLE)
                    if (entry != null) {
                        val episode = entry.episode
                        val code = localized.getString(
                            R.string.episode_code, episode.season.toInt(), episode.number.toInt(),
                        )
                        val label = if (settings.spoilerFree) {
                            localized.getString(R.string.continue_widget_episode_hidden, entry.seriesName, code)
                        } else {
                            val title = episode.name.ifBlank { localized.getString(R.string.untitled_episode) }
                            localized.getString(R.string.continue_widget_episode, entry.seriesName, code, title)
                        }
                        val remaining = entry.remainingMinutes
                        val display = if (entry.positionMinutes != null && remaining != null) {
                            val time = localized.getString(R.string.remaining_minutes, remaining.toInt())
                            localized.getString(R.string.notification_episode, time, label)
                        } else label
                        setTextViewText(row.title, display)
                        val key = EpisodeKey(episode.seriesId, episode.season, episode.number)
                        setOnClickPendingIntent(
                            row.title,
                            PendingIntent.getActivity(app, 0, episodeIntent(app, key), PendingIntent.FLAG_IMMUTABLE),
                        )
                        val markWatched = localized.getString(R.string.mark_watched)
                        val seriesAndCode = localized.getString(R.string.notification_episode, entry.seriesName, code)
                        setContentDescription(
                            row.watch,
                            localized.getString(R.string.notification_episode, markWatched, seriesAndCode),
                        )
                        setOnClickPendingIntent(
                            row.watch,
                            PendingIntent.getBroadcast(app, 0, markWatchedIntent(app, key), PendingIntent.FLAG_IMMUTABLE),
                        )
                    }
                }
            }
            manager.updateAppWidget(widgetIds, views)
            Result.success()
        } catch (_: CoreException) {
            Result.retry()
        }
    }

    private data class EpisodeRow(val container: Int, val title: Int, val watch: Int)

    private val episodeRows = listOf(
        EpisodeRow(R.id.widget_row_one, R.id.widget_episode_one, R.id.widget_watch_one),
        EpisodeRow(R.id.widget_row_two, R.id.widget_episode_two, R.id.widget_watch_two),
        EpisodeRow(R.id.widget_row_three, R.id.widget_episode_three, R.id.widget_watch_three),
    )
}
