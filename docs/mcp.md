# Read the open windows with MCP

The optional `rustyfiles-mcp` program lets an MCP client ask the running Windows or macOS app which folders are open, which files are selected and which names are indexed. It cannot open files, read file contents or change anything.

## Set up

1. Build the [Windows or Mac app](../README.md#install) from the same checkout as the server. On Windows run `cargo build --release --locked -p rf-app --bin rustyfiles`. On macOS run `bash macos/build.sh release`.
2. From the repository root run `cargo build --release --locked -p rf-core --bin rustyfiles-mcp`. The output is `target/release/rustyfiles-mcp` on macOS and `target\release\rustyfiles-mcp.exe` on Windows.
3. Start the new app. In **Settings › Advanced**, turn on **Allow read-only MCP access**. This is off by default. The separate **Let scripts read the open folders** switch for `--state` can stay off.
4. Add a stdio server in your MCP client. Use the absolute path to the executable as the command, with no arguments. The client starts and stops the server. Keep the file manager running.

For a client using JSON configuration, replace the example path with the path from step 2.

```json
{
  "mcpServers": {
    "rustyfiles": {
      "command": "/absolute/path/to/target/release/rustyfiles-mcp"
    }
  }
}
```

On Windows use a path such as `"C:\\src\\rustyfiles\\target\\release\\rustyfiles-mcp.exe"`. For a TOML client such as Codex, use the same command under `[mcp_servers.rustyfiles]`.

## Try it

Select a file and ask your client “Which file is selected in rustyfiles?” Then change the selection and ask again. Each call reads fresh data. Turn the switch off to deny further reads, including from clients already running.

| Tool | Arguments | Result |
| --- | --- | --- |
| `list_tabs` | None | Windows, active tabs, view kinds and paths, including the second pane when present. Selections are omitted. |
| `get_current_folder` | Optional `window`, `tab`, `pane` | The view kind and path. Virtual views such as Settings can have a null path. |
| `get_selection` | Optional `window`, `tab`, `pane` | Paths selected in that pane. The app supplies at most 10,000 per pane. At this limit `possibly_truncated` is true. |
| `search_index` | Required `query`, optional `limit` (1–100, default 25) | Matching paths and a `truncated` flag. Supply part of a name, up to 256 characters without wildcards or control characters. |

Window and tab numbers are zero-based positions from `list_tabs`. They can change as windows or tabs move. Omitting them uses the active or only window and its active tab. If no window is active and several are open, pass a window number. For the other side of a split tab pass `{"pane":"other"}`. The default is `"active"`.

Search uses ready rustyfiles name indexes on Windows and Spotlight on the Mac. It never falls back to walking a disk. Results depend on indexing coverage and can be incomplete while an index is being built. On Windows enable name indexing and wait for at least one drive to be ready.

## Access and troubleshooting

While access is on, local programs running as your account can request this information. An assistant can pass file names and paths to its model provider. Only enable access for clients you trust. The permission stays on this computer when settings are exported or imported.

The client exchanges JSON-RPC messages over standard input and output. The server talks to the app through a separate local named pipe on Windows or a private Unix socket on macOS. No network listener is opened. Listing tools works with the app closed. If a call fails, check that the running app has the MCP switch, the switch is on and the client runs under the same account and session. The server rejects requests over 1 MiB and application replies over 16 MiB. Reduce very large selections before retrying.
