@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.I18n

/** The daemon's generic field rows, in their sections, editing [values]. */
fun LazyListScope.fieldRows(fields: List<K.FieldSpec>, values: SnapshotStateMap<String, String>) {
    items(fields.filter { visible(it, values) }, key = { "field:" + it.key }) { field ->
        Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (field.hasSection()) {
                Text(
                    I18n.text(field.section), style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 12.dp),
                )
            }
            Field(field, values[field.key].orEmpty(), null) { values[field.key] = it }
            if (field.hasHelp()) {
                Text(I18n.text(field.help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** A page editing one set of daemon fields: loads them, saves the changed values, and shows what came back. */
@Composable
fun FieldsPage(
    title: String,
    padding: PaddingValues,
    onBack: () -> Unit,
    load: suspend () -> List<K.FieldSpec>?,
    save: suspend (List<K.FieldValue>) -> List<K.FieldSpec>?,
    extra: LazyListScope.() -> Unit = {},
) {
    var fields by remember { mutableStateOf<List<K.FieldSpec>?>(null) }
    val values = remember { mutableStateMapOf<String, String>() }
    val scope = rememberCoroutineScope()
    fun show(loaded: List<K.FieldSpec>) {
        fields = loaded
        values.clear()
        loaded.forEach { if (it.hasValue()) values[it.key] = it.value }
    }
    LaunchedEffect(Unit) { load()?.let(::show) }
    ListPage(title, padding, onBack) {
        fields?.let { list ->
            fieldRows(list, values)
            item(key = "save") {
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.End) {
                    Button(shapes = ButtonDefaults.shapes(), onClick = {
                        val changed = list.filter { values[it.key].orEmpty() != it.value }
                            .map { K.FieldValue.newBuilder().setKey(it.key).setValue(values[it.key].orEmpty()).build() }
                        scope.launch { save(changed)?.let(::show) }
                    }) { Text(t("save")) }
                }
            }
        }
        extra()
    }
}
