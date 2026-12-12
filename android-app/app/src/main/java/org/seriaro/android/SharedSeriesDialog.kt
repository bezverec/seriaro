package org.seriaro.android

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import org.seriaro.core.CoreException
import org.seriaro.core.Series
import org.seriaro.core.SeriesProgress

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SharedSeriesDialog(
    text: String,
    following: List<SeriesProgress>,
    planned: List<Series>,
    enabled: Boolean,
    load: suspend (String) -> Series,
    onDismiss: () -> Unit,
    onOpen: (Series) -> Unit,
    onFollow: (Series) -> Unit,
    onPlan: (Series) -> Unit,
) {
    var attempt by remember { mutableIntStateOf(0) }
    val result by produceState<Result<Series>?>(null, text, attempt) {
        value = null
        value = try {
            Result.success(load(text))
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Result.failure(error)
        }
    }
    val series = result?.getOrNull()
    val followed = following.firstOrNull { it.series.id == series?.id }?.series
    val isPlanned = planned.any { it.id == series?.id }
    val error = result?.exceptionOrNull()
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        title = { Text(stringResource(R.string.shared_series)) },
        text = {
            Column(
                Modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (series != null) {
                    Text(series.name, style = MaterialTheme.typography.titleLarge)
                    CatalogDetails(series)
                    if (series.overview.isNotBlank()) Text(series.overview)
                    if (isPlanned) Subtle(stringResource(R.string.status_planned))
                } else {
                    val message = when (error) {
                        null -> R.string.loading
                        is CoreException.InvalidItem -> R.string.error_shared_series
                        is CoreException.Network -> R.string.error_network
                        is CoreException.Remote -> R.string.error_remote
                        else -> R.string.error_general
                    }
                    Subtle(stringResource(message))
                }
            }
        },
        confirmButton = {
            when {
                followed != null -> ActionButton(R.string.open_shared_series, enabled, primary = true) { onOpen(followed) }
                series != null -> FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (!isPlanned) ActionButton(R.string.save_for_later, enabled) { onPlan(series) }
                    ActionButton(R.string.follow, enabled, primary = true) { onFollow(series) }
                }
                error is CoreException.Network || error is CoreException.Remote ->
                    ActionButton(R.string.retry, enabled) { attempt++ }
            }
        },
        dismissButton = { ActionButton(R.string.dismiss, onClick = onDismiss) },
    )
}
