# Skins

Select a skin in Settings > Appearance > Theme and colours > Skin. The skin
defines how the controls are drawn. The Rustyfiles theme supplies the palette,
including the accent and selection colors, along with fonts and icons.
See [Theme folders](themes.md) for color overrides.

Choose **None** to restore the stock control shapes and drawing while keeping
the selected theme. Choose **None** in **Theme folder** as well to restore the
stock palette.

- **Bluecurve** has a hatched title bar, raised controls with 4-pixel corners,
  a light combo text area with one divider, tabs that join the toolbar and
  traditional scrollbar tracks on Home, folder lists and Settings.
- **Clearlooks** follows the Fedora 14 variation, with softly shaded buttons,
  an accent strip on the active tab, an accent-colored scrollbar thumb and
  striped progress fill.
- **Watercolor** uses control corners of 2 pixels and contrasting inset edges that reverse
  when pressed.
- **MurrinaCandy** follows the GTK 2 variant with soft 3-pixel corners, a flat
  highlight across the button face, a striped title bar, and glazed tabs. The
  separate **MurrinaCandy palette** supplies its light blue and apricot colors.
- **MurrinaCandido**, **MurrinaGilouche**, **MurrinaAquaIsh**, **MurrinaCappuccino** and
  **MurrineNOX** are more Murrine variants, from the same renderer. They differ in
  corner radius, highlight (flat or curved), edge contrast and gradient depth, which come
  from each `gtkrc`. They were chosen from memory of what was popular, not from download
  counts. Each has a matching palette in **Theme folder**. MurrineNOX's own colours are dark,
  so its light palette is ours. Where a `gtkrc` has no accent colour (MurrinaCandido), the accent is ours.
- **Windows XP Luna** has a blue title bar with a bright top, light buttons with a dark blue frame
  and an orange hover frame, an orange strip on the open tab, blue scrollbar thumbs and
  green progress blocks.
- **Aero** (Windows Vista) has glossy buttons with a hard step at the middle, a light glass-blue
  title bar and a glossy green progress fill. The glass blur is not drawn.
- **Solaris 9** is the CDE look: square, one flat face with a 1-pixel light and dark edge
  that swaps when pressed. Its title bar is the CDE magenta.
- **Windows 98 / Me** is square, with the 2-pixel raised and sunken bevels of Windows 98. Its
  title bar fades from navy to light blue, and it draws its own window buttons with Windows 98's
  1-bit glyphs (on Windows the skin's buttons replace the toolkit's ones). The sidebar and the
  content are white sunken wells. The preview pane is the folder "web view" of Windows 2000 and
  Me: a sky in the corner, the icon, the title, a rule of four colors and "See also" links. All of
  it is drawn by Rustyfiles, with no Microsoft artwork. **Windows Me** is its second palette.

Open **Preview appearance** on the same page to try the active skin and theme
together. The preview has live buttons, a checkbox, a switch, a text input,
a dropdown, a progress bar, tabs and a scrollable list. Changing the sample controls
does not save any settings.

## Watercolor

Watercolor has a thin framed title bar with a pixel pattern. The title bar
takes its hue and saturation from the theme accent. Pressing a raised button
reverses its bevel. Toolbar buttons show their frames on hover or keyboard
focus. The combo shares one outer frame with its arrow segment. The active top tab
joins the toolbar.

The **Watercolor palette** and **Watercolor Ergonomic palette** are available
in **Theme folder**. The first uses a brighter blue, while Ergonomic uses a
muted blue. Both keep warm neutral controls and light content panes in light
mode. Either palette can be used with any skin. Ergonomic is a Rustyfiles palette; the original
Watercolor style has only one color scheme.

## GTK skins

Bluecurve, Clearlooks, Watercolor, the Murrine variants, Windows XP Luna, Aero, Solaris 9 and Windows 98 / Me are built in. Earlier selections of
Greylooks and Greylooks GTK2 open as Bluecurve. Earlier Plastiq and MurrinaBlue
selections open as Clearlooks.

The optional **Clearlooks palette** uses the light Fedora colors from
Clearlooks-F14 and includes a dark variant.

Use **Open the skins folder** in Appearance and copy an additional GTK variant
there. For example, each variant below is its own selectable skin.

```text
skins/
  GreylooksGreen/
    gtk-3.0/gtk.css
    gtk-2.0/gtkrc
  MurrinaCandido/
    gtk-2.0/gtkrc
```

The [Greylooks](https://github.com/vbrand1984/greylooks) and
[Murrine](https://github.com/slackalaxy/murrine-themes) projects contain the original
folders. Select an individual variant such as GreylooksGreen or MurrinaCandido.

Rustyfiles reads Greylooks' relative button shades in `gtk-3.0/gtk.css`.
The GTK 2 reader recognizes Clearlooks and Murrine engine declarations and
reads Murrine's `roundness` and `glazestyle` settings. Rustyfiles draws the
controls with native renderers and the active Rustyfiles palette. GTK modules,
arbitrary CSS rules and imports, pixmaps and desktop decorations are outside
the importer.

## Reference projects

Run these commands from the directory that contains your RustyFiles checkout.
The reference projects can sit beside the checkout.

```powershell
git clone https://github.com/vbrand1984/greylooks.git
git clone https://github.com/gnome-themes/clearlooks-f14.git
git clone https://github.com/slackalaxy/murrine-themes.git
git clone https://github.com/B00merang-Project/Windows-XP.git
git clone https://github.com/B00merang-Project/Windows-Vista.git
git clone https://github.com/B00merang-Project/Solaris-9.git
```

| Reference | Revision used | What to inspect |
| --- | --- | --- |
| [Greylooks](https://github.com/vbrand1984/greylooks) | `b6e1c10` | Variant directories, especially `GreylooksGreen/gtk-3.0/gtk.css` for relative button shades. Bluecurve's visual reference also included the original Red Hat screenshots. |
| [Clearlooks-F14](https://github.com/gnome-themes/clearlooks-f14) ([original fork](https://github.com/codespunk/clearlooks-f14)) | `b38a239` | `gtk-3.0/gtk.css`, `gtk-3.0/gtk-widgets.css`, and the widget-factory screenshots in `doc/`. |
| [Murrine themes](https://github.com/slackalaxy/murrine-themes) | `a8065a5` | `MurrinaCandy/gtk-2.0/gtkrc` for the first native Murrine skin. Each other variant has its own `gtk-2.0/gtkrc`. |
| [Windows XP](https://github.com/B00merang-Project/Windows-XP) (B00merang Project) | `7637830` | Seven variant directories (Luna, Royale, Royale Dark, Metallic, Homestead, Embedded, Zune). Each has `gtk-2.0`, `gtk-3.0`, `gtk-4.0`, `metacity-1` and `xfwm4`. Start with `Windows XP Luna`. Implemented as a native skin (Luna only for XP). |
| [Windows Vista](https://github.com/B00merang-Project/Windows-Vista) (B00merang Project) | `719b12b` | One theme at the top level. `gtk-2.0` has its pixmaps split by widget (`Buttons`, `Tabs`, `Scrollbars`, `ProgressBar`, ...) and `gtk-3.0/gtk-widgets.css`. Implemented as a native skin (Luna only for XP). |
| [Solaris 9](https://github.com/B00merang-Project/Solaris-9) (B00merang Project) | `2bae570` | `gtk-2.0/gtkrc` with `cdecolors.rc` for the CDE palette, and the large `gtk-3.0/gtk.css`. Implemented as a native skin (Luna only for XP). |

Watercolor's reference is a download from the [Internet Archive](https://archive.org/details/WindowsXPWatercolorTheme).
Inspect `Watercolor.Theme` for colors and `Pro/pro.msstyles` for the caption,
button and toolbar artwork.

The next Murrine batch uses the `gtk-2.0/gtkrc` files for MurrinaBleu,
MurrezaSilver, MurrinaAzul, MurrinaBlu, MurrinaCappuccino, MurrinaCrystal,
MurrinaDarkHuman, MurrinaElement, MurrinaGilouche, MurrineNOX and MurrineSky.
MurrinaCandy, MurrinaCandido, MurrinaGilouche, MurrinaAquaIsh, MurrinaCappuccino and MurrineNOX are
implemented. The rest of that batch is pending.
