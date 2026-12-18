package com.rustyfiles.ferry

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDownward
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DesktopWindows
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.LaptopMac
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.VerifiedUser
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Snackbar
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import uniffi.rf_android.FerryOffer
import uniffi.rf_android.FerryPeer
import uniffi.rf_android.FerrySpeed
import uniffi.rf_android.FerryStatus
import uniffi.rf_android.FerryVisibility

class MainActivity : ComponentActivity() {

    private val notifPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { _ -> }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        requestPermissionsIfNeeded()
        handleShareIntent(intent)

        lifecycleScope.launch {
            FerryController.exitRequested.collect { shouldExit ->
                if (shouldExit) {
                    finishAndRemoveTask()
                }
            }
        }

        setContent {
            val darkTheme = isSystemInDarkTheme()
            MaterialTheme(
                colorScheme = if (darkTheme) darkColorScheme() else lightColorScheme()
            ) {
                FerryAppScreen()
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    private fun requestPermissionsIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        } else if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.WRITE_EXTERNAL_STORAGE
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notifPermissionLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            }
        }
    }

    private fun handleShareIntent(intent: Intent?) {
        if (intent == null) return
        when (intent.action) {
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                if (uri != null) {
                    FerryController.setPendingShareUris(listOf(uri))
                }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                @Suppress("DEPRECATION")
                val uris = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                if (!uris.isNullOrEmpty()) {
                    FerryController.setPendingShareUris(uris)
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FerryAppScreen() {
    val context = LocalContext.current
    val deviceName by FerryController.deviceName.collectAsState()
    val deviceId by FerryController.deviceId.collectAsState()
    val fingerprint by FerryController.fingerprint.collectAsState()
    val autoAcceptTrusted by FerryController.autoAcceptTrusted.collectAsState()
    val receivedFolderUri by FerryController.receivedFolderUri.collectAsState()
    val receivedFolderLabel by FerryController.receivedFolderLabel.collectAsState()
    val visibility by FerryController.visibility.collectAsState()
    val netStatus by FerryController.netStatus.collectAsState()
    val peers by FerryController.peers.collectAsState()
    val trustedPeers by FerryController.trustedPeers.collectAsState()
    val incomingOffers by FerryController.incomingOffers.collectAsState()
    val pairingPrompt by FerryController.pairingPrompt.collectAsState()
    val transfers by FerryController.transfers.collectAsState()
    val speedResults by FerryController.speedResults.collectAsState()
    val speedTestingPeers by FerryController.speedTestingPeers.collectAsState()
    val pendingShareUris by FerryController.pendingShareUris.collectAsState()
    val bannerMessage by FerryController.bannerMessage.collectAsState()

    var targetPeerForPicker by remember { mutableStateOf<FerryPeer?>(null) }
    var targetAddressForPicker by remember { mutableStateOf<String?>(null) }
    var showSettings by remember { mutableStateOf(false) }
    var showSendToIp by remember { mutableStateOf(false) }

    val filePickerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val data = result.data
        val uris = buildList {
            data?.clipData?.let { clip ->
                for (i in 0 until clip.itemCount) {
                    clip.getItemAt(i).uri?.let { add(it) }
                }
            } ?: data?.data?.let { add(it) }
        }
        if (uris.isNotEmpty()) {
            targetPeerForPicker?.let { peer ->
                FerryController.sendUrisToPeer(peer, uris)
            } ?: targetAddressForPicker?.let { addr ->
                FerryController.sendUrisToAddress(addr, uris)
            }
        }
        targetPeerForPicker = null
        targetAddressForPicker = null
    }

    val launchFilePicker = {
        val pickIntent = Intent(Intent.ACTION_GET_CONTENT).apply {
            type = "*/*"
            addCategory(Intent.CATEGORY_OPENABLE)
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        }
        filePickerLauncher.launch(Intent.createChooser(pickIntent, "Choose files"))
    }

    val folderPickerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        if (uri != null) {
            FerryController.setReceivedFolder(uri)
        }
    }

    LaunchedEffect(bannerMessage) {
        if (bannerMessage != null) {
            delay(4000)
            FerryController.dismissBanner()
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text("Ferry", fontWeight = FontWeight.SemiBold)
                        Text(
                            text = if (deviceId.isNotEmpty()) "$deviceName • $deviceId" else deviceName,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                },
                actions = {
                    IconButton(onClick = { FerryController.refresh() }) {
                        Icon(Icons.Default.Refresh, contentDescription = "Refresh devices")
                    }
                    IconButton(onClick = { showSettings = true }) {
                        Icon(Icons.Default.Settings, contentDescription = "Settings")
                    }
                }
            )
        },
        snackbarHost = {
            bannerMessage?.let { msg ->
                Snackbar(
                    modifier = Modifier.padding(16.dp),
                    action = {
                        TextButton(onClick = { FerryController.dismissBanner() }) {
                            Text("OK")
                        }
                    }
                ) {
                    Text(msg)
                }
            }
        }
    ) { innerPadding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            item {
                VisibilityCard(
                    visibility = visibility,
                    netStatus = netStatus,
                    onSelect = { FerryController.setVisibility(it) }
                )
            }

            if (pendingShareUris.isNotEmpty()) {
                item {
                    Card(
                        colors = CardDefaults.cardColors(
                            containerColor = MaterialTheme.colorScheme.primaryContainer
                        )
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "Ready to send ${pendingShareUris.size} item(s)",
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    text = "Tap Send on a device below to start.",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                            IconButton(onClick = { FerryController.clearPendingShareUris() }) {
                                Icon(Icons.Default.Close, contentDescription = "Clear")
                            }
                        }
                    }
                }
            }

            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Nearby Devices (${peers.size})",
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                    TextButton(onClick = { showSendToIp = true }) {
                        Icon(Icons.Default.Link, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Send to IP")
                    }
                }
            }

            if (peers.isEmpty()) {
                item {
                    Card(
                        colors = CardDefaults.cardColors(
                            containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f)
                        )
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = "No devices found on this Wi-Fi",
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = "Open RustyFiles on your Mac or PC on the same network, or use Send to IP.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            } else {
                items(peers, key = { it.id }) { peer ->
                    PeerCard(
                        peer = peer,
                        speedResult = speedResults[peer.id],
                        isTestingSpeed = peer.id in speedTestingPeers,
                        hasPendingShare = pendingShareUris.isNotEmpty(),
                        onSend = {
                            if (pendingShareUris.isNotEmpty()) {
                                FerryController.sendUrisToPeer(peer, pendingShareUris)
                            } else {
                                targetPeerForPicker = peer
                                targetAddressForPicker = null
                                launchFilePicker()
                            }
                        },
                        onPair = { FerryController.pairPeer(peer) },
                        onForget = { FerryController.forgetPeer(peer.id) },
                        onSpeedTest = { FerryController.measureSpeed(peer) },
                    )
                }
            }

            if (transfers.isNotEmpty()) {
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "Transfers",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (transfers.any { it.status != TransferStatus.IN_PROGRESS }) {
                            TextButton(onClick = { FerryController.clearTransferHistory() }) {
                                Text("Clear")
                            }
                        }
                    }
                }
                items(transfers, key = { it.id }) { transfer ->
                    TransferCard(
                        transfer = transfer,
                        receivedFolderLabel = receivedFolderLabel,
                        onCancel = { FerryController.cancelTransfer(transfer.id) },
                        onOpen = { uri ->
                            val intent = Intent(Intent.ACTION_VIEW).apply {
                                setDataAndType(uri, context.contentResolver.getType(uri) ?: "*/*")
                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            }
                            runCatching { context.startActivity(intent) }
                        }
                    )
                }
            }
        }
    }

    incomingOffers.firstOrNull()?.let { offer ->
        OfferDialog(
            offer = offer,
            onAccept = { FerryController.acceptOffer(offer) },
            onDecline = { FerryController.rejectOffer(offer) },
        )
    }

    pairingPrompt?.let { prompt ->
        PairingDialog(
            prompt = prompt,
            onConfirm = { FerryController.confirmPairing(true) },
            onCancel = { FerryController.confirmPairing(false) },
        )
    }

    if (showSendToIp) {
        SendToIpDialog(
            onDismiss = { showSendToIp = false },
            onConfirm = { addr ->
                showSendToIp = false
                if (pendingShareUris.isNotEmpty()) {
                    FerryController.sendUrisToAddress(addr, pendingShareUris)
                } else {
                    targetPeerForPicker = null
                    targetAddressForPicker = addr
                    launchFilePicker()
                }
            }
        )
    }

    if (showSettings) {
        SettingsDialog(
            currentName = deviceName,
            autoAcceptTrusted = autoAcceptTrusted,
            receivedFolderLabel = receivedFolderLabel,
            isCustomReceivedFolder = receivedFolderUri != null,
            deviceId = deviceId,
            fingerprint = fingerprint,
            trustedPeers = trustedPeers,
            onChooseReceivedFolder = { folderPickerLauncher.launch(receivedFolderUri) },
            onResetReceivedFolder = { FerryController.setReceivedFolder(null) },
            onForgetPeer = { FerryController.forgetPeer(it) },
            onSave = { newName, newAutoAccept ->
                FerryController.updateSettings(newName, newAutoAccept)
                showSettings = false
            },
            onDismiss = { showSettings = false },
        )
    }
}

@Composable
private fun VisibilityCard(
    visibility: FerryVisibility,
    netStatus: FerryStatus,
    onSelect: (FerryVisibility) -> Unit,
) {
    Card {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = "Receive Visibility",
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
            )
            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                val options = listOf(
                    FerryVisibility.OFF to "Off",
                    FerryVisibility.TRUSTED to "Trusted",
                    FerryVisibility.EVERYONE to "Everyone",
                )
                options.forEachIndexed { index, (vis, label) ->
                    SegmentedButton(
                        selected = visibility == vis,
                        onClick = { onSelect(vis) },
                        shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
                    ) {
                        Text(label, maxLines = 1)
                    }
                }
            }
            if (netStatus is FerryStatus.DiscoveryUnavailable) {
                Text(
                    text = "Discovery unavailable: ${netStatus.reason}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }
}

@Composable
private fun PeerCard(
    peer: FerryPeer,
    speedResult: FerrySpeed?,
    isTestingSpeed: Boolean,
    hasPendingShare: Boolean,
    onSend: () -> Unit,
    onPair: () -> Unit,
    onForget: () -> Unit,
    onSpeedTest: () -> Unit,
) {
    val context = LocalContext.current
    val osIcon = when (peer.os.lowercase()) {
        "windows" -> Icons.Default.DesktopWindows
        "macos" -> Icons.Default.LaptopMac
        "android" -> Icons.Default.PhoneAndroid
        else -> Icons.Default.Computer
    }

    Card {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = osIcon,
                    contentDescription = peer.os,
                    modifier = Modifier.size(32.dp),
                    tint = MaterialTheme.colorScheme.primary,
                )
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = peer.name,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (peer.trusted) {
                            Icon(
                                imageVector = Icons.Default.VerifiedUser,
                                contentDescription = "Trusted",
                                modifier = Modifier.size(16.dp),
                                tint = MaterialTheme.colorScheme.primary,
                            )
                        }
                    }
                    val subtitleParts = buildList {
                        if (peer.os.isNotBlank()) add(peer.os.replaceFirstChar { it.uppercase() })
                        if (peer.estimateBps > 0uL) {
                            add("~${Formatter.formatFileSize(context, peer.estimateBps.toLong())}/s")
                        }
                        if (peer.rttMs > 0u) add("${peer.rttMs} ms")
                    }
                    Text(
                        text = subtitleParts.joinToString(" • ").ifEmpty { peer.id },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            if (speedResult != null && speedResult.ok) {
                val up = Formatter.formatFileSize(context, speedResult.upBps.toLong())
                val down = Formatter.formatFileSize(context, speedResult.downBps.toLong())
                Text(
                    text = "Speed test: ↑ $up/s  ↓ $down/s  (${speedResult.rttMs} ms)",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = onSend,
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.AutoMirrored.Filled.Send, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(if (hasPendingShare) "Send Shared" else "Send Files")
                }

                if (peer.trusted) {
                    OutlinedButton(onClick = onForget) {
                        Text("Forget")
                    }
                } else {
                    FilledTonalButton(onClick = onPair) {
                        Text("Pair")
                    }
                }

                IconButton(
                    onClick = onSpeedTest,
                    enabled = !isTestingSpeed,
                ) {
                    if (isTestingSpeed) {
                        CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Default.Speed, contentDescription = "Measure speed")
                    }
                }
            }
        }
    }
}

@Composable
private fun TransferCard(
    transfer: TransferItem,
    receivedFolderLabel: String,
    onCancel: () -> Unit,
    onOpen: (Uri) -> Unit,
) {
    val context = LocalContext.current
    val dirIcon = if (transfer.direction == TransferDirection.SEND) {
        Icons.Default.ArrowUpward
    } else {
        Icons.Default.ArrowDownward
    }

    Card {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(dirIcon, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Column(modifier = Modifier.weight(1f)) {
                    val label = transfer.names.firstOrNull()?.let { first ->
                        if (transfer.names.size > 1) "$first +${transfer.names.size - 1} more" else first
                    } ?: "Transfer"
                    Text(label, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        text = "${if (transfer.direction == TransferDirection.SEND) "To" else "From"} ${transfer.peerName}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                when (transfer.status) {
                    TransferStatus.IN_PROGRESS -> {
                        IconButton(onClick = onCancel) {
                            Icon(Icons.Default.Close, contentDescription = "Cancel")
                        }
                    }
                    TransferStatus.COMPLETED -> {
                        Icon(Icons.Default.CheckCircle, contentDescription = "Done", tint = MaterialTheme.colorScheme.primary)
                    }
                    TransferStatus.CANCELLED, TransferStatus.FAILED -> {
                        Icon(Icons.Default.ErrorOutline, contentDescription = "Failed", tint = MaterialTheme.colorScheme.error)
                    }
                }
            }

            if (transfer.status == TransferStatus.IN_PROGRESS) {
                val fraction = if (transfer.totalBytes > 0) {
                    (transfer.doneBytes.toFloat() / transfer.totalBytes.toFloat()).coerceIn(0f, 1f)
                } else 0f
                LinearProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    text = "${Formatter.formatFileSize(context, transfer.doneBytes)} / ${Formatter.formatFileSize(context, transfer.totalBytes)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else if (transfer.status == TransferStatus.COMPLETED) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (transfer.direction == TransferDirection.RECEIVE) {
                            "Saved to $receivedFolderLabel (${Formatter.formatFileSize(context, transfer.totalBytes)})"
                        } else {
                            "Sent (${Formatter.formatFileSize(context, transfer.totalBytes)})"
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (transfer.direction == TransferDirection.RECEIVE && transfer.savedUris.isNotEmpty()) {
                        TextButton(onClick = { onOpen(transfer.savedUris.first()) }) {
                            Icon(Icons.Default.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Open")
                        }
                    }
                }
            } else if (!transfer.error.isNullOrBlank()) {
                Text(
                    text = transfer.error,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            } else if (transfer.status == TransferStatus.CANCELLED) {
                Text(
                    text = "Cancelled",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun OfferDialog(
    offer: FerryOffer,
    onAccept: () -> Unit,
    onDecline: () -> Unit,
) {
    val context = LocalContext.current
    val sizeText = Formatter.formatFileSize(context, offer.totalBytes.toLong())
    AlertDialog(
        onDismissRequest = onDecline,
        title = { Text("Incoming Files") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("${offer.fromName} (${offer.fromOs}) wants to send:")
                Text(
                    text = "${offer.fileCount} file(s) • $sizeText",
                    fontWeight = FontWeight.SemiBold,
                )
                val preview = offer.names.take(5).joinToString("\n") { "• $it" }
                if (preview.isNotEmpty()) {
                    Text(preview, style = MaterialTheme.typography.bodySmall)
                }
                if (offer.names.size > 5) {
                    Text(
                        text = "…and ${offer.names.size - 5} more",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            Button(onClick = onAccept) { Text("Accept") }
        },
        dismissButton = {
            TextButton(onClick = onDecline) { Text("Decline") }
        }
    )
}

@Composable
private fun PairingDialog(
    prompt: PairingPrompt,
    onConfirm: () -> Unit,
    onCancel: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text("Pair with ${prompt.peerName}") },
        text = {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Confirm that this 6-digit code matches the other device:")
                Text(
                    text = prompt.code,
                    style = MaterialTheme.typography.displaySmall,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
        },
        confirmButton = {
            Button(onClick = onConfirm) { Text("Confirm Match") }
        },
        dismissButton = {
            TextButton(onClick = onCancel) { Text("Cancel") }
        }
    )
}

@Composable
private fun SendToIpDialog(
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var address by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Send to IP Address") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Enter the IP and port shown on the other device (e.g. 192.168.1.42:51234):")
                OutlinedTextField(
                    value = address,
                    onValueChange = { address = it },
                    label = { Text("IP:Port") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            Button(
                onClick = { onConfirm(address) },
                enabled = address.trim().contains(":"),
            ) {
                Text("Continue")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        }
    )
}

@Composable
private fun SettingsDialog(
    currentName: String,
    autoAcceptTrusted: Boolean,
    receivedFolderLabel: String,
    isCustomReceivedFolder: Boolean,
    deviceId: String,
    fingerprint: String,
    trustedPeers: List<FerryPeer>,
    onChooseReceivedFolder: () -> Unit,
    onResetReceivedFolder: () -> Unit,
    onForgetPeer: (String) -> Unit,
    onSave: (String, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    var name by remember(currentName) { mutableStateOf(currentName) }
    var autoAccept by remember(autoAcceptTrusted) { mutableStateOf(autoAcceptTrusted) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Ferry Settings") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Device Name") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Auto-accept from trusted devices", modifier = Modifier.weight(1f))
                    Switch(checked = autoAccept, onCheckedChange = { autoAccept = it })
                }
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Received files folder", style = MaterialTheme.typography.titleSmall)
                    Text(
                        text = if (isCustomReceivedFolder) receivedFolderLabel else "$receivedFolderLabel (Default)",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onChooseReceivedFolder) {
                            Text("Choose Folder")
                        }
                        if (isCustomReceivedFolder) {
                            TextButton(onClick = onResetReceivedFolder) {
                                Text("Reset")
                            }
                        }
                    }
                }
                if (trustedPeers.isNotEmpty()) {
                    Text("Trusted Devices", style = MaterialTheme.typography.titleSmall)
                    trustedPeers.forEach { peer ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            val osLabel = peer.os.takeIf { it.isNotBlank() }?.replaceFirstChar { it.uppercase() }
                            Text(
                                text = if (osLabel != null) "${peer.name} ($osLabel)" else peer.name,
                                modifier = Modifier.weight(1f),
                            )
                            IconButton(onClick = { onForgetPeer(peer.id) }) {
                                Icon(Icons.Default.Delete, contentDescription = "Forget")
                            }
                        }
                    }
                }
                if (deviceId.isNotEmpty()) {
                    Text(
                        text = "ID: $deviceId\nFingerprint: ${fingerprint.take(24)}…",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            Button(onClick = { onSave(name, autoAccept) }) { Text("Save") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        }
    )
}
