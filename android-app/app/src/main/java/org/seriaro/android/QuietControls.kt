package org.seriaro.android

import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

internal class Choice(@param:StringRes val label: Int, val run: () -> Unit)

@Composable
internal fun MoreMenu(
    enabled: Boolean,
    actions: List<Choice>,
    requested: Boolean = false,
    onClose: () -> Unit = {},
) {
    var open by remember { mutableStateOf(false) }
    val close = {
        open = false
        onClose()
    }
    val description = stringResource(R.string.more_actions)
    val color = MaterialTheme.colorScheme.onSurface
    Box {
        Canvas(
            Modifier.size(48.dp).clickable(enabled, role = Role.Button) { open = true }
                .semantics { contentDescription = description },
        ) {
            for (i in -1..1) drawCircle(color, 2.dp.toPx(), center + Offset(0f, i * 7.dp.toPx()))
        }
        DropdownMenu(
            expanded = enabled && (open || requested),
            onDismissRequest = close,
            shape = RectangleShape,
            tonalElevation = 0.dp,
            shadowElevation = 0.dp,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
        ) {
            actions.forEach { action ->
                DropdownMenuItem(
                    text = { Text(stringResource(action.label)) },
                    onClick = {
                        close()
                        action.run()
                    },
                )
            }
        }
    }
}

@Composable
internal fun Filters(count: Int, content: @Composable () -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    val label = if (count == 0) stringResource(R.string.filters) else stringResource(R.string.active_filters, count)
    SquareButton(label, primary = open) { open = !open }
    if (open) FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) { content() }
}

@Composable
internal fun RatingLabel(score: UInt) {
    Text(stringResource(R.string.rating_score, score.toInt()), color = MaterialTheme.colorScheme.primary)
}

@Composable
internal fun RatingDialog(
    @StringRes title: Int,
    current: UInt?,
    onDismiss: () -> Unit,
    onRate: (UInt?) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RectangleShape,
        tonalElevation = 0.dp,
        modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
        title = { Text(stringResource(title)) },
        text = {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(2.dp), maxItemsInEachRow = 5) {
                for (value in 1..10) {
                    val selected = current == value.toUInt()
                    Box(
                        Modifier.size(48.dp).border(1.dp, MaterialTheme.colorScheme.outline)
                            .background(if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surface)
                            .clickable(role = Role.Button) { onRate(value.toUInt()) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(value.toString(), color = if (selected) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface)
                    }
                }
            }
        },
        confirmButton = { ActionButton(R.string.cancel, onClick = onDismiss) },
        dismissButton = { if (current != null) ActionButton(R.string.clear_rating) { onRate(null) } },
    )
}

@Composable
internal fun EpisodePanel(
    enabled: Boolean,
    onOpen: () -> Unit,
    onWatch: (() -> Unit)?,
    onDefer: ((String?) -> Unit)?,
    actions: List<Choice>,
    primary: @Composable () -> Unit,
    content: @Composable () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    var chooseDate by rememberSaveable { mutableStateOf(false) }
    var drag by remember { mutableFloatStateOf(0f) }
    val watch by rememberUpdatedState(onWatch)
    val defer by rememberUpdatedState(onDefer)
    if (chooseDate && onDefer != null) {
        DeferEpisodeDialog(enabled, { chooseDate = false; onDefer(it) }, { chooseDate = false })
    }
    val choices = buildList {
        addAll(actions)
        if (onDefer != null) {
            add(Choice(R.string.defer_weekend) { onDefer(null) })
            add(Choice(R.string.defer_episode) { chooseDate = true })
        }
    }
    val swipe = if (!enabled || (onWatch == null && onDefer == null)) Modifier else {
        Modifier.pointerInput(onWatch != null, onDefer != null) {
            val threshold = 88.dp.toPx()
            try {
                detectHorizontalDragGestures(
                    onDragCancel = { drag = 0f },
                    onDragEnd = {
                        val distance = drag
                        drag = 0f
                        if (distance >= threshold) watch?.invoke()
                        if (distance <= -threshold) defer?.invoke(null)
                    },
                ) { change, delta ->
                    change.consume()
                    drag = (drag + delta).coerceIn(
                        if (defer == null) 0f else -threshold * 1.6f,
                        if (watch == null) 0f else threshold * 1.6f,
                    )
                }
            } finally {
                drag = 0f
            }
        }
    }
    Box(Modifier.fillMaxWidth().clipToBounds().then(swipe)) {
        if (drag != 0f) {
            Box(
                Modifier.matchParentSize().background(MaterialTheme.colorScheme.primaryContainer).padding(8.dp),
                contentAlignment = if (drag > 0) Alignment.CenterStart else Alignment.CenterEnd,
            ) {
                Text(
                    stringResource(if (drag > 0) R.string.mark_watched else R.string.defer_weekend),
                    Modifier.width(110.dp),
                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
        }
        BorderedPanel(
            Modifier.offset { IntOffset(drag.roundToInt(), 0) }.combinedClickable(
                enabled = enabled,
                onClick = onOpen,
                onLongClickLabel = stringResource(R.string.more_actions),
                onLongClick = { menu = true },
            ),
        ) {
            content()
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { primary() }
                MoreMenu(enabled, choices, menu) { menu = false }
            }
        }
    }
}
