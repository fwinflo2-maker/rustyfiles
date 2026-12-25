# Windows VPN in the Dock

The Dock uses existing Windows VPN profiles. Create or edit one in Windows Settings → Network & internet → VPN. The VPN panel has a link to this page even when there are no profiles.

* In Settings → Dock and shell → Dock: right island → Status icons, enable VPN to put a shield on the primary Dock. Drag it like the other status icons. Hover for the active names. The shield shows a lock when connected and dots during a change.
* Under Shown in the control centre, the VPN tile has its own visibility switch. With exactly one available profile, press the round shield to connect or disconnect. With zero or several profiles it opens the list. Press the label or the tray shield to open the list without changing a connection.
* Choose Connect or Disconnect on the desired row. A check marks a live connection. All-user entries are labeled separately. The Dock tries to connect silently. If sign-in is required, choose **Sign in via VPN settings**, then select **Connect** for that profile in Windows. With a single profile, pressing the shield again also opens VPN settings when sign-in is required.

## Build and try a local copy

From the repository root on Windows with the Rust MSVC toolchain and the [project prerequisites](../CONTRIBUTING.md), run the following in PowerShell.

```powershell
cargo build --locked --release -p rf-app -p rf-dialog -p rf-shellguard
$env:RUSTYFILES_CONFIG_DIR = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $env:RUSTYFILES_CONFIG_DIR
$env:RUSTYFILES_MULTI_INSTANCE = '1'
.\target\release\rustyfiles.exe --settings=dock
```

Keep `rustyfiles-shellguard.exe` beside `rustyfiles.exe`. Without it, the Dock leaves the Windows taskbar visible.

Use a Windows session without another rustyfiles Dock. The Dock has its own single-instance lock. Enable the Dock in the test copy, open the right island page under Dock and shell, and turn the Dock off when finished. No VPN driver, separate installation, or shell registration is needed. The copy isolates rustyfiles settings. VPN actions still change real Windows connections.

## Implementation and checks

The network indicator alone cannot identify a Windows VPN profile ([#2097](https://github.com/gelenmedya/rustyfiles/issues/2097)). A single background RAS service enumerates VPN entries from both phonebooks and matches active connections by phonebook and entry name. The Dock calls RasDialW with a Windows-managed saved password handle, an EAP identity, or the profile’s configured Windows sign-in or machine certificate. It never requests the password itself. If Windows needs interaction, the Dock offers the Windows VPN settings page. Changes from other apps appear when RAS reports the connection or disconnection. External sign-in progress may be unavailable. A periodic refresh covers phonebook edits and missed events. Third-party tunnels without RAS profiles do not appear.

Run `cargo test --locked -p rf-app -p rf-win -p rf-core` with isolated settings. To check a live build, try an empty list, one profile, then multiple personal and shared profiles. Verify that only the chosen profile changes, including after a failed sign-in. Connect in Windows Settings and restart the Dock. Check both surfaces, hide each independently, and verify persistence after restart. Check scrolling, focus, dismissal and positioning with both themes and monitors at different scales.
