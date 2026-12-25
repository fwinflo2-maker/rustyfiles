# Send files with Ferry from the command line

Use `ferry` on macOS or `ferry.exe` on Windows. The commands and exit codes are the same. The recipient only needs the rustyfiles app with Ferry enabled.

## Set up

1. On both computers, enable Ferry in rustyfiles under **Settings › Ferry**. Pair the devices and confirm the same code on both screens. Keep the receiving app running and visible to paired devices.
2. Place the executable on your PATH, or run it by its full path. To build it from the repository root, run `cargo build --locked --release -p rf-nearby --bin ferry`. The output is in `target/release`.
3. Run `ferry devices`. Use the saved name or the complete ID. For unattended scripts, use the ID. If the receiver asks before accepting files, someone must still accept the offer.

The sender reads the identity and paired devices saved by rustyfiles. It works alongside the app or while it is closed. It does not advertise a second device, accept incoming transfers, change pairings or write the profile. Pair each computer separately. Never copy a profile between computers.

## Examples

In a macOS shell, send a file and a folder in one transfer. Replace the example device name with one from your list.

```sh
ferry devices
ferry send "Office PC" "./build.zip" "./release notes"
```

In Windows PowerShell, from the folder containing the executable, send a file to a paired Mac.

```powershell
.\ferry.exe devices --json | ConvertFrom-Json
.\ferry.exe send "Studio Mac" --json ".\build.zip"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

## Scripting

- `ferry devices [--wait SECONDS] [--json]` lists all paired devices. Text columns are ID, status and saved name. JSON is an array of objects with `id`, `name`, `online` and `os`. The OS is advertised by the device and is null when offline. An empty list means no devices are paired. Offline means discovery did not see the device during the wait.
- `ferry send DEVICE [--wait SECONDS | --address IPv4:PORT] [--json] [--] PATH...` sends one or more files or folders. Use `--` before names starting with a dash. IDs match exactly. Saved names are case-insensitive and must be unique. A network announcement alone cannot authorize a recipient.
- Discovery waits up to 3 seconds for a list or 10 seconds for a send. Set `--wait` to 1–300 seconds to change that deadline. It does not limit transfer time. If multicast is unavailable, `--address` takes the receiver's current IPv4 address and Ferry port. The paired ID and certificate must still match.
- A successful send waits for the receiver to confirm delivery. With `--json`, standard output contains an object with `ok` set to true, `id` and `name`. Failures write a JSON object with `ok` set to false and an `error` message to standard error. Progress is shown only on an interactive terminal in text mode.
- Exit codes are `0` for success, `1` for a profile, discovery or transfer failure, and `2` for invalid arguments. A dropped connection can leave delivery unconfirmed. Check the destination before retrying.

## Profiles

| Platform | Default Ferry profile |
| --- | --- |
| macOS | `~/Library/Application Support/rustyfiles/nearby` |
| Windows | `%APPDATA%\rustyfiles\ferry` |
| Windows portable | `data\ferry` under the portable root when `ferry.exe` is in `current\` beside the app and the root contains `.portable` |

For a custom profile, set `RUSTYFILES_CONFIG_DIR` to the rustyfiles configuration directory containing `nearby` or `ferry`. This takes priority over automatic detection. For portable installs a separate CLI outside the installation can point at the portable `data` directory this way. Set `FERRY_NAME` to customize the sender label shown to the recipient. The label does not affect pairing.
