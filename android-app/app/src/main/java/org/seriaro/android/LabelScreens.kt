package org.seriaro.android

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import org.seriaro.core.SeriesLabel

@Composable
internal fun LabelFilter(
    labels: List<SeriesLabel>,
    selected: UInt?,
    enabled: Boolean,
    onSelect: (UInt?) -> Unit,
) {
    if (labels.isEmpty()) return
    var expanded by rememberSaveable { mutableStateOf(false) }
    val all = stringResource(R.string.label_filter_all)
    val selection = labels.firstOrNull { it.id == selected }
    Box {
        SquareButton(
            stringResource(R.string.label_filter, selection?.name ?: all),
            enabled,
            primary = selection != null,
        ) { expanded = true }
        DropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            shape = RectangleShape,
            tonalElevation = 0.dp,
            shadowElevation = 0.dp,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
        ) {
            DropdownMenuItem(
                text = { Text(all) },
                onClick = {
                    expanded = false
                    if (selection != null) onSelect(null)
                },
            )
            for (label in labels) {
                DropdownMenuItem(
                    text = { Text(label.name) },
                    onClick = {
                        expanded = false
                        if (selected != label.id) onSelect(label.id)
                    },
                )
            }
        }
    }
}

@Composable
internal fun AssignSeriesLabels(
    labels: List<SeriesLabel>,
    assigned: List<UInt>,
    enabled: Boolean,
    onChange: (UInt, Boolean) -> Unit,
) {
    if (labels.isEmpty()) return
    var expanded by rememberSaveable { mutableStateOf(false) }
    val names = labels.filter { it.id in assigned }.map { it.name }
    ActionButton(R.string.series_labels, enabled) { expanded = true }
    if (names.isNotEmpty()) Subtle(names.joinToString(" · "))
    if (expanded) {
        AlertDialog(
            onDismissRequest = { expanded = false },
            title = { Text(stringResource(R.string.series_labels)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    for (label in labels) {
                        val checked = label.id in assigned
                        val colors = MaterialTheme.colorScheme
                        Row(
                            Modifier.fillMaxWidth().toggleable(
                                value = checked,
                                enabled = enabled,
                                role = Role.Checkbox,
                                onValueChange = { onChange(label.id, it) },
                            ).padding(vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(
                                Modifier.size(18.dp)
                                    .border(1.dp, colors.outline)
                                    .background(if (checked) colors.primary else colors.surface),
                            )
                            Text(label.name)
                        }
                    }
                }
            },
            shape = RectangleShape,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            tonalElevation = 0.dp,
            confirmButton = { ActionButton(R.string.confirm) { expanded = false } },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LabelsPage(
    labels: List<SeriesLabel>,
    editor: LabelEditor?,
    enabled: Boolean,
    model: TrackerViewModel,
    onBack: () -> Unit,
) {
    var deletingId by rememberSaveable { mutableStateOf<Long?>(null) }
    LazyColumn(contentPadding = screenPadding, verticalArrangement = screenSpacing) {
        item {
            ActionButton(R.string.back, onClick = onBack)
            SectionHeading(R.string.manage_labels)
            ActionButton(R.string.label_create, enabled, primary = true) { model.editLabel(null) }
        }
        if (labels.isEmpty()) item {
            BorderedPanel { Subtle(stringResource(R.string.labels_empty)) }
        }
        items(labels, key = { it.id.toLong() }) { label ->
            BorderedPanel {
                Text(label.name, style = MaterialTheme.typography.titleMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    ActionButton(R.string.label_rename, enabled) { model.editLabel(label) }
                    ActionButton(R.string.label_delete, enabled) { deletingId = label.id.toLong() }
                }
            }
        }
    }
    editor?.let {
        LabelEditDialog(it, enabled, model::saveLabel, model::dismissLabelEditor)
    }
    labels.firstOrNull { it.id.toLong() == deletingId }?.let { label ->
        AlertDialog(
            onDismissRequest = { deletingId = null },
            title = { Text(stringResource(R.string.label_delete)) },
            text = { Text(stringResource(R.string.label_delete_confirm, label.name)) },
            shape = RectangleShape,
            modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
            tonalElevation = 0.dp,
            confirmButton = {
                ActionButton(R.string.label_delete, enabled) {
                    deletingId = null
                    model.deleteLabel(label)
                }
            },
            dismissButton = { ActionButton(R.string.cancel) { deletingId = null } },
        )
    }
}

@Composable
private fun LabelEditDialog(
    editor: LabelEditor,
    enabled: Boolean,
    onSave: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    var name by rememberSaveable(editor.label?.id?.toLong()) { mutableStateOf(editor.label?.name.orEmpty()) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Text(stringResource(if (editor.label == null) R.string.label_create else R.string.label_rename))
        },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                modifier = Modifier.fillMaxWidth(),
                enabled = enabled,
                singleLine = true,
                shape = RectangleShape,
                label = { Text(stringResource(R.string.label_name)) },
                isError = editor.error != null,
                supportingText = { editor.error?.let { Text(stringResource(it)) } },
            )
        },
        shape = RectangleShape,
        modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline),
        tonalElevation = 0.dp,
        confirmButton = {
            ActionButton(R.string.save, enabled && name.isNotBlank(), primary = true) { onSave(name) }
        },
        dismissButton = { ActionButton(R.string.cancel, enabled, onClick = onDismiss) },
    )
}
