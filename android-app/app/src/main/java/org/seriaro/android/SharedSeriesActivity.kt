package org.seriaro.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle

private const val OPEN_SHARED_SERIES = "org.seriaro.android.action.OPEN_SHARED_SERIES"
private const val MAX_SHARED_TEXT_LENGTH = 4096

class SharedSeriesActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null && intent.action == Intent.ACTION_SEND && intent.type == "text/plain") {
            val text = runCatching { intent.getCharSequenceExtra(Intent.EXTRA_TEXT) }.getOrNull()
                ?.takeIf { it.length <= MAX_SHARED_TEXT_LENGTH }
                ?.toString()
                .orEmpty()
            startActivity(
                mainActivityIntent(this)
                    .setAction(OPEN_SHARED_SERIES)
                    .putExtra(Intent.EXTRA_TEXT, text),
            )
        }
        finish()
    }
}

internal fun Intent.readSharedSeriesText(): String? {
    if (action != OPEN_SHARED_SERIES) return null
    return runCatching { getStringExtra(Intent.EXTRA_TEXT) }.getOrNull()
        ?.takeIf { it.length <= MAX_SHARED_TEXT_LENGTH }
}
