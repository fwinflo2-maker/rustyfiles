# Velopack 1.2.161 bins, vendored with one change

These are the `velopack_bins` and `velopack_l18n` crates from Velopack 1.2.161
(https://github.com/velopack/velopack, `src/bins` and `src/l18n`, MIT), vendored the same way
`vendor/velopack` is: so that `Setup.exe` and `Update.exe` are built from this tree instead of
shipping Velopack's own prebuilt binaries. The release workflow builds them and points `vpk pack`
at the built `setup.exe` (see `scripts/vpk-setup-stub.ps1`); everything else about packing is
unchanged. `Cargo.toml` of each crate loses its `[workspace]` inheritance and pins upstream's
versions directly.

The one change, in `src/commands/install.rs` (`install_impl`) and
`../velopack-l18n/src/dialogs.rs` (`show_install_hook_warning`), issue 2383:

When the install hook (`rustyfiles.exe --veloapp-install <version>`) failed to start or timed out,
Setup showed its "install hook" warning dialog *before* closing the splash, and the dialog waited
out the dialogs' 300 s timeout. The dialog window therefore sat behind the topmost splash, the
install thread blocked in its wait, nothing was logged, and the fresh install looked hung forever
(fixed files and shortcuts already on disk, no uninstall entry, app never launched).

Now the hook result is remembered, the splash is closed and the install finishes (including
writing the uninstall entry), and only then is the warning shown — with its own 30 s timeout
instead of the dialogs' 300 s. In silent mode nothing changes (no dialog at all).

To move to a newer Velopack: copy the new `src/bins` and `src/l18n` here and make the same change
again, or drop this folder and the two `[patch.crates-io]` lines if upstream fixes it.
