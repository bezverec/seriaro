package org.seriaro.android

import android.app.Application
import android.content.Context
import android.content.res.Configuration
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import org.seriaro.core.Language
import org.seriaro.core.Tracker
import java.time.LocalDate
import java.util.Locale

class TrackerApplication : Application() {
    val tracker by lazy {
        Tracker.open(getDatabasePath("series.sqlite3").also { it.parentFile?.mkdirs() }.absolutePath)
    }
    internal val secrets by lazy { SecretStore(this) }
    internal val premiereNotificationLock = Any()
    internal val notificationWatchUpdates = MutableSharedFlow<Unit>(
        replay = 1,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )
}

internal fun localDate(): String = LocalDate.now().toString()

internal fun Language.locale(): Locale = when (this) {
    Language.EN -> Locale.US
    Language.CS -> Locale.forLanguageTag("cs-CZ")
    Language.EO -> Locale.forLanguageTag("eo")
    Language.KO -> Locale.KOREA
    Language.UK -> Locale.forLanguageTag("uk-UA")
    Language.TLH -> Locale.forLanguageTag("tlh")
}

internal fun Context.localized(language: Language): Context {
    val configuration = Configuration(resources.configuration)
    configuration.setLocale(language.locale())
    return createConfigurationContext(configuration)
}
