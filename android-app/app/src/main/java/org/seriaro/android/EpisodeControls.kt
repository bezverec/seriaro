package org.seriaro.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import org.seriaro.core.EpisodeKey
import org.seriaro.core.EpisodeState

@Composable
internal fun PositionBar(minutes: UInt, runtime: UInt?) {
    if (runtime == null) {
        Subtle(stringResource(R.string.position_only, minutes.toInt()))
        return
    }
    val fraction = (minutes.toFloat() / runtime.toFloat()).coerceIn(0f, 1f)
    Subtle(stringResource(R.string.position_total, minutes.toInt(), runtime.toInt()))
    Box(
        Modifier.fillMaxWidth().height(5.dp).background(MaterialTheme.colorScheme.outlineVariant)
            .semantics { progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f) },
    ) {
        Box(Modifier.fillMaxWidth(fraction).height(5.dp).background(MaterialTheme.colorScheme.primary))
    }
}

@Composable
internal fun EpisodeControls(
    state: EpisodeState,
    key: EpisodeKey,
    enabled: Boolean,
    onPosition: (EpisodeKey, UInt) -> Unit,
    onSkip: (EpisodeKey, Boolean) -> Unit,
) {
    var editing by rememberSaveable { mutableStateOf(value = false) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (!state.skipped) ActionButton(R.string.position_edit, enabled) { editing = true }
        ActionButton(if (state.skipped) R.string.unskip else R.string.skip, enabled) {
            onSkip(key, !state.skipped)
        }
    }
    if (!editing) return
    var value by rememberSaveable { mutableStateOf(state.positionMinutes?.toString().orEmpty()) }
    val limit = state.episode.runtimeMinutes ?: 1440u
    val minutes = value.toUIntOrNull()?.takeIf { it < limit }
    AlertDialog(
        onDismissRequest = { editing = false },
        shape = RectangleShape,
        tonalElevation = 0.dp,
        modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
        title = { Text(stringResource(R.string.position_edit)) },
        text = {
            OutlinedTextField(
                value = value,
                onValueChange = { value = it.filter { char -> char in '0'..'9' }.take(4) },
                shape = RectangleShape,
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                label = { Text(stringResource(R.string.position_label)) },
                supportingText = { Text(stringResource(R.string.position_hint, limit.toInt() - 1)) },
                isError = value.isNotEmpty() && minutes == null,
            )
        },
        confirmButton = {
            ActionButton(R.string.save, enabled && minutes != null, primary = true) {
                editing = false
                minutes?.let { onPosition(key, it) }
            }
        },
        dismissButton = { ActionButton(R.string.cancel) { editing = false } },
    )
}
