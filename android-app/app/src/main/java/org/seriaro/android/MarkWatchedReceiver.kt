package org.seriaro.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

internal class MarkWatchedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val key = intent.readMarkWatchedEpisode() ?: return
        val app = context.applicationContext as TrackerApplication
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try {
                synchronized(app.premiereNotificationLock) {
                    if (app.tracker.markEpisodeWatchedOn(key, localDate())) {
                        app.notificationWatchUpdates.tryEmit(Unit)
                        ContinueWatchingWidget.scheduleUpdate(app)
                    }
                    PremiereWorker.cancelForEpisode(app, key)
                }
            } catch (error: Exception) {
                Log.w("MarkWatchedReceiver", "Could not apply the notification action", error)
            } finally {
                pending.finish()
            }
        }
    }
}
