package io.github.michaelmassoni.famille

import android.app.Application
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.os.Process
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.edit
import androidx.core.net.toUri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.michaelmassoni.famille.core.FamilleException
import io.github.michaelmassoni.famille.core.BoxRole
import io.github.michaelmassoni.famille.core.ConflictInfo
import io.github.michaelmassoni.famille.core.DisplaySettings
import io.github.michaelmassoni.famille.core.FoldToggle
import io.github.michaelmassoni.famille.core.History
import io.github.michaelmassoni.famille.core.LayoutOptions
import io.github.michaelmassoni.famille.core.ListedPerson
import io.github.michaelmassoni.famille.core.NewRelative
import io.github.michaelmassoni.famille.core.PersonDetails
import io.github.michaelmassoni.famille.core.SaveStep
import io.github.michaelmassoni.famille.core.Session
import io.github.michaelmassoni.famille.core.SyncResult
import io.github.michaelmassoni.famille.core.TreeLayout
import io.github.michaelmassoni.famille.core.setFold
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** What the screens show. Everything in it comes from the core; the app only draws it. */
data class TreeState(
    val loading: Boolean = false,
    val name: String = "",
    /** Made by a newer Famille: shown, never saved. */
    val readOnly: Boolean = false,
    /** Whether Android lets the app write to the file (not always so for files from other apps). */
    val canWrite: Boolean = true,
    val issues: List<String> = emptyList(),
    /** The selected person, outlined on the tree and shown in the sheet. */
    val focus: String? = null,
    /** The home person, whom the tree is drawn around (`format.md`). */
    val home: String? = null,
    val layout: TreeLayout? = null,
    /** Whose box stays still on screen when [layout] changes (a pressed toggle, a new home). */
    val anchor: String? = null,
    /** A request to bring someone into the middle of the screen. */
    val centre: Centre? = null,
    /** A request to fit the tree on screen (on open, Expand all, reset); counts up. */
    val fit: Long = 0,
    /** Whether Expand all is on (`layout.md`, "Folds"). */
    val expanded: Boolean = false,
    /** The selected person, for the sheet under the tree. */
    val focused: PersonDetails? = null,
    val photos: Map<String, ImageBitmap> = emptyMap(),
    val history: History? = null,
    /** A short message for the snackbar. */
    val message: String? = null,
    /** Someone the drawing can't reach by opening folds: offer to make them the home person. */
    val offerHome: String? = null,
    /** Changes from another device that clash with this device's: the user picks per field. */
    val conflicts: List<ConflictInfo>? = null,
    /** Why the last save failed, until a save succeeds. */
    val saveError: String? = null,
    /** Per device: whether boxes show relationship labels and photos. */
    val options: LayoutOptions? = null,
    /** The tree's own settings for names and colours, saved in the file. */
    val display: DisplaySettings? = null,
    /** The open file. */
    val file: Uri? = null,
) {
    val editable get() = layout != null && !readOnly && canWrite
}

/** Centre the tree on [person]; [n] tells repeated requests apart. */
data class Centre(val person: String, val n: Long)

/** A tree the app can reopen: one the user picked or created and can still read. */
data class RecentTree(val uri: Uri, val name: String, val file: String, val location: String)

/** Which screen is showing. The tree is always underneath, with the focused person in a sheet. */
sealed interface Page {
    data object Tree : Page

    /**
     * The sheet pulled up to show a person's details; the tree is centred on them. `fresh` when
     * just added: the first field gets the keyboard.
     */
    data class Person(val id: String, val fresh: Boolean = false) : Page

    /** Choosing someone: to show (search), or to make an existing partner or parent of [person]. */
    data class Pick(val kind: PickKind, val person: String? = null) : Page
}

enum class PickKind { Search, Partner, Parent }

/**
 * Holds the open tree (a core [Session]) across configuration changes. Files are read and
 * written through the Storage Access Framework, so they can live in any folder a sync app
 * manages. Changes are saved a moment after each edit and when the app goes to the background;
 * changes another device made to the file are merged in first, as on the desktop.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class TreeViewModel(app: Application) : AndroidViewModel(app) {
    private val prefs = app.getSharedPreferences("famille", 0)
    private val dataDir = app.filesDir.resolve("sync").absolutePath

    /** Every call into the session runs here, one at a time and in order. */
    private val core = Dispatchers.IO.limitedParallelism(1)

    private var session: Session? = null
    private var file: Uri? = null
    private var options: LayoutOptions? = null

    /** This device's folds for the open tree (`layout.md`, "Folds"), kept in prefs by file. */
    private var folds: List<String> = emptyList()
    private var centres = 0L
    private var saveJob: Job? = null

    private val _state = MutableStateFlow(TreeState())
    val state: StateFlow<TreeState> = _state.asStateFlow()

    private val _recent = MutableStateFlow<List<RecentTree>>(emptyList())

    /** Trees opened before, most recent first, for switching between them. */
    val recent: StateFlow<List<RecentTree>> = _recent.asStateFlow()

    private val _pages = MutableStateFlow<List<Page>>(listOf(Page.Tree))
    val pages: StateFlow<List<Page>> = _pages.asStateFlow()

    private val _settings = MutableStateFlow(false)

    /** Whether the Settings page is open, over whatever else is showing. */
    val settings: StateFlow<Boolean> = _settings.asStateFlow()

    fun showSettings(open: Boolean) {
        _settings.value = open
    }

    init {
        loadRecent()
    }

    // ---- Files ----------------------------------------------------------------------------

    /** Reopens the last file, if the app still has permission to read it. */
    fun reopenLast() {
        val uri = prefs.getString(LAST_FILE, null)?.let(Uri::parse) ?: return
        val granted = getApplication<Application>().contentResolver.persistedUriPermissions
            .any { it.uri == uri && it.isReadPermission }
        if (granted) open(uri, persist = false)
    }

    /**
     * Opens a `.famille` file. Files picked with the system picker are remembered and reopened
     * next time; files opened from another app (a VIEW intent) usually can't be.
     */
    fun open(uri: Uri, persist: Boolean = true) {
        _settings.value = false
        _state.update { it.copy(loading = true) }
        viewModelScope.launch {
            saveNow()
            val app = getApplication<Application>()
            val result = withContext(core) {
                runCatching {
                    val bytes = app.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: error("The file couldn't be read.")
                    Session.open(bytes, dataDir)
                }
            }
            result.onSuccess { s ->
                if (persist) remember(uri)
                load(s, uri)
            }.onFailure { e ->
                _state.update { it.copy(loading = false, message = message(e)) }
            }
        }
    }

    /** Starts a new tree in the (empty) file the user just created. */
    fun create(name: String, uri: Uri) {
        _state.update { it.copy(loading = true) }
        viewModelScope.launch {
            saveNow()
            val s = withContext(core) { Session.create(name, dataDir) }
            remember(uri)
            load(s, uri)
            if (!save()) return@launch
            s.homePerson()?.let { show(it, fresh = true) }
        }
    }

    private suspend fun load(s: Session, uri: Uri) {
        withContext(core) {
            session?.close()
            session = s
            file = uri
            options = s.defaultOptions().copy(showLabels = prefs.getBoolean(SHOW_LABELS, false))
            folds = prefs.getString(FOLDS + uri, null)?.lines()?.filter { it.isNotBlank() }.orEmpty()
        }
        _pages.value = listOf(Page.Tree)
        _state.value = TreeState(
            name = s.treeName(),
            readOnly = s.isReadOnly(),
            canWrite = canWrite(uri),
            issues = s.issues(),
            focus = s.homePerson(),
            home = s.homePerson(),
            file = uri,
            expanded = folds.firstOrNull() == "all",
            fit = _state.value.fit + 1,
        )
        note(uri, s.treeName())
        withContext(core) { refresh() }
    }

    private fun remember(uri: Uri) {
        val resolver = getApplication<Application>().contentResolver
        val both = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        try {
            resolver.takePersistableUriPermission(uri, both)
        } catch (_: SecurityException) {
            try {
                resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            } catch (_: SecurityException) {
                return // Not a persistable grant (opened from another app): don't remember it.
            }
        }
        prefs.edit { putString(LAST_FILE, uri.toString()) }
    }

    private fun persisted(): Set<Uri> =
        getApplication<Application>().contentResolver.persistedUriPermissions
            .filter { it.isReadPermission }.map { it.uri }.toSet()

    private fun recentEntries(): List<Pair<Uri, String>> =
        prefs.getString(RECENT, null).orEmpty().lines().mapNotNull { line ->
            val parts = line.split('\t', limit = 2)
            if (parts.size == 2) parts[0].toUri() to parts[1] else null
        }

    /** Puts [uri] at the top of the recent trees, if the app can open it again later. */
    private fun note(uri: Uri, name: String) {
        if (uri !in persisted()) return
        val entries = listOf(uri to name) + recentEntries().filter { it.first != uri }
        prefs.edit {
            putString(
                RECENT,
                entries.take(MAX_RECENT).joinToString("\n") { (u, n) -> "$u\t${n.replace(Regex("[\t\n]"), " ")}" },
            )
        }
        loadRecent()
    }

    private fun loadRecent() {
        viewModelScope.launch {
            _recent.value = withContext(Dispatchers.IO) {
                val granted = persisted()
                recentEntries().filter { it.first in granted }.map { (u, n) -> describe(u, n) }
            }
        }
    }

    /** The file's name and, as far as Android says, which folder or app it is in. */
    private fun describe(uri: Uri, name: String): RecentTree {
        val app = getApplication<Application>()
        val file = runCatching {
            app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        }.getOrNull() ?: uri.lastPathSegment.orEmpty().substringAfterLast('/')
        val authority = uri.authority.orEmpty()
        val location = when (authority) {
            "com.android.externalstorage.documents" -> {
                // Document ids here are "volume:path/to/file".
                val id = runCatching { DocumentsContract.getDocumentId(uri) }.getOrDefault("")
                val volume = id.substringBefore(':')
                val folder = id.substringAfter(':', "").substringBeforeLast('/', "")
                val root = if (volume == "primary") "Internal storage" else volume
                if (folder.isEmpty()) root else "$root/$folder"
            }
            "com.android.providers.downloads.documents" -> "Downloads"
            else -> {
                val pm = app.packageManager
                val provider = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    pm.resolveContentProvider(authority, PackageManager.ComponentInfoFlags.of(0))
                } else {
                    ("DEPRECATION")
                    pm.resolveContentProvider(authority, 0)
                }
                provider?.applicationInfo?.loadLabel(pm)?.toString() ?: authority
            }
        }
        return RecentTree(uri, name, file, location)
    }

    private fun canWrite(uri: Uri): Boolean =
        getApplication<Application>().checkUriPermission(
            uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
        ) == PackageManager.PERMISSION_GRANTED

    // ---- Saving and syncing ---------------------------------------------------------------

    /** Saves a moment after the last edit, so a burst of edits is one write. */
    private fun scheduleSave() {
        saveJob?.cancel()
        saveJob = viewModelScope.launch {
            delay(SAVE_DELAY_MS)
            save()
        }
    }

    /** Saves any unsaved changes now (the app is going to the background). */
    fun saveNow() {
        saveJob?.cancel()
        viewModelScope.launch { save() }
    }

    /**
     * Writes the tree to its file, following `format.md` ("Saving"): read what is there, merge
     * in another device's changes, keep the old version as a backup, write, and put the old
     * version back if the write fails.
     */
    private suspend fun save(): Boolean = withContext(core) {
        val s = session ?: return@withContext true
        val uri = file ?: return@withContext true
        if (!s.history().unsaved || !_state.value.editable) return@withContext true
        val resolver = getApplication<Application>().contentResolver
        val result = runCatching {
            val onDisk = resolver.openInputStream(uri)?.use { it.readBytes() } ?: ByteArray(0)
            when (val step = s.prepareSave(onDisk, stamp())) {
                is SaveStep.Conflicts -> {
                    _state.update { it.copy(conflicts = step.conflicts) }
                    false
                }
                is SaveStep.Write -> {
                    try {
                        write(uri, step.bytes)
                    } catch (e: Exception) {
                        if (onDisk.isNotEmpty()) runCatching { write(uri, onDisk) }
                        throw e
                    }
                    s.saved(step.bytes)
                    if (step.merged) {
                        refresh()
                        post("Merged changes from another device")
                    }
                    true
                }
            }
        }
        result.onSuccess { saved ->
            _state.update { it.copy(saveError = null, history = s.history()) }
            return@withContext saved
        }
        val reason = message(result.exceptionOrNull())
        _state.update { it.copy(saveError = reason, history = s.history()) }
        false
    }

    private fun write(uri: Uri, bytes: ByteArray) {
        val out = getApplication<Application>().contentResolver.openOutputStream(uri, "wt")
            ?: error("The file couldn't be written.")
        out.use { it.write(bytes) }
    }

    /** Merges in changes another device made while the app was away. */
    fun checkForChanges() {
        viewModelScope.launch {
            withContext(core) {
                val s = session ?: return@withContext
                val uri = file ?: return@withContext
                runCatching {
                    val onDisk = getApplication<Application>().contentResolver
                        .openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching
                    when (val r = s.syncWith(onDisk)) {
                        is SyncResult.Conflicts -> _state.update { it.copy(conflicts = r.conflicts) }
                        is SyncResult.Merged -> if (r.changed) {
                            refresh()
                            post("Updated with changes from another device")
                        }
                        SyncResult.UpToDate -> {}
                    }
                }.onFailure { e -> post(message(e)) }
            }
        }
    }

    /** Keeps the chosen side of each conflict (`true`: the other device's), then saves. */
    fun resolveConflicts(takeTheirs: List<Boolean>) {
        _state.update { it.copy(conflicts = null) }
        edit { it.resolve(takeTheirs); null }
    }

    fun postponeConflicts() {
        _state.update { it.copy(conflicts = null) }
        viewModelScope.launch { withContext(core) { session?.postpone() } }
        post("Not saved: changes from another device are waiting for review")
    }

    fun retrySave() = saveNow()

    // ---- Navigation -----------------------------------------------------------------------

    /**
     * Selects [person]: their box is outlined and the sheet shows them; the drawing stays as it
     * is. Someone folded away is revealed first, and the tree centres on them.
     */
    fun focus(person: String) {
        viewModelScope.launch {
            if (!reveal(person)) return@launch
            _state.update { it.copy(focus = person) }
            withContext(core) { refresh() }
        }
    }

    /** Back to the home person, in the middle of the screen. */
    fun goHome() {
        _pages.value = listOf(Page.Tree)
        session?.homePerson()?.let { show(it, open = false) }
    }

    /** Selects a person, opens their details unless [open] is false, and centres the tree on them. */
    fun show(person: String, fresh: Boolean = false, open: Boolean = true) {
        viewModelScope.launch {
            if (!reveal(person)) return@launch
            _state.update { it.copy(focus = person, centre = Centre(person, ++centres)) }
            if (open) {
                _pages.update { stack -> stack.filter { it is Page.Tree } + Page.Person(person, fresh) }
            }
            withContext(core) { refresh() }
        }
    }

    /**
     * Makes sure [person] is drawn, opening folds if they are folded away. When they can't be
     * reached that way, offers to make them the home person and returns false.
     */
    private suspend fun reveal(person: String): Boolean = withContext(core) {
        val s = session ?: return@withContext false
        val home = s.homePerson() ?: return@withContext false
        if (_state.value.layout?.boxes?.any { it.person == person && it.role != BoxRole.GHOST } == true) {
            return@withContext true
        }
        val opened = runCatching { s.reveal(home, folds, person) }.getOrNull()
        if (opened == null) {
            _state.update { it.copy(offerHome = person) }
            return@withContext false
        }
        setFolds(opened)
        true
    }

    /** A fold toggle was pressed: fold or open that branch, keeping its box still on screen. */
    fun toggle(t: FoldToggle) {
        viewModelScope.launch {
            withContext(core) {
                setFolds(setFold(folds, t.key, !t.open))
                refresh(anchor = t.person)
            }
        }
    }

    /** Makes [person] the home person: the tree is drawn around them and labels word from them. */
    fun makeHome(person: String) {
        _state.update { it.copy(offerHome = null) }
        viewModelScope.launch {
            withContext(core) {
                val s = session ?: return@withContext
                runCatching { s.setHome(person) }.onFailure { e -> post(message(e)) }
                _state.update { it.copy(focus = person) }
                refresh(anchor = person)
            }
            // Someone who wasn't drawn before is brought into view.
            _state.update { it.copy(centre = Centre(person, ++centres)) }
            scheduleSave()
        }
    }

    fun offerHomeShown() = _state.update { it.copy(offerHome = null) }

    /** Expand all, or back to close family when [on] is false; the choices made by hand go. */
    fun setExpanded(on: Boolean) {
        viewModelScope.launch {
            withContext(core) {
                setFolds(if (on) listOf("all") else emptyList())
                refresh(anchor = _state.value.focus)
            }
            _state.update { it.copy(fit = it.fit + 1) }
        }
    }

    private fun setFolds(new: List<String>) {
        folds = new
        _state.update { it.copy(expanded = new.firstOrNull() == "all") }
        file?.let { uri -> prefs.edit { putString(FOLDS + uri, new.joinToString("\n")) } }
    }

    fun pick(kind: PickKind, person: String? = null) {
        _pages.update { it + Page.Pick(kind, person) }
    }

    fun back() {
        _pages.update { if (it.size > 1) it.dropLast(1) else it }
    }

    /** The details sheet was swiped down: back to the tree, keeping any picker on top. */
    fun collapse() {
        _pages.update { stack -> stack.filter { it !is Page.Person } }
    }

    /** People to choose from on a [Page.Pick]. */
    suspend fun people(page: Page.Pick, query: String): List<ListedPerson> = withContext(core) {
        val s = session ?: return@withContext emptyList()
        when (page.kind) {
            PickKind.Search -> s.search(query)
            PickKind.Partner, PickKind.Parent -> {
                val all = s.candidates(page.person ?: return@withContext emptyList(), page.kind == PickKind.Parent)
                if (query.isBlank()) all else {
                    val matching = s.search(query).map { it.id }.toSet()
                    all.filter { it.id in matching }
                }
            }
        }
    }

    /** Someone was chosen on a [Page.Pick]. */
    fun picked(page: Page.Pick, chosen: String) {
        _pages.update { it.dropLast(1) }
        when (page.kind) {
            PickKind.Search -> show(chosen)
            PickKind.Partner -> page.person?.let { p -> edit { it.addExistingPartner(p, chosen); null } }
            PickKind.Parent -> page.person?.let { p -> edit { it.addExistingParent(p, chosen); null } }
        }
    }

    // ---- Editing --------------------------------------------------------------------------

    /**
     * Runs one edit in the core, then redraws and saves soon after. The edit may return a notice
     * for the user ("Saved the date as text …").
     */
    fun edit(block: (Session) -> String?) {
        viewModelScope.launch {
            withContext(core) {
                val s = session ?: return@withContext
                runCatching { block(s) }
                    .onSuccess { notice -> notice?.let(::post) }
                    .onFailure { e -> post(message(e)) }
                refresh()
            }
            scheduleSave()
        }
    }

    /** Adds a relative of [person] and opens their details to fill in. */
    fun addRelative(person: String, relative: NewRelative) {
        viewModelScope.launch {
            val added = withContext(core) {
                runCatching { session?.addRelative(person, relative) }
                    .onFailure { e -> post(message(e)) }
                    .getOrNull()
            }
            scheduleSave()
            added?.let { show(it, fresh = true) }
        }
    }

    fun deletePerson(person: String) {
        val s = session ?: return
        viewModelScope.launch {
            val alone = withContext(core) { s.search("").size <= 1 }
            if (alone) {
                post("A tree needs at least one person")
                return@launch
            }
            _pages.value = listOf(Page.Tree)
            edit { it.deletePerson(person); null }
        }
    }

    fun setPhoto(person: String, image: Uri) {
        viewModelScope.launch {
            val bytes = withContext(Dispatchers.IO) {
                runCatching {
                    getApplication<Application>().contentResolver.openInputStream(image)
                        ?.use { it.readBytes() }
                }.getOrNull()
            } ?: return@launch post("The picture couldn't be read")
            edit {
                it.setPhoto(person, bytes)
                // A new photo should be seen, as on the desktop.
                options = options?.copy(showPhotos = true)
                null
            }
        }
    }

    // ---- Tree options ---------------------------------------------------------------------

    /** Shows or hides relationship labels and photos on this device. */
    fun setOptions(new: LayoutOptions) {
        prefs.edit { putBoolean(SHOW_LABELS, new.showLabels) }
        viewModelScope.launch {
            withContext(core) {
                options = new
                refresh(anchor = _state.value.focus)
            }
        }
    }

    /** Changes how the tree's boxes show names and colours: an undoable edit, saved in the file. */
    fun setDisplay(display: DisplaySettings) = edit { it.setDisplaySettings(display); null }

    fun undo() = edit { s -> s.undo()?.let { "Undid: $it" } }

    fun redo() = edit { s -> s.redo()?.let { "Redid: $it" } }

    fun messageShown() = _state.update { it.copy(message = null) }

    private fun post(text: String) = _state.update { it.copy(message = text) }

    /**
     * Lays the tree out again around the home person and reloads what the open pages show,
     * keeping [anchor]'s box still on screen. Runs on [core].
     */
    private fun refresh(anchor: String? = null) {
        val s = session ?: return
        val opts = options ?: return
        val home = s.homePerson()
        var focus = _state.value.focus
        if (focus == null || !s.hasPerson(focus)) focus = home
        if (focus == null || home == null) {
            _state.update { it.copy(loading = false, layout = null, focused = null) }
            return
        }
        // A person page whose person was deleted (or undone away) closes.
        _pages.update { stack -> stack.filter { it !is Page.Person || s.hasPerson(it.id) } }
        val result = runCatching {
            val layout = s.layout(home, opts, folds)
            val focused = s.details(focus)
            val photos = loadPhotos(s, layout, listOfNotNull(focused.photo), _state.value.photos)
            _state.update {
                it.copy(
                    loading = false,
                    name = s.treeName(),
                    focus = focus,
                    home = home,
                    layout = layout,
                    anchor = anchor,
                    focused = focused,
                    photos = photos,
                    history = s.history(),
                    options = opts,
                    display = s.displaySettings(),
                )
            }
        }
        result.onFailure { e -> _state.update { it.copy(loading = false, message = message(e)) } }
    }

    override fun onCleared() {
        session?.close()
        session = null
    }

    private fun message(e: Throwable?): String = when (e) {
        is FamilleException.File -> e.reason
        is FamilleException.Edit -> e.reason
        else -> e?.message
    } ?: "Something went wrong."

    companion object {
        private const val LAST_FILE = "last-file"
        private const val RECENT = "recent-files"
        private const val FOLDS = "folds:"
        private const val SHOW_LABELS = "show-labels"
        private const val MAX_RECENT = 10
        private const val SAVE_DELAY_MS = 1500L

        private fun stamp(): String = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(Date())

        /** Decodes the photos a layout and the open pages show, reusing ones already decoded. */
        private fun loadPhotos(
            s: Session,
            layout: TreeLayout,
            extra: List<String>,
            known: Map<String, ImageBitmap>,
        ): Map<String, ImageBitmap> {
            val wanted = (if (layout.showPhotos) layout.boxes.mapNotNull { it.photo } else emptyList()) + extra
            val out = known.filterKeys { it in wanted }.toMutableMap()
            for (id in wanted.distinct()) {
                if (id in out) continue
                val bytes = s.media(id) ?: continue
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let {
                    out[id] = it.asImageBitmap()
                }
            }
            return out
        }
    }
}
