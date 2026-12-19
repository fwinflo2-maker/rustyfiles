package com.rustyfiles.ferry

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.rf_android.Ferry
import uniffi.rf_android.FerryConfig
import uniffi.rf_android.FerryLink
import uniffi.rf_android.FerryListener
import uniffi.rf_android.FerryOffer
import uniffi.rf_android.FerryPeer
import uniffi.rf_android.FerryResult
import uniffi.rf_android.FerrySpeed
import uniffi.rf_android.FerryStatus
import uniffi.rf_android.FerryVisibility
import java.io.File
import java.util.UUID

data class PairingPrompt(
    val peerId: String,
    val peerName: String,
    val code: String,
)

enum class TransferDirection { SEND, RECEIVE }

enum class TransferStatus { IN_PROGRESS, COMPLETED, CANCELLED, FAILED }

data class TransferItem(
    val id: Long,
    val direction: TransferDirection,
    val peerName: String,
    val names: List<String>,
    val doneBytes: Long,
    val totalBytes: Long,
    val status: TransferStatus,
    val error: String? = null,
    val savedUris: List<Uri> = emptyList(),
    val localPaths: List<String> = emptyList(),
)

object FerryController : FerryListener {
    private const val PREFS_NAME = "ferry_prefs"
    private const val KEY_DEVICE_NAME = "device_name"
    private const val KEY_AUTO_ACCEPT = "auto_accept_trusted"
    private const val KEY_VISIBILITY = "visibility"
    private const val KEY_RECEIVED_FOLDER_URI = "received_folder_uri"
    private const val KEY_PEER_OS_PREFIX = "peer_os_"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private lateinit var appContext: Context
    private var ferry: Ferry? = null
    private val stagedBatches = mutableMapOf<Long, File>()

    private val _deviceName = MutableStateFlow(Build.MODEL ?: "Android")
    val deviceName: StateFlow<String> = _deviceName.asStateFlow()

    private val _autoAcceptTrusted = MutableStateFlow(false)
    val autoAcceptTrusted: StateFlow<Boolean> = _autoAcceptTrusted.asStateFlow()

    private val _receivedFolderUri = MutableStateFlow<Uri?>(null)
    val receivedFolderUri: StateFlow<Uri?> = _receivedFolderUri.asStateFlow()

    private val _receivedFolderLabel = MutableStateFlow("Downloads/Ferry")
    val receivedFolderLabel: StateFlow<String> = _receivedFolderLabel.asStateFlow()

    private val _deviceId = MutableStateFlow("")
    val deviceId: StateFlow<String> = _deviceId.asStateFlow()

    private val _fingerprint = MutableStateFlow("")
    val fingerprint: StateFlow<String> = _fingerprint.asStateFlow()

    private val _visibility = MutableStateFlow(FerryVisibility.EVERYONE)
    val visibility: StateFlow<FerryVisibility> = _visibility.asStateFlow()

    private val _netStatus = MutableStateFlow<FerryStatus>(FerryStatus.Ready)
    val netStatus: StateFlow<FerryStatus> = _netStatus.asStateFlow()

    private val _peers = MutableStateFlow<List<FerryPeer>>(emptyList())
    val peers: StateFlow<List<FerryPeer>> = _peers.asStateFlow()

    private val _trustedPeers = MutableStateFlow<List<FerryPeer>>(emptyList())
    val trustedPeers: StateFlow<List<FerryPeer>> = _trustedPeers.asStateFlow()

    private val _incomingOffers = MutableStateFlow<List<FerryOffer>>(emptyList())
    val incomingOffers: StateFlow<List<FerryOffer>> = _incomingOffers.asStateFlow()

    private val _pairingPrompt = MutableStateFlow<PairingPrompt?>(null)
    val pairingPrompt: StateFlow<PairingPrompt?> = _pairingPrompt.asStateFlow()

    private val _transfers = MutableStateFlow<List<TransferItem>>(emptyList())
    val transfers: StateFlow<List<TransferItem>> = _transfers.asStateFlow()

    private val _speedResults = MutableStateFlow<Map<String, FerrySpeed>>(emptyMap())
    val speedResults: StateFlow<Map<String, FerrySpeed>> = _speedResults.asStateFlow()

    private val _speedTestingPeers = MutableStateFlow<Set<String>>(emptySet())
    val speedTestingPeers: StateFlow<Set<String>> = _speedTestingPeers.asStateFlow()

    private val _pendingShareUris = MutableStateFlow<List<Uri>>(emptyList())
    val pendingShareUris: StateFlow<List<Uri>> = _pendingShareUris.asStateFlow()

    private val _bannerMessage = MutableStateFlow<String?>(null)
    val bannerMessage: StateFlow<String?> = _bannerMessage.asStateFlow()

    private val _exitRequested = MutableStateFlow(false)
    val exitRequested: StateFlow<Boolean> = _exitRequested.asStateFlow()

    fun init(context: Context) {
        appContext = context.applicationContext
        val prefs = appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val savedName = prefs.getString(KEY_DEVICE_NAME, null)?.takeIf { it.isNotBlank() }
            ?: Build.MODEL?.takeIf { it.isNotBlank() }
            ?: "Android"
        val savedAutoAccept = prefs.getBoolean(KEY_AUTO_ACCEPT, false)
        val savedVis = when (prefs.getString(KEY_VISIBILITY, "everyone")) {
            "off" -> FerryVisibility.OFF
            "trusted" -> FerryVisibility.TRUSTED
            else -> FerryVisibility.EVERYONE
        }

        _deviceName.value = savedName
        _autoAcceptTrusted.value = savedAutoAccept
        _visibility.value = savedVis

        val savedFolderStr = prefs.getString(KEY_RECEIVED_FOLDER_URI, null)
        val savedFolderUri = savedFolderStr?.let { runCatching { Uri.parse(it) }.getOrNull() }
        _receivedFolderUri.value = savedFolderUri
        _receivedFolderLabel.value = resolveFolderLabel(savedFolderUri)

        startFerry(savedName, savedAutoAccept, savedVis)
    }

    private fun startFerry(name: String, autoAccept: Boolean, vis: FerryVisibility) {
        ferry?.stop()
        ferry = null

        val stateDir = File(appContext.filesDir, "ferry_state").apply { mkdirs() }
        val inboxDir = File(appContext.filesDir, "inbox").apply { mkdirs() }

        val config = FerryConfig(
            name = name,
            os = "android",
            stateDir = stateDir.absolutePath,
            inbox = inboxDir.absolutePath,
            autoAcceptTrusted = autoAccept,
            port = 0u,
            discovery = true,
            everyoneMinutes = 0u,
            localOnly = false,
        )

        try {
            val instance = Ferry.start(config, this)
            ferry = instance
            _deviceId.value = instance.id()
            _fingerprint.value = instance.fingerprint()
            refreshTrustedPeers(instance)
            instance.setVisibility(vis)
            _visibility.value = instance.visibility()
            reportNetworkLink(instance)
            syncServiceState()
        } catch (e: Exception) {
            _bannerMessage.value = "Failed to start Ferry: ${e.message}"
        }
    }

    private fun reportNetworkLink(instance: Ferry) {
        try {
            val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            val caps = cm?.getNetworkCapabilities(cm.activeNetwork)
            if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
                val wm = appContext.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
                @Suppress("DEPRECATION")
                val mbps = wm?.connectionInfo?.linkSpeed?.takeIf { it > 0 } ?: 150
                instance.setLink(FerryLink.WIFI, mbps.toUInt())
            } else if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) {
                instance.setLink(FerryLink.ETHERNET, 1000u)
            } else {
                instance.setLink(FerryLink.OTHER, 100u)
            }
        } catch (_: Exception) {
        }
    }

    private fun syncServiceState() {
        val activeTransfers = _transfers.value.any { it.status == TransferStatus.IN_PROGRESS }
        val vis = _visibility.value
        val active = vis != FerryVisibility.OFF || activeTransfers
        val label = when {
            activeTransfers -> "Transferring files..."
            vis == FerryVisibility.EVERYONE -> "Visible to everyone"
            vis == FerryVisibility.TRUSTED -> "Visible to trusted devices"
            else -> "Off"
        }
        FerryService.sync(appContext, active, label)
    }

    fun setVisibility(vis: FerryVisibility) {
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(
                KEY_VISIBILITY,
                when (vis) {
                    FerryVisibility.OFF -> "off"
                    FerryVisibility.TRUSTED -> "trusted"
                    FerryVisibility.EVERYONE -> "everyone"
                }
            )
            .apply()
        if (ferry == null && vis != FerryVisibility.OFF) {
            startFerry(_deviceName.value, _autoAcceptTrusted.value, vis)
            return
        }
        ferry?.setVisibility(vis)
        _visibility.value = vis
        syncServiceState()
    }

    fun shutdown() {
        ferry?.stop()
        ferry = null
        _visibility.value = FerryVisibility.OFF
        _peers.value = emptyList()
        _incomingOffers.value = emptyList()
        _pairingPrompt.value = null
        _transfers.update { list ->
            list.map { item ->
                if (item.status == TransferStatus.IN_PROGRESS) {
                    item.copy(status = TransferStatus.CANCELLED)
                } else {
                    item
                }
            }
        }
        _exitRequested.value = true
    }

    fun setReceivedFolder(uri: Uri?) {
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            runCatching { appContext.contentResolver.takePersistableUriPermission(uri, flags) }
        }
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .apply {
                if (uri != null) putString(KEY_RECEIVED_FOLDER_URI, uri.toString())
                else remove(KEY_RECEIVED_FOLDER_URI)
            }
            .apply()
        _receivedFolderUri.value = uri
        _receivedFolderLabel.value = resolveFolderLabel(uri)
    }

    private fun resolveFolderLabel(uri: Uri?): String {
        if (uri == null) return "Downloads/Ferry"
        return runCatching {
            val docUri = DocumentsContract.buildDocumentUriUsingTree(
                uri,
                DocumentsContract.getTreeDocumentId(uri)
            )
            appContext.contentResolver.query(
                docUri,
                arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                null,
                null,
                null
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    if (idx >= 0) cursor.getString(idx)?.takeIf { it.isNotBlank() } else null
                } else null
            }
        }.getOrNull()
            ?: uri.lastPathSegment?.substringAfterLast(':')?.takeIf { it.isNotBlank() }
            ?: "Custom folder"
    }

    fun updateSettings(name: String, autoAccept: Boolean) {
        val cleanName = name.trim().ifEmpty { Build.MODEL ?: "Android" }
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_DEVICE_NAME, cleanName)
            .putBoolean(KEY_AUTO_ACCEPT, autoAccept)
            .apply()
        _deviceName.value = cleanName
        _autoAcceptTrusted.value = autoAccept
        startFerry(cleanName, autoAccept, _visibility.value)
    }

    fun refresh() {
        ferry?.let {
            reportNetworkLink(it)
            it.refresh()
        }
    }

    fun setPendingShareUris(uris: List<Uri>) {
        _pendingShareUris.value = uris
    }

    fun clearPendingShareUris() {
        _pendingShareUris.value = emptyList()
    }

    fun dismissBanner() {
        _bannerMessage.value = null
    }

    fun clearTransferHistory() {
        _transfers.update { list -> list.filter { it.status == TransferStatus.IN_PROGRESS } }
    }

    fun sendUrisToPeer(peer: FerryPeer, uris: List<Uri>) {
        sendUrisInternal(peerId = peer.id, address = null, peerName = peer.name, uris = uris)
    }

    fun sendUrisToAddress(address: String, uris: List<Uri>) {
        sendUrisInternal(peerId = null, address = address.trim(), peerName = address.trim(), uris = uris)
    }

    private fun sendUrisInternal(peerId: String?, address: String?, peerName: String, uris: List<Uri>) {
        if (uris.isEmpty()) return
        val instance = ferry ?: return
        scope.launch {
            val batchDir = File(appContext.cacheDir, "staging/${UUID.randomUUID()}").apply { mkdirs() }
            try {
                val stagedFiles = stageUris(uris, batchDir)
                if (stagedFiles.isEmpty()) {
                    batchDir.deleteRecursively()
                    _bannerMessage.value = "Could not read selected files"
                    return@launch
                }
                val paths = stagedFiles.map { it.absolutePath }
                val names = stagedFiles.map { it.name }
                val totalBytes = stagedFiles.sumOf { it.length() }

                val transferId = if (peerId != null) {
                    instance.send(peerId, paths).toLong()
                } else {
                    instance.sendToAddress(address!!, paths).toLong()
                }

                stagedBatches[transferId] = batchDir
                _transfers.update { list ->
                    listOf(
                        TransferItem(
                            id = transferId,
                            direction = TransferDirection.SEND,
                            peerName = peerName,
                            names = names,
                            doneBytes = 0L,
                            totalBytes = totalBytes,
                            status = TransferStatus.IN_PROGRESS,
                        )
                    ) + list
                }
                _pendingShareUris.value = emptyList()
                syncServiceState()
            } catch (e: Exception) {
                batchDir.deleteRecursively()
                _bannerMessage.value = "Send failed: ${e.message}"
            }
        }
    }

    private fun stageUris(uris: List<Uri>, batchDir: File): List<File> {
        val resolver = appContext.contentResolver
        val result = mutableListOf<File>()
        val usedNames = mutableSetOf<String>()

        for ((index, uri) in uris.withIndex()) {
            var displayName: String? = null
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) displayName = cursor.getString(idx)
                }
            }
            val rawName = displayName?.takeIf { it.isNotBlank() }
                ?: uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() }
                ?: "file_${index + 1}"
            val safeName = rawName.replace('/', '_').replace('\\', '_')
            val uniqueName = deduplicateName(safeName, usedNames)
            usedNames.add(uniqueName)

            val dest = File(batchDir, uniqueName)
            val copied = resolver.openInputStream(uri)?.use { input ->
                dest.outputStream().use { output ->
                    input.copyTo(output, bufferSize = 64 * 1024)
                }
                true
            } ?: false
            if (copied) result.add(dest)
        }
        return result
    }

    private fun deduplicateName(name: String, used: Set<String>): String {
        if (name !in used) return name
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        val ext = if (dot > 0) name.substring(dot) else ""
        var n = 2
        while ("$stem ($n)$ext" in used) n++
        return "$stem ($n)$ext"
    }

    fun acceptOffer(offer: FerryOffer) {
        val instance = ferry ?: return
        _incomingOffers.update { list -> list.filterNot { it.id == offer.id } }
        val inboxDir = File(appContext.filesDir, "inbox").apply { mkdirs() }
        _transfers.update { list ->
            listOf(
                TransferItem(
                    id = offer.transfer.toLong(),
                    direction = TransferDirection.RECEIVE,
                    peerName = offer.fromName,
                    names = offer.names,
                    doneBytes = 0L,
                    totalBytes = offer.totalBytes.toLong(),
                    status = TransferStatus.IN_PROGRESS,
                )
            ) + list
        }
        instance.accept(offer.id, inboxDir.absolutePath)
        syncServiceState()
    }

    fun rejectOffer(offer: FerryOffer) {
        _incomingOffers.update { list -> list.filterNot { it.id == offer.id } }
        ferry?.reject(offer.id)
    }

    fun cancelTransfer(transferId: Long) {
        ferry?.cancel(transferId.toULong())
    }

    fun pairPeer(peer: FerryPeer) {
        scope.launch {
            try {
                ferry?.pair(peer.id)
            } catch (e: Exception) {
                _bannerMessage.value = "Pairing failed: ${e.message}"
            }
        }
    }

    fun confirmPairing(ok: Boolean) {
        val prompt = _pairingPrompt.value ?: return
        _pairingPrompt.value = null
        ferry?.confirmPairing(prompt.peerId, ok)
    }

    fun forgetPeer(peerId: String) {
        scope.launch {
            try {
                ferry?.forget(peerId)
                ferry?.let { refreshTrustedPeers(it) }
            } catch (e: Exception) {
                _bannerMessage.value = "Could not forget device: ${e.message}"
            }
        }
    }

    fun measureSpeed(peer: FerryPeer) {
        val instance = ferry ?: return
        _speedTestingPeers.update { it + peer.id }
        scope.launch {
            try {
                instance.measureSpeed(peer.id)
            } catch (e: Exception) {
                _speedTestingPeers.update { it - peer.id }
                _bannerMessage.value = "Speed test failed: ${e.message}"
            }
        }
    }

    // --- FerryListener callbacks (called from Rust threads) ---

    private fun refreshTrustedPeers(instance: Ferry) {
        val prefs = appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val liveOs = _peers.value.associate { it.id to it.os }
        _trustedPeers.value = instance.trusted().map { peer ->
            val os = peer.os.takeIf { it.isNotBlank() }
                ?: liveOs[peer.id]?.takeIf { it.isNotBlank() }
                ?: prefs.getString("$KEY_PEER_OS_PREFIX${peer.id}", null).orEmpty()
            if (os.isNotBlank() && os != peer.os) peer.copy(os = os) else peer
        }
    }

    override fun peersChanged(peers: List<FerryPeer>) {
        val editor = appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
        var changed = false
        for (peer in peers) {
            if (peer.os.isNotBlank()) {
                editor.putString("$KEY_PEER_OS_PREFIX${peer.id}", peer.os)
                changed = true
            }
        }
        if (changed) editor.apply()
        _peers.value = peers
        ferry?.let { refreshTrustedPeers(it) }
    }

    override fun offer(offer: FerryOffer) {
        _incomingOffers.update { list ->
            if (list.any { it.id == offer.id }) list else list + offer
        }
    }

    override fun receiving(offer: FerryOffer) {
        _transfers.update { list ->
            if (list.any { it.id == offer.transfer.toLong() }) {
                list
            } else {
                listOf(
                    TransferItem(
                        id = offer.transfer.toLong(),
                        direction = TransferDirection.RECEIVE,
                        peerName = offer.fromName,
                        names = offer.names,
                        doneBytes = 0L,
                        totalBytes = offer.totalBytes.toLong(),
                        status = TransferStatus.IN_PROGRESS,
                    )
                ) + list
            }
        }
        syncServiceState()
    }

    override fun progress(transfer: ULong, done: ULong, total: ULong) {
        val id = transfer.toLong()
        _transfers.update { list ->
            list.map { item ->
                if (item.id == id) {
                    item.copy(doneBytes = done.toLong(), totalBytes = total.toLong())
                } else {
                    item
                }
            }
        }
    }

    override fun finished(transfer: ULong, result: FerryResult) {
        val id = transfer.toLong()
        stagedBatches.remove(id)?.deleteRecursively()

        val savedUris = if (result.ok && result.paths.isNotEmpty()) {
            exportReceivedFiles(result.paths)
        } else {
            emptyList()
        }

        val finalStatus = when {
            result.ok -> TransferStatus.COMPLETED
            result.cancelled -> TransferStatus.CANCELLED
            else -> TransferStatus.FAILED
        }

        _transfers.update { list ->
            list.map { item ->
                if (item.id == id) {
                    item.copy(
                        doneBytes = if (result.ok) item.totalBytes else item.doneBytes,
                        status = finalStatus,
                        error = result.error,
                        savedUris = savedUris,
                        localPaths = result.paths,
                    )
                } else {
                    item
                }
            }
        }
        syncServiceState()
    }

    override fun pairingCode(peer: String, code: String) {
        val peerName = _peers.value.firstOrNull { it.id == peer }?.name ?: peer
        _pairingPrompt.value = PairingPrompt(peerId = peer, peerName = peerName, code = code)
    }

    override fun paired(peer: String, ok: Boolean) {
        _pairingPrompt.update { current -> if (current?.peerId == peer) null else current }
        ferry?.let { refreshTrustedPeers(it) }
        val peerName = _peers.value.firstOrNull { it.id == peer }?.name ?: peer
        _bannerMessage.value = if (ok) "Paired with $peerName" else "Pairing with $peerName was cancelled"
    }

    override fun visibilityChanged(visibility: FerryVisibility) {
        _visibility.value = visibility
        syncServiceState()
    }

    override fun status(status: FerryStatus) {
        _netStatus.value = status
    }

    override fun speedMeasured(peer: String, result: FerrySpeed) {
        _speedTestingPeers.update { it - peer }
        _speedResults.update { it + (peer to result) }
        if (!result.ok && !result.error.isNullOrBlank()) {
            _bannerMessage.value = "Speed test failed: ${result.error}"
        }
    }

    private fun exportReceivedFiles(paths: List<String>): List<Uri> {
        val customTree = _receivedFolderUri.value
        if (customTree != null) {
            val exported = exportToTreeUri(paths, customTree)
            if (exported.isNotEmpty()) return exported
            _bannerMessage.value = "Could not write to selected folder; saved to Downloads/Ferry instead"
        }
        return exportToDownloads(paths)
    }

    private fun exportToTreeUri(paths: List<String>, treeUri: Uri): List<Uri> {
        val rootDocUri = runCatching {
            DocumentsContract.buildDocumentUriUsingTree(
                treeUri,
                DocumentsContract.getTreeDocumentId(treeUri)
            )
        }.getOrNull() ?: return emptyList()

        val uris = mutableListOf<Uri>()
        for (path in paths) {
            val file = File(path)
            if (!file.exists()) continue
            if (file.isDirectory) {
                exportDirectoryToTreeUri(file, treeUri, rootDocUri, uris)
            } else {
                exportSingleFileToTreeUri(file, rootDocUri, uris)
            }
        }
        return uris
    }

    private fun exportDirectoryToTreeUri(
        dir: File,
        treeUri: Uri,
        parentDocUri: Uri,
        uris: MutableList<Uri>,
    ) {
        val subDirUri = runCatching {
            DocumentsContract.createDocument(
                appContext.contentResolver,
                parentDocUri,
                DocumentsContract.Document.MIME_TYPE_DIR,
                dir.name
            )
        }.getOrNull() ?: return

        val children = dir.listFiles() ?: return
        for (child in children) {
            if (child.isDirectory) {
                exportDirectoryToTreeUri(child, treeUri, subDirUri, uris)
            } else {
                exportSingleFileToTreeUri(child, subDirUri, uris)
            }
        }
        dir.deleteRecursively()
    }

    private fun exportSingleFileToTreeUri(
        file: File,
        parentDocUri: Uri,
        uris: MutableList<Uri>,
    ) {
        val ext = file.extension.lowercase()
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        val resolver = appContext.contentResolver
        val destUri = runCatching {
            DocumentsContract.createDocument(resolver, parentDocUri, mime, file.name)
        }.getOrNull() ?: return

        try {
            resolver.openOutputStream(destUri)?.use { out ->
                file.inputStream().use { input -> input.copyTo(out, bufferSize = 64 * 1024) }
            }
            uris.add(destUri)
            file.delete()
        } catch (_: Exception) {
            runCatching { DocumentsContract.deleteDocument(resolver, destUri) }
        }
    }

    private fun exportToDownloads(paths: List<String>): List<Uri> {
        val uris = mutableListOf<Uri>()
        for (path in paths) {
            val file = File(path)
            if (!file.exists()) continue
            if (file.isDirectory) {
                exportDirectoryToDownloads(file, file.name, uris)
            } else {
                exportSingleFileToDownloads(file, "Ferry", uris)
            }
        }
        return uris
    }

    private fun exportDirectoryToDownloads(dir: File, relativeFolder: String, uris: MutableList<Uri>) {
        val children = dir.listFiles() ?: return
        for (child in children) {
            if (child.isDirectory) {
                exportDirectoryToDownloads(child, "$relativeFolder/${child.name}", uris)
            } else {
                exportSingleFileToDownloads(child, "Ferry/$relativeFolder", uris)
            }
        }
        dir.deleteRecursively()
    }

    private fun exportSingleFileToDownloads(file: File, subPath: String, uris: MutableList<Uri>) {
        val ext = file.extension.lowercase()
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, file.name)
                put(MediaStore.Downloads.MIME_TYPE, mime)
                put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$subPath")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val resolver = appContext.contentResolver
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return
            try {
                resolver.openOutputStream(uri)?.use { out ->
                    file.inputStream().use { input -> input.copyTo(out, bufferSize = 64 * 1024) }
                }
                values.clear()
                values.put(MediaStore.Downloads.IS_PENDING, 0)
                resolver.update(uri, values, null, null)
                uris.add(uri)
                file.delete()
            } catch (_: Exception) {
                resolver.delete(uri, null, null)
            }
        } else {
            @Suppress("DEPRECATION")
            val publicDir = File(
                Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
                subPath
            )
            val targetDir = if (publicDir.exists() || publicDir.mkdirs()) {
                publicDir
            } else {
                File(appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), subPath).apply { mkdirs() }
            }
            val target = File(targetDir, file.name)
            try {
                file.copyTo(target, overwrite = true)
                file.delete()
                uris.add(Uri.fromFile(target))
            } catch (_: Exception) {
                val fallbackDir = File(appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), subPath).apply { mkdirs() }
                val fallback = File(fallbackDir, file.name)
                file.copyTo(fallback, overwrite = true)
                file.delete()
                uris.add(Uri.fromFile(fallback))
            }
        }
    }
}
