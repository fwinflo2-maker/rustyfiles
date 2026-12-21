# Extraction limits in this fork

The shared rf-archive extraction path defaults to 32 GiB (34,359,738,368 bytes)
of uncompressed file contents per extraction. A smaller caller limit, such as a
preview limit, still applies. This is separate from the compressed archive size.

For a trusted large archive, close all running instances including background
ones. Start the application from a PowerShell session with a higher limit.
For example, to allow up to 64 GiB for each extraction in that process, run
these commands from the directory containing the executable.

```powershell
$env:RUSTYFILES_EXTRACT_MAX_BYTES = '68719476736'
try { .\rustyfiles.exe } finally { Remove-Item Env:RUSTYFILES_EXTRACT_MAX_BYTES }
```

The setting accepts a decimal byte count. Invalid values use the default.
Zero allows only empty content. The new process retains the override until exit.
Use a fresh destination when retrying because already completed files can remain.

This is not a reservation of disk space or a cap on RAM, metadata, temporary
storage, file count or concurrent jobs. Check free space first. External tools
have their own policies.

Run the archive tests with the override unset using
`cargo test --locked -p rf-archive`.
