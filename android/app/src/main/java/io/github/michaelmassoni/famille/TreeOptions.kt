package io.github.michaelmassoni.famille

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.michaelmassoni.famille.core.Choices

/**
 * The tree options, as in the desktop's options popover: whether boxes show relationships and
 * photos (this device only), and how they show names and colours (the tree's own settings, saved
 * in the file and undoable like any edit).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TreeOptionsSheet(model: TreeViewModel, state: TreeState, choices: Choices, onDismiss: () -> Unit) {
    val options = state.options ?: return
    val display = state.display ?: return
    val editable = state.editable
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
        ) {
            Text(
                "Tree options",
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(start = 16.dp),
            )
            Section("Show") {
                SwitchRow("Show relationships", options.showLabels, true) { on ->
                    model.setOptions(options.copy(showLabels = on))
                }
                SwitchRow("Show photos", options.showPhotos, true) { on ->
                    model.setOptions(options.copy(showPhotos = on))
                }
                SwitchRow("Expand all", state.expanded, true) { on -> model.setExpanded(on) }
                Text(
                    "The tree starts with close family; tap + and ↑ to show more. Turning Expand " +
                        "all off goes back to close family.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                )
            }
            Section("Names and colours") {
                ChoiceField("Names", choices.nameShows, display.names.toInt(), { i ->
                    model.setDisplay(display.copy(names = i.toUInt()))
                }, enabled = editable)
                SwitchRow("Surname first", display.surnameFirst, editable) { on ->
                    model.setDisplay(display.copy(surnameFirst = on))
                }
                SwitchRow("Middle names", display.middleNames, editable) { on ->
                    model.setDisplay(display.copy(middleNames = on))
                }
                SwitchRow("Nicknames", display.nicknames, editable) { on ->
                    model.setDisplay(display.copy(nicknames = on))
                }
                ChoiceField("Colour boxes by", choices.colourBys, display.colourBy.toInt(), { i ->
                    model.setDisplay(display.copy(colourBy = i.toUInt()))
                }, enabled = editable)
            }
            Text(
                if (editable) {
                    "Names and colours are saved in the tree, so every device shows them the same way."
                } else {
                    "Names and colours are saved in the tree, which can’t be changed here."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp),
            )
        }
    }
}
