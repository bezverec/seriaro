package org.seriaro.android

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.os.Build
import androidx.core.content.edit
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.seriaro.core.CoreException
import org.seriaro.core.EpisodeKey
import org.seriaro.core.Settings
import java.time.LocalDate
import java.util.concurrent.TimeUnit

internal open class PremiereWorker(context: Context, parameters: WorkerParameters) :
    CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        try {
            checkPremieres()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            Result.retry()
        }
    }

    private fun checkPremieres(): Result {
        val app = applicationContext as TrackerApplication
        val tracker = app.tracker
        val today = localDate()
        synchronized(app.premiereNotificationLock) { postBackupReminder(app, today) }
        var retryRefresh = false
        try {
            tracker.refreshDue(today)
        } catch (_: CoreException.Network) {
            retryRefresh = true
        } catch (_: CoreException.Remote) {
            // Other available series were already refreshed by Rust.
        } catch (_: CoreException.InvalidItem) {
            // Use the local snapshot when the catalog returns incomplete metadata.
        }
        synchronized(app.premiereNotificationLock) {
            postSeasonReturns(app)
            postPremieres(app, today)
            postPremiereChanges(app, today)
            postWeeklyPremiereDigest(app, today)
        }
        app.notificationWatchUpdates.tryEmit(Unit)
        ContinueWatchingWidget.scheduleUpdate(app)
        return if (retryRefresh) Result.retry() else Result.success()
    }

    private fun postSeasonReturns(app: TrackerApplication) {
        val tracker = app.tracker
        val settings = tracker.settings()
        if (!settings.notificationsEnabled) return
        val context = app.localized(settings.language)
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!canPost(context, manager, CHANNEL_ID, R.string.notification_channel)) return
        for (entry in tracker.pendingSeasonReturns()) {
            val key = entry.key
            val launch = PendingIntent.getActivity(app, 0, episodeIntent(app, key), PendingIntent.FLAG_IMMUTABLE)
            val notice = Notification.Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_premiere)
                .setContentTitle(entry.seriesName)
                .setContentText(context.getString(R.string.season_return, key.season.toInt()))
                .setContentIntent(launch)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .build()
            manager.notify("season-return-${key.seriesId}", 0, notice)
            tracker.acknowledgeSeasonReturn(key.seriesId, key.season)
        }
    }

    private fun postPremieres(app: TrackerApplication, today: String) {
        val tracker = app.tracker
        val settings = tracker.settings()
        if (!settings.notificationsEnabled) return
        val context = app.localized(settings.language)
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!canPost(context, manager, CHANNEL_ID, R.string.notification_channel)) return
        for (premiere in tracker.checkTodaysPremieres(today)) {
            val episode = premiere.episode
            val key = EpisodeKey(episode.seriesId, episode.season, episode.number)
            val launch = PendingIntent.getActivity(app, 0, episodeIntent(app, key), PendingIntent.FLAG_IMMUTABLE)
            val markWatched = PendingIntent.getBroadcast(
                app, 0, markWatchedIntent(app, key), PendingIntent.FLAG_IMMUTABLE,
            )
            val watchAction = Notification.Action.Builder(
                Icon.createWithResource(context, android.R.drawable.checkbox_on_background),
                context.getString(R.string.mark_watched),
                markWatched,
            ).build()
            val code = context.getString(R.string.episode_code, episode.season.toInt(), episode.number.toInt())
            val episodeText = if (settings.spoilerFree) {
                code
            } else {
                val title = episode.name.ifBlank { context.getString(R.string.untitled_episode) }
                context.getString(R.string.notification_episode, code, title)
            }
            val notification = Notification.Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_premiere)
                .setContentTitle(context.getString(R.string.notification_title, premiere.seriesName))
                .setContentText(episodeText)
                .setContentIntent(launch)
                .addAction(watchAction)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .build()
            manager.notify("$today-${key.seriesId}-${key.season}-${key.number}", 0, notification)
            tracker.markNotified(key, today)
        }
    }

    private fun postPremiereChanges(app: TrackerApplication, today: String) {
        val tracker = app.tracker
        val settings = tracker.settings()
        if (!settings.premiereChangeNotifications) return
        val context = app.localized(settings.language)
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!canPost(context, manager, CHANGES_CHANNEL_ID, R.string.premiere_changes)) return

        for (change in tracker.pendingPremiereChanges(today)) {
            val key = change.key
            val launch = PendingIntent.getActivity(app, 0, episodeIntent(app, key), PendingIntent.FLAG_IMMUTABLE)
            val code = context.getString(R.string.episode_code, key.season.toInt(), key.number.toInt())
            val description = premiereChangeLabel(context, change)
            val body = context.getString(R.string.notification_episode, code, description)
            val notice = Notification.Builder(context, CHANGES_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_premiere)
                .setContentTitle(change.seriesName)
                .setContentText(body)
                .setStyle(Notification.BigTextStyle().bigText(body))
                .setContentIntent(launch)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .build()
            manager.notify("premiere-change-${key.seriesId}-${key.season}-${key.number}", 0, notice)
            tracker.markPremiereChangeNotified(change.id)
        }
    }

    private fun postWeeklyPremiereDigest(app: TrackerApplication, today: String) {
        val tracker = app.tracker
        val settings = tracker.settings()
        if (!settings.weeklyPremiereDigest) return
        val preferences = app.getSharedPreferences(WEEKLY_CHANNEL_ID, Context.MODE_PRIVATE)
        val day = LocalDate.parse(today).toEpochDay()
        if (day - preferences.getLong(LAST_DIGEST_KEY, day - 7) < 7) return

        val context = app.localized(settings.language)
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!canPost(context, manager, WEEKLY_CHANNEL_ID, R.string.weekly_premiere_digest)) return
        val premieres = tracker.weeklyPremieres(today)
        if (premieres.isEmpty()) return

        val count = context.resources.getQuantityString(R.plurals.weekly_premiere_count, premieres.size, premieres.size)
        val style = Notification.InboxStyle().setSummaryText(count)
        val locale = context.resources.configuration.locales[0]
        for (premiere in premieres.take(5)) {
            val episode = premiere.episode
            val date = episode.airDate ?: continue
            val code = context.getString(R.string.episode_code, episode.season.toInt(), episode.number.toInt())
            val description = context.getString(R.string.notification_episode, premiere.seriesName, code)
            style.addLine(context.getString(R.string.notification_episode, dateLabel(date, locale), description))
        }
        val openCalendar = PendingIntent.getActivity(
            app,
            0,
            mainActivityIntent(app).setAction(OPEN_WEEKLY_CALENDAR),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val notice = Notification.Builder(context, WEEKLY_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_premiere)
            .setContentTitle(context.getString(R.string.weekly_premiere_digest))
            .setContentText(count)
            .setStyle(style)
            .setContentIntent(openCalendar)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .build()
        manager.notify(WEEKLY_CHANNEL_ID, 0, notice)
        preferences.edit { putLong(LAST_DIGEST_KEY, day) }
    }

    private fun postBackupReminder(app: TrackerApplication, today: String) {
        val tracker = app.tracker
        val settings = tracker.settings()
        if (!settings.backupReminders || !tracker.backupStatus(today).reminderDue) return
        val context = app.localized(settings.language)
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!canPost(context, manager, BACKUP_CHANNEL_ID, R.string.backup_reminders)) return

        val launch = PendingIntent.getActivity(
            app,
            0,
            Intent(app, MainActivity::class.java).setAction(OPEN_BACKUP_SETTINGS),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val notice = Notification.Builder(context, BACKUP_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_premiere)
            .setContentTitle(context.getString(R.string.backup_reminders))
            .setContentText(context.getString(R.string.backup_changed))
            .setContentIntent(launch)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .build()
        manager.notify(BACKUP_CHANNEL_ID, 0, notice)
        tracker.recordBackupReminder(today)
    }

    private fun canPost(context: Context, manager: NotificationManager, channelId: String, name: Int): Boolean {
        manager.createNotificationChannel(
            NotificationChannel(channelId, context.getString(name), NotificationManager.IMPORTANCE_DEFAULT),
        )
        return manager.areNotificationsEnabled() &&
            manager.getNotificationChannel(channelId)?.importance != NotificationManager.IMPORTANCE_NONE &&
            (Build.VERSION.SDK_INT < 33 ||
                context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)
    }

    companion object {
        private const val CHANNEL_ID = "episode_premieres"
        private const val CHANGES_CHANNEL_ID = "premiere_date_changes"
        private const val BACKUP_CHANNEL_ID = "local_backup_reminder"
        private const val WEEKLY_CHANNEL_ID = "weekly_premiere_digest"
        private const val LAST_DIGEST_KEY = "last_digest_day"
        const val OPEN_WEEKLY_CALENDAR = "org.seriaro.android.OPEN_WEEKLY_CALENDAR"
        const val OPEN_BACKUP_SETTINGS = "org.seriaro.android.OPEN_BACKUP_SETTINGS"

        fun schedule(context: Context) {
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                "regular-premieres",
                ExistingPeriodicWorkPolicy.KEEP,
                PeriodicWorkRequestBuilder<PremiereWorker>(6, TimeUnit.HOURS).build(),
            )
        }

        fun checkSoon(context: Context) {
            WorkManager.getInstance(context).enqueueUniqueWork(
                "check-premieres-now",
                ExistingWorkPolicy.KEEP,
                OneTimeWorkRequestBuilder<PremiereWorker>().build(),
            )
        }

        fun cancelSeasonReturn(app: TrackerApplication, id: UInt) {
            app.getSystemService(NotificationManager::class.java).cancel("season-return-$id", 0)
        }

        fun cancelForSeries(app: TrackerApplication, id: UInt) {
            cancelSeasonReturn(app, id)
            val manager = app.getSystemService(NotificationManager::class.java)
            manager.activeNotifications
                .filter {
                    when (it.notification.channelId) {
                        CHANNEL_ID -> it.tag?.split('-')?.getOrNull(3)?.toUIntOrNull() == id
                        CHANGES_CHANNEL_ID -> it.tag?.startsWith("premiere-change-$id-") == true
                        else -> false
                    }
                }
                .forEach { manager.cancel(it.tag, it.id) }
        }

        fun cancelForEpisode(app: TrackerApplication, key: EpisodeKey) {
            val manager = app.getSystemService(NotificationManager::class.java)
            val suffix = "-${key.seriesId}-${key.season}-${key.number}"
            manager.activeNotifications
                .filter {
                    it.notification.channelId in listOf(CHANNEL_ID, CHANGES_CHANNEL_ID) &&
                        it.tag?.endsWith(suffix) == true
                }
                .forEach { manager.cancel(it.tag, it.id) }
        }

        fun clearPostedPremieres(app: TrackerApplication) = clearChannel(app, CHANNEL_ID)

        fun clearBackupReminder(app: TrackerApplication) {
            app.getSystemService(NotificationManager::class.java).cancel(BACKUP_CHANNEL_ID, 0)
        }

        fun applyNotificationPreferences(app: TrackerApplication, previous: Settings?, current: Settings) {
            synchronized(app.premiereNotificationLock) {
                if (!current.notificationsEnabled) clearPostedPremieres(app)
                if (!current.premiereChangeNotifications) clearChannel(app, CHANGES_CHANNEL_ID)
                if (!current.weeklyPremiereDigest) clearChannel(app, WEEKLY_CHANNEL_ID)
                if (!current.backupReminders) clearBackupReminder(app)
            }
            if ((current.notificationsEnabled && previous?.notificationsEnabled != true) ||
                (current.premiereChangeNotifications && previous?.premiereChangeNotifications != true) ||
                (current.weeklyPremiereDigest && previous?.weeklyPremiereDigest != true) ||
                (current.backupReminders && previous?.backupReminders != true)
            ) {
                checkSoon(app)
            }
        }

        private fun clearChannel(app: TrackerApplication, channelId: String) {
            val manager = app.getSystemService(NotificationManager::class.java)
            manager.activeNotifications.filter { it.notification.channelId == channelId }
                .forEach { manager.cancel(it.tag, it.id) }
        }
    }
}
