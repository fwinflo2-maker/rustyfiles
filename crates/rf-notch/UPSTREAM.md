# Where this comes from

`src`, `res` and `package` are from [PixelPerch](https://github.com/Rover1218/PixelPerch) 1.2.9, commit
`a4e3c562fc64e84ddf44fce006880c5f645f807d`, by Rover1218, under the MIT licence (`LICENSE`).

Changed for rustyfiles (search for `EMBEDDED`, `without_dock` and `shown_pages`):

- `main.rs` became `lib.rs`: a library that `rustyfiles.exe --notch` runs.
- Switched off: PixelPerch's dock, setup, updates and start with Windows.
- Its files are in rustyfiles' settings folder, under `notch`.
- Notifications are read without PixelPerch's package.
- Window classes have names of their own.
- With Windows' transparency effects off the glass is denser (`GLASS_NO_BLUR_ALPHA`).
- The island lies on rustyfiles' HyperGlass (`render/hyper.rs`), without the concave shoulders.
