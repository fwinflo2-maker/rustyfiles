# RustyFiles Change Log

## Unreleased

### Desktop wallpaper transitions

- Added 15 wallpaper effects: Fade, Wipe, Disc, Stripes, Zoom, Honeycomb, Vortex, Pixel, Diamond, Golden Spiral, Melt, CRT, Push, Shutters, and Ripple.
- Added **Cycle** to play the effects in sequence and **Random** to select an effect without immediately repeating the last one. **Off** is the default.
- Added effect and duration controls to the Desktop settings page. The default duration is 1,500 ms. Transitions respect the application's animation preference.
- Integrated the settings, descriptions, and effect names with the application's localization system, including Turkish source strings and English translations.

### Rendering and desktop appearance

- Composited transitions from the outgoing and incoming wallpaper textures at their original display resolution. GPUI applies clipping, scaling, translation, and opacity to the textures throughout the animation.
- Drove transition progress through GPUI's window frame callbacks so updates follow the Windows rendering cadence. Mask effects use clipped texture regions, with identical runs merged across adjacent rows to reduce draw calls.
- Derived the desktop's rectangular selection fill and outline from the current monitor's wallpaper. The fill is translucent and the outline adjusts its lightness for visibility.

### Wallpaper loading and cache

- Rendered only the requested monitor's wallpaper while retaining virtual desktop geometry for Span and Tile placement.
- Limited animated wallpaper sources to the first decoded frame. Passed owned bitmap buffers directly to GPUI when possible.
- Read cached wallpaper pixels directly into the destination buffer and retained the existing RFWC format and checksum validation.
- Capped each wallpaper cache directory at 128 MiB, throttled timestamp updates to once per 15 minutes per entry, and assigned unique temporary filenames to concurrent writes.

### Build and compatibility

- Updated the dependency manifest and lockfile to reflect the packages in use. Scoped Chrono to the non-Windows archive implementation.
- Updated clipboard image export to use GPUI's current PNG identifier. Kept test-specific helpers in test builds and removed unused runtime state.
- Marked the dialog DLL's COM entry points as private in the MSVC import library while preserving runtime export lookup. Aligned the Windows delay-load list with the application's imports.
- Retained the existing Nearby TLS provider and its Windows ARM64 build compatibility.
