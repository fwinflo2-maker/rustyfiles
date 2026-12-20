# RustyFiles vendored GPUI

Upstream: https://github.com/gelenmedya/rf-gpui
Revision: 554c317187cb72b63b8fdba12fe4bfba923784da

Local change (Zorin fix19): the Wayland external drag source now supplies a
dedicated drag-icon surface with an immutable ARGB8888 SHM buffer. The existing
URI-list payload, serial and actions are unchanged. The icon is freed when the
source finishes or is cancelled. If SHM preparation fails, the existing drag
continues without an icon. Other OS/backend paths remain unchanged.

The workspace uses path patches for this exact revision instead of editing the
global Cargo git cache. Original upstream licences are retained. No build or
runtime test was performed for this local change.

Fix20: FileDragPaths accepts an optional bounded, straight-alpha BGRA
preview. The Linux Wayland icon compositor premultiplies that frame into
native-endian ARGB8888 and adds an offset duplicate for multiple paths.
The existing generic icon remains a last-resort fallback. The data offer
and other platform backends are unchanged. No new dependency.
