# File actions on macOS

In Settings → Add-ons, switch on File badges and actions and use Manage to approve individual providers. Both controls are required. macOS discovers extensions installed before or after the host. The host ships FileActions.appexpt in Contents/Extensions, equivalent to Xcode's AppExtensionPoint.Name("FileActions") with Scope(restriction: .none).

Bundle an ExtensionKit extension declaring EXAppExtensionAttributes.EXExtensionPointIdentifier = com.rustyfiles.mac.FileActions. Implement RFFileActionsV1 and use RFFileChangesV1 for callbacks. FileActionProtocol.swift defines the JSON payloads carried as NSData. The point and selectors identify v1. Use a new point for breaking changes.

* catalog returns absolute watched roots and PNG badges keyed by ID. The host sends paths under those roots in batches of up to 128. Return a positional array of IDs with null for no badge. Call invalidateBadges after status or root changes. The host also renews the catalog periodically.
* menu receives a local directory, up to 1024 selected absolute paths and indices of directories. An empty selection means the background. Approved providers get this context even outside watched roots for actions like adding a folder. Return an optional menuIcon PNG for the provider submenu and menu items with optional PNG icons and children or a short-lived single-use UUID bound to the exact selection.
* perform receives only that UUID. Providers validate and consume it and report accepted. The host never executes extension commands itself.

Keep requests under 1 MiB, responses under 4 MiB and images within 256 by 256 pixels and 64 KiB. Calls time out after four seconds. The first provider by identity with a badge wins. Virtual folders and archives are outside the contract.

Run the standalone protocol checks as indicated in tools/test_file_actions.swift. For acceptance use a private profile and signed sample provider. Try both installation orders, approval and removal while running, scrolling with thumbnails, single and multiple items, folder background and a stalled provider.
