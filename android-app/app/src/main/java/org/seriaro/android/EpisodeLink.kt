package org.seriaro.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import org.seriaro.core.EpisodeKey

private const val OPEN_EPISODE = "org.seriaro.android.action.OPEN_EPISODE"
private const val LINK_SCHEME = "seriaro"
private const val EPISODE_HOST = "episode"

internal fun mainActivityIntent(context: Context) = Intent(context, MainActivity::class.java)
    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)

internal fun episodeIntent(context: Context, key: EpisodeKey) = mainActivityIntent(context).apply {
    action = OPEN_EPISODE
    data = Uri.Builder().scheme(LINK_SCHEME).authority(EPISODE_HOST)
        .appendPath(key.seriesId.toString())
        .appendPath(key.season.toString())
        .appendPath(key.number.toString())
        .build()
}

internal fun Intent.readEpisodeLink(): EpisodeKey? {
    if (action != OPEN_EPISODE) return null
    val uri = data ?: return null
    if (uri.scheme != LINK_SCHEME || uri.encodedAuthority != EPISODE_HOST ||
        uri.encodedQuery != null || uri.encodedFragment != null
    ) return null
    val parts = uri.pathSegments
    if (parts.size != 3) return null
    val seriesId = parts[0].toUIntOrNull()?.takeIf { it > 0u } ?: return null
    val season = parts[1].toUIntOrNull() ?: return null
    val number = parts[2].toUIntOrNull()?.takeIf { it > 0u } ?: return null
    return EpisodeKey(seriesId, season, number)
}
