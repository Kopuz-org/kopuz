@file:OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)

package moe.kopuz.kopuz.compose.ui

import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ExposedDropdownMenu
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kopuz.v1.KopuzOuterClass.FieldKindTag
import kopuz.v1.KopuzOuterClass.FieldSpec
import kopuz.v1.KopuzOuterClass.FieldValue
import kopuz.v1.KopuzOuterClass.ServiceInfo
import kopuz.v1.KopuzOuterClass.SignInKind
import kopuz.v1.KopuzOuterClass.SourceDraft
import kopuz.v1.KopuzOuterClass.SourceInfo
import kopuz.v1.KopuzOuterClass.SourceState
import moe.kopuz.kopuz.compose.I18n
import moe.kopuz.kopuz.compose.KopuzViewModel
import org.json.JSONArray

/** Opens the system folder picker and answers with a filesystem path, or null when cancelled. */
val LocalFolderPicker = compositionLocalOf<((String?) -> Unit) -> Unit> { { it(null) } }

/** What the sources page is showing over its list. */
sealed interface SourceEditor {
    data object PickService : SourceEditor
    data class New(val service: ServiceInfo) : SourceEditor
    data class Edit(val source: SourceInfo) : SourceEditor
    data class Tools(val source: SourceInfo) : SourceEditor
}

/** Every source as a segmented group: tap to make one active, its menu for the rest, then "Add source". */
@Composable
fun SourceRows(viewModel: KopuzViewModel, sources: List<SourceInfo>, onEdit: (SourceEditor) -> Unit) {
    var deleting by remember { mutableStateOf<SourceInfo?>(null) }
    var signingIn by remember { mutableStateOf<SourceInfo?>(null) }
    val scope = rememberCoroutineScope()
    SettingsGroup {
        sources.forEach { source ->
            row { shapes ->
                var menu by remember(source.id) { mutableStateOf(false) }
                GroupItem(
                    shapes,
                    selected = source.active,
                    onClick = { if (!source.active) viewModel.selectSource(source) },
                    supportingContent = {
                        val line = listOfNotNull(
                            I18n.text(source.service.name).takeIf { it.isNotBlank() },
                            source.detail.takeIf { source.hasDetail() && it.isNotBlank() },
                            stateLabel(source),
                        ).joinToString(" · ")
                        Text(line, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    },
                    leadingContent = {
                        Box(contentAlignment = Alignment.Center) {
                            if (source.hasAvatar()) {
                                Cover(source.avatar.art(), false, viewModel::cover, CircleShape, Modifier.size(40.dp), Icons.Rounded.Person)
                            } else {
                                RadioButton(selected = source.active, onClick = null)
                            }
                        }
                    },
                    trailingContent = {
                        Box {
                            IconButton(shapes = IconButtonDefaults.shapes(), onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("more_actions_for", "name" to source.name)) }
                            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                                if (!source.active) {
                                    DropdownMenuItem(text = { Text(t("source_use")) }, onClick = {
                                        menu = false
                                        viewModel.selectSource(source)
                                    })
                                }
                                if (source.settingsCount > 0) {
                                    DropdownMenuItem(text = { Text(t("edit")) }, onClick = {
                                        menu = false
                                        onEdit(SourceEditor.Edit(source))
                                    })
                                }
                                DropdownMenuItem(text = { Text(t("source_tools")) }, onClick = {
                                    menu = false
                                    onEdit(SourceEditor.Tools(source))
                                })
                                val reauth = source.reauth.takeIf { it != SignInKind.SIGN_IN_KIND_NONE && it != SignInKind.SIGN_IN_KIND_UNSPECIFIED }
                                if (reauth != null) {
                                    DropdownMenuItem(text = { Text(t("login")) }, onClick = {
                                        menu = false
                                        if (reauth == SignInKind.SIGN_IN_KIND_PASSWORD) {
                                            signingIn = source
                                        } else {
                                            scope.launch { viewModel.authenticate(source).onFailure(viewModel::failed) }
                                        }
                                    })
                                }
                                if (source.authenticated && reauth != null) {
                                    DropdownMenuItem(text = { Text(t("sign_out")) }, onClick = {
                                        menu = false
                                        viewModel.signOut(source)
                                    })
                                }
                                if (!source.permanent) {
                                    DropdownMenuItem(text = { Text(t("delete")) }, onClick = {
                                        menu = false
                                        deleting = source
                                    })
                                }
                            }
                        }
                    },
                ) { Text(source.name, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
        entry(t("add_source"), leading = { Icon(Icons.Rounded.Add, null) }) { onEdit(SourceEditor.PickService) }
    }
    deleting?.let { source ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text(t("delete")) },
            text = {
                val body = t("source_delete_body", "name" to source.name)
                Text(if (source.capabilities.downloads) "$body ${t("source_downloads_deleted")}" else body)
            },
            confirmButton = {
                TextButton(onClick = {
                    viewModel.deleteSource(source)
                    deleting = null
                }) { Text(t("delete")) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text(t("cancel")) } },
        )
    }
    signingIn?.let { source -> LoginDialog(viewModel, source) { signingIn = null } }
}

internal fun stateLabel(source: SourceInfo): String? = when {
    !source.hasState() -> null
    source.state == SourceState.SOURCE_STATE_AUTH_EXPIRED -> t("source_state_auth_expired")
    source.state == SourceState.SOURCE_STATE_OFFLINE -> t("source_state_offline")
    source.state == SourceState.SOURCE_STATE_CHECKING -> t("source_state_checking")
    source.authenticated && source.reauth != SignInKind.SIGN_IN_KIND_NONE && source.reauth != SignInKind.SIGN_IN_KIND_UNSPECIFIED -> t("signed_in")
    else -> null
}

@Composable
fun LoginDialog(viewModel: KopuzViewModel, source: SourceInfo, onDone: () -> Unit) {
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = { if (!busy) onDone() },
        title = { Text(t("login_to_service", "service" to source.name)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(username, { username = it }, label = { Text(t("username")) }, singleLine = true)
                OutlinedTextField(
                    password, { password = it }, label = { Text(t("password")) }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            TextButton(enabled = !busy, onClick = {
                if (username.isBlank() || password.isBlank()) {
                    error = t("username_and_password_required")
                    return@TextButton
                }
                busy = true
                scope.launch {
                    viewModel.login(source, username, password)
                        .onSuccess { onDone() }
                        .onFailure { error = t("login_failed", "error" to (it.message ?: "")) }
                    busy = false
                }
            }) { Text(t("login")) }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = onDone) { Text(t("cancel")) } },
    )
}

/** The services a new source can be made from. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ServicePicker(
    services: List<ServiceInfo>,
    onPick: (ServiceInfo) -> Unit,
    onBack: () -> Unit,
    outer: PaddingValues = PaddingValues(),
) {
    Scaffold(
        contentWindowInsets = pageInsets(outer),
        topBar = {
            PageBar(large = false, 
                title = { Text(t("choose_service")) },
                navigationIcon = { IconButton(shapes = IconButtonDefaults.shapes(), onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("go_back")) } },
            )
        },
    ) { padding ->
        LazyColumn(contentPadding = padding) {
            items(services, key = { it.id }) { service ->
                ListItem(
                    modifier = Modifier.clickable { onPick(service) },
                    headlineContent = { Text(I18n.text(service.name)) },
                    supportingContent = { Text(I18n.text(service.summary), maxLines = 2, overflow = TextOverflow.Ellipsis) },
                )
            }
        }
    }
}

/**
 * One form for every service: the daemon describes its fields, this renders them, checks the
 * draft, saves it as the active source and then signs in the way the check asked for.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SourceForm(viewModel: KopuzViewModel, editor: SourceEditor, onDone: () -> Unit, outer: PaddingValues = PaddingValues()) {
    val existing = (editor as? SourceEditor.Edit)?.source
    val service = (editor as? SourceEditor.New)?.service
    val fields: List<FieldSpec> = existing?.settingsList ?: service?.fieldsList.orEmpty()
    val serviceId = existing?.service?.id ?: service?.id.orEmpty()
    var name by remember { mutableStateOf(existing?.name ?: service?.let { I18n.text(it.name) }.orEmpty()) }
    val values = remember { mutableStateMapOf<String, String>().apply { fields.forEach { if (it.hasValue()) put(it.key, it.value) } } }
    val problems = remember { mutableStateMapOf<String?, String>() }
    var busy by remember { mutableStateOf(false) }
    var signIn by remember { mutableStateOf<SourceInfo?>(null) }
    val scope = rememberCoroutineScope()

    fun draft(): SourceDraft = SourceDraft.newBuilder().apply {
        existing?.let { setId(it.id) }
        setName(name)
        setService(serviceId)
        fields.filter { visible(it, values) && values[it.key] != null }.forEach { field ->
            val value = FieldValue.newBuilder().setKey(field.key).setValue(values[field.key].orEmpty()).build()
            if (field.kind.tag == FieldKindTag.FIELD_KIND_TAG_SECRET) addSecrets(value) else addValues(value)
        }
    }.build()

    fun submit() {
        busy = true
        problems.clear()
        scope.launch {
            val check = viewModel.checkDraft(draft()).getOrElse {
                problems[null] = it.message.orEmpty()
                busy = false
                return@launch
            }
            if (check.problemsCount > 0) {
                check.problemsList.forEach { problems[if (it.hasField()) it.field else null] = I18n.text(it.label) }
                busy = false
                return@launch
            }
            val saved = viewModel.saveSource(draft(), activate = existing == null).getOrElse {
                problems[null] = it.message.orEmpty()
                busy = false
                return@launch
            }
            busy = false
            when (check.signIn) {
                SignInKind.SIGN_IN_KIND_PASSWORD -> signIn = saved
                SignInKind.SIGN_IN_KIND_BROWSER -> {
                    viewModel.authenticate(saved).onFailure(viewModel::failed)
                    onDone()
                }
                else -> onDone()
            }
        }
    }

    Scaffold(
        contentWindowInsets = pageInsets(outer),
        modifier = Modifier.imePadding(),
        topBar = {
            PageBar(large = false, 
                title = { Text(existing?.name ?: service?.let { I18n.text(it.name) } ?: t("add_source")) },
                navigationIcon = { IconButton(shapes = IconButtonDefaults.shapes(), onClick = onDone) { Icon(Icons.Rounded.Close, t("cancel")) } },
            )
        },
    ) { padding ->
        LazyColumn(
            contentPadding = PaddingValues(
                start = 20.dp, end = 20.dp,
                top = padding.calculateTopPadding() + 8.dp,
                bottom = padding.calculateBottomPadding() + 24.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "name") {
                OutlinedTextField(
                    name, { name = it }, label = { Text(t("source_name")) }, singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            items(fields.filter { visible(it, values) }, key = { it.key }) { field ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (field.hasSection()) {
                        Text(
                            I18n.text(field.section), style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 12.dp),
                        )
                    }
                    Field(field, values[field.key].orEmpty(), problems[field.key]) { values[field.key] = it }
                    if (field.hasHelp()) {
                        Text(I18n.text(field.help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            problems[null]?.let { message ->
                item(key = "error") { Text(message, color = MaterialTheme.colorScheme.error) }
            }
            item(key = "save") {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
                    if (busy) LoadingIndicator(Modifier.size(40.dp))
                    Button(onClick = ::submit, enabled = !busy && name.isNotBlank(), shapes = ButtonDefaults.shapes()) {
                        Text(t(if (existing == null) "add" else "save"))
                    }
                }
            }
        }
    }
    signIn?.let { source -> LoginDialog(viewModel, source) { signIn = null; onDone() } }
}

internal fun visible(field: FieldSpec, values: Map<String, String>): Boolean =
    !field.hasShowWhen() || values[field.showWhen.key] == field.showWhen.value

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Field(field: FieldSpec, value: String, problem: String?, onChange: (String) -> Unit) {
    val label = I18n.text(field.label)
    val placeholder = field.takeIf { it.hasPlaceholder() }?.placeholder?.let { I18n.text(it) }
    when (field.kind.tag) {
        FieldKindTag.FIELD_KIND_TAG_TOGGLE -> Row(
            Modifier.fillMaxWidth().clickable { onChange((value != "true").toString()) }.padding(vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(label, Modifier.weight(1f))
            Switch(checked = value == "true", onCheckedChange = { onChange(it.toString()) })
        }
        FieldKindTag.FIELD_KIND_TAG_NOTE -> Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        FieldKindTag.FIELD_KIND_TAG_RADIO -> Column {
            Text(label, style = MaterialTheme.typography.labelLarge)
            field.kind.optionsList.forEach { option ->
                val unavailable = option.hasUnavailable() && option.unavailable.value.isNotBlank()
                Row(
                    Modifier.fillMaxWidth().selectable(value == option.value, enabled = !unavailable) { onChange(option.value) },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(selected = value == option.value, onClick = null, enabled = !unavailable)
                    Column(Modifier.padding(start = 8.dp, top = 8.dp, bottom = 8.dp)) {
                        Text(I18n.text(option.label))
                        if (unavailable) Text(I18n.text(option.unavailable), style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
        FieldKindTag.FIELD_KIND_TAG_CHOICE -> {
            var open by remember { mutableStateOf(false) }
            val shown = field.kind.optionsList.firstOrNull { it.value == value }?.let { I18n.text(it.label) } ?: value
            ExposedDropdownMenuBox(expanded = open, onExpandedChange = { open = it }) {
                OutlinedTextField(
                    value = shown,
                    onValueChange = { if (field.kind.custom) onChange(it) },
                    readOnly = !field.kind.custom,
                    label = { Text(label) },
                    trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(open) },
                    isError = problem != null,
                    supportingText = problem?.let { { Text(it) } },
                    modifier = Modifier.fillMaxWidth().menuAnchor(
                        if (field.kind.custom) ExposedDropdownMenuAnchorType.PrimaryEditable else ExposedDropdownMenuAnchorType.PrimaryNotEditable,
                    ),
                )
                ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                    field.kind.optionsList.forEach { option ->
                        DropdownMenuItem(
                            text = { Text(I18n.text(option.label)) },
                            enabled = !(option.hasUnavailable() && option.unavailable.value.isNotBlank()),
                            onClick = {
                                onChange(option.value)
                                open = false
                            },
                        )
                    }
                }
            }
        }
        FieldKindTag.FIELD_KIND_TAG_DIRECTORIES -> Directories(label, value, onChange)
        FieldKindTag.FIELD_KIND_TAG_DIRECTORY -> {
            val pick = LocalFolderPicker.current
            OutlinedTextField(
                value, onChange, label = { Text(label) }, singleLine = true,
                placeholder = placeholder?.let { { Text(it) } },
                isError = problem != null,
                supportingText = problem?.let { { Text(it) } },
                trailingIcon = {
                    IconButton(shapes = IconButtonDefaults.shapes(), onClick = { pick { path -> path?.let(onChange) } }) { Icon(Icons.Rounded.CreateNewFolder, t("add_folder")) }
                },
                modifier = Modifier.fillMaxWidth(),
            )
        }
        else -> {
            val secret = field.kind.tag == FieldKindTag.FIELD_KIND_TAG_SECRET
            OutlinedTextField(
                value, onChange, label = { Text(label + if (field.required) " *" else "") }, singleLine = true,
                placeholder = placeholder?.let { { Text(it) } },
                isError = problem != null,
                supportingText = problem?.let { { Text(it) } },
                visualTransformation = if (secret) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
                keyboardOptions = KeyboardOptions(
                    keyboardType = when (field.kind.tag) {
                        FieldKindTag.FIELD_KIND_TAG_URL -> KeyboardType.Uri
                        FieldKindTag.FIELD_KIND_TAG_SECRET -> KeyboardType.Password
                        else -> KeyboardType.Text
                    },
                ),
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/** A list of folders, kept as the one JSON array of paths the daemon reads. */
@Composable
private fun Directories(label: String, value: String, onChange: (String) -> Unit) {
    val pick = LocalFolderPicker.current
    val paths = remember(value) {
        runCatching { JSONArray(value.ifBlank { "[]" }).let { array -> List(array.length()) { array.getString(it) } } }.getOrDefault(emptyList())
    }
    fun write(list: List<String>) = onChange(JSONArray(list).toString())
    Column {
        Text(label, style = MaterialTheme.typography.labelLarge)
        paths.forEach { path ->
            ListItem(
                headlineContent = { Text(path, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                trailingContent = { IconButton(shapes = IconButtonDefaults.shapes(), onClick = { write(paths - path) }) { Icon(Icons.Rounded.Close, t("remove")) } },
            )
        }
        OutlinedButton(shapes = ButtonDefaults.shapes(), onClick = { pick { path -> if (path != null && path !in paths) write(paths + path) } }) {
            Icon(Icons.Rounded.CreateNewFolder, null, Modifier.size(ButtonDefaults.IconSize))
            Text(t("add_folder"), Modifier.padding(start = 8.dp))
        }
    }
}
