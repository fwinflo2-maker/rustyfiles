# Third-party dock overlay host

RustyFiles exposes the visible right island as an opt-in Win32 host for small
third-party overlays, with a versioned discovery contract and a single
consumer-written width request. This is separate from the hidden `Shell_TrayWnd` tray
proxy, which exists only to preserve shell notification-area compatibility.

## Discovery

Enumerate top-level windows and look for the following window properties:

| Property | Meaning |
|---|---|
| `RustyFiles.Dock.OverlayHostVersion` | Protocol version, currently `1`. |
| `RustyFiles.Dock.RightIsland` | Marker; value `1` identifies the right island. |
| `RustyFiles.Dock.GlassX` | Visible glass left edge, client-relative device pixels. |
| `RustyFiles.Dock.GlassY` | Visible glass top edge, client-relative device pixels. |
| `RustyFiles.Dock.GlassWidth` | Visible glass width, device pixels. |
| `RustyFiles.Dock.GlassHeight` | Visible glass height, device pixels. |
| `RustyFiles.Dock.Primary` | Stored value `2` for the primary dock, `1` for a secondary dock. |
| `RustyFiles.Dock.SlotX` | Reserved overlay slot left edge, client-relative device pixels. |
| `RustyFiles.Dock.SlotY` | Reserved overlay slot top edge, client-relative device pixels. |
| `RustyFiles.Dock.SlotWidth` | Reserved overlay slot width, device pixels. |
| `RustyFiles.Dock.SlotHeight` | Reserved overlay slot height, device pixels. |
| `RustyFiles.Dock.OverlayRequestWidth` | Consumer's requested slot width in logical dock pixels, stored as width + 1. |
| `RustyFiles.Dock.OverlayRequestHeartbeat` | Consumer's latest system tick count, stored as tick + 1. |

Each value is stored as a pointer-sized integer in a Win32 window property.
The stored integer is the represented value plus one, so a real zero is
distinct from a missing property. Consumers subtract one after reading it.
The glass rectangle is relative to the island's client area, not the larger
outer window rectangle.

The primary marker lets a consumer choose the home dock when several displays have RustyFiles islands. The HWND is the visible right island itself.

A consumer requests space by setting `RustyFiles.Dock.OverlayRequestWidth` to
its requested logical width plus one. Requests are clamped to 512 logical
pixels. RustyFiles polls the request and heartbeat and reserves a dedicated slot before
the tray strip, status controls, clock and notification controls. When the
request is zero or absent, the slot is removed and the dock returns to its
normal width. Consumers should clear their request on shutdown; if a consumer crashes, RustyFiles expires the request after five seconds without a heartbeat.

The slot rectangle is published separately from the whole glass rectangle.
A consumer must create its non-activating overlay only inside the slot, not
over the full island glass. The slot is measured in client-relative device
pixels and is refreshed when the dock layout or the consumer's request changes. The overlay should not take focus or intercept pointer input outside its
reserved slot. It should not assume the HWND survives a dock restart or
display change.

## Lifetime and refresh

Host properties are published after the island is created and after layout
or side-island squeeze changes. Slot properties are published when the
right island renders its reserved slot. All properties are removed before
the island is closed;
Windows also removes window properties when the HWND is destroyed.

Consumers should rediscover the host periodically and validate the HWND
before using it. A hidden island remains a valid host, but consumers should
hide their overlay until the island is visible again. The dock may recreate
an island when displays change, so consumers must reattach when the old HWND
disappears and must not cache it across process restarts.

The Glass properties describe the visible glass; the Slot properties describe
the reserved overlay area. Neither promises a stable window class, title,
process-local identifier, or a generic plugin interface.

## Compatibility

Version `1` is a small discovery-and-slot-request contract. RustyFiles
retains ownership of the island window and its layout. Third-party overlays
are responsible for their own window lifetime and must not modify the host's
styles, region, z-order, or input behavior.
