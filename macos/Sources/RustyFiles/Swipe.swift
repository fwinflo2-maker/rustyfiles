import AppKit

/// A scroll view of the file list that keeps the overlay scroller. With a mouse attached (or
/// Show scroll bars: Always) AppKit sets every scroll view to the legacy style, whose track
/// takes about 17 pt of the column and moves the rows' arrows inwards.
@MainActor
class OverlayScrollView: NSScrollView {
    override var scrollerStyle: NSScroller.Style {
        get { super.scrollerStyle }
        set { super.scrollerStyle = .overlay }
    }
}

/// A scroll view whose two-finger swipe left or right goes back or forward, as in Finder and
/// Safari (Windows has the mouse's back and forward buttons; issue 430). It follows the
/// system's Trackpad › "Swipe between pages" (NSEvent.isSwipeTrackingFromScrollEventsEnabled)
/// and Settings › Behaviours › "Swipe to go back and forward". A list that can still scroll
/// sideways in that direction scrolls instead; the swipe works once it is at its edge.
@MainActor
final class SwipeScrollView: OverlayScrollView {
    /// Back (true) or forward (false), and whether there is somewhere to go.
    var onSwipe: ((Bool) -> Void)?
    var canSwipe: ((Bool) -> Bool)?
    /// The folder's own menu, for a right click on the room left under the last row (the
    /// content inset below the document), which the document view does not get.
    var emptyMenu: (() -> NSMenu?)?
    /// Draws optional background content in the viewport area below the document view (issue 3600).
    var drawBelowDocument: ((NSRect) -> Void)?

    /// The two-finger gesture under way: how far the fingers have moved, and where the list
    /// stood sideways when it began.
    private var travel: (x: CGFloat, y: CGFloat)?
    private var startX: CGFloat = 0

    /// The picture of the place a swipe leads to (nil when it has not been seen yet) and its name.
    var destination: ((Bool) -> (picture: NSImage?, name: String))?
    /// Which page of which tab the list shows: a swipe that began on another one does nothing.
    var page: (() -> String)?
    private var startPage = ""
    /// The place a swipe went to is listed, so its slide can go.
    var arrived: (() -> Bool)?
    /// The page following the fingers, while a swipe is under way or settling.
    private(set) var slide: SwipeSlide?

    /// The page follows the fingers: with animations on (Settings › Appearance) and macOS not
    /// asked to reduce motion.
    static var animates: Bool {
        AppSettings.swipeNavigation && AppSettings.animations
            && NSEvent.isSwipeTrackingFromScrollEventsEnabled
            && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    /// What slides: the whole card (command bar, columns, list or a page of the app's own), so
    /// that Home and a folder are pictures of the same size.
    private var stage: NSView? {
        sequence(first: superview, next: { $0?.superview }).prefix { $0 != nil }.first { $0 is CardView } ?? superview
    }

    /// A card as it looks now, for the slide and for coming back to it. A slide still leaving it
    /// is not part of the picture.
    static func picture(of view: NSView) -> NSImage? {
        guard !view.isHiddenOrHasHiddenAncestor, view.bounds.width > 1, view.bounds.height > 1,
            let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
        else { return nil }
        // a swipe being carried out has this page's picture already: taking it again is slow
        if let slide = view.subviews.compactMap({ $0 as? SwipeSlide }).first(where: \.leaving) { return slide.current }
        let slides = view.subviews.filter { $0 is SwipeSlide && !$0.isHidden }
        slides.forEach { $0.isHidden = true }
        defer { slides.forEach { $0.isHidden = false } }
        view.cacheDisplay(in: view.bounds, to: rep)
        let image = NSImage(size: view.bounds.size)
        image.addRepresentation(rep)
        return image
    }

    /// How far the fingers must move sideways, in points, for a swipe to count.
    private static let distance: CGFloat = 90
    /// With the page following the fingers it must be carried this much of its width: the eye
    /// judges by the page, and one let go near its start is expected to go back.
    private static let share: CGFloat = 0.25

    /// The gesture is measured here rather than handed to AppKit's swipe tracking
    /// (trackSwipeEvent). On macOS 26 a swipe's first event often carries no movement, and
    /// tracking started on a later event does nothing at all, so most swipes were lost
    /// (issue 430, in 1.0.4 and again in 1.0.6). The scroll events go on to the list as
    /// usual; when the fingers lift (.ended, or .cancelled as macOS 26 often reports it) a
    /// gesture that went far enough, mostly sideways, goes back or forward.
    override func scrollWheel(with event: NSEvent) {
        // momentum after the fingers lift is not part of the gesture
        guard event.momentumPhase == [] else { return super.scrollWheel(with: event) }
        switch event.phase {
        case .began:
            // the last page may still be settling: it arrives before the next swipe starts. A slide
            // whose gesture never ended goes here too
            slide?.settleNow()
            drop()
            startPage = page?() ?? ""
            super.scrollWheel(with: event)
            travel = (event.scrollingDeltaX, event.scrollingDeltaY)
            startX = contentView.bounds.minX
        case .changed:
            if let t = travel { travel = (t.x + event.scrollingDeltaX, t.y + event.scrollingDeltaY) }
            follow(event)
            // once the page is being dragged, the list under it does not scroll
            if slide == nil { super.scrollWheel(with: event) }
        case .ended, .cancelled:
            super.scrollWheel(with: event)
            guard let t = travel else { return }
            travel = nil
            finish(t, event)
        default:
            super.scrollWheel(with: event)
        }
    }

    /// How far the fingers have gone towards back (positive) or forward (negative). With natural
    /// scrolling the deltas follow the fingers, without it they are reversed. Fingers to the
    /// right go back, as in Safari and Finder.
    private func towardsBack(_ x: CGFloat, _ event: NSEvent) -> CGFloat {
        event.isDirectionInvertedFromDevice ? x : -x
    }

    /// A swipe that way is possible: there is somewhere to go, and the list neither scrolled
    /// sideways during the gesture nor still can that way (it keeps the gesture then).
    private func mayGo(back: Bool) -> Bool {
        (canSwipe?(back) ?? false) && abs(contentView.bounds.minX - startX) < 1
            && !canScrollSideways(towardsStart: back)
    }

    /// Starts the slide once the gesture is clearly sideways, then moves it with the fingers.
    private func follow(_ event: NSEvent) {
        guard let t = travel else { return }
        let way = towardsBack(t.x, event)
        if slide == nil {
            guard Self.animates, onSwipe != nil, abs(t.x) >= 12, abs(t.x) > 2 * abs(t.y),
                mayGo(back: way > 0), let host = stage, let front = Self.picture(of: host)
            else { return }
            let back = way > 0
            let to = destination?(back)
            let s = SwipeSlide(frame: host.bounds, back: back, current: front, destination: to?.picture, name: to?.name ?? "")
            host.addSubview(s)
            slide = s
        }
        if let s = slide { s.move(to: s.back ? way : -way) }
    }

    private func finish(_ t: (x: CGFloat, y: CGFloat), _ event: NSEvent) {
        let way = towardsBack(t.x, event)
        let back = slide?.back ?? (way > 0)
        let need = slide.map { max(Self.distance, Self.share * $0.bounds.width) } ?? Self.distance
        let go = AppSettings.swipeNavigation && NSEvent.isSwipeTrackingFromScrollEventsEnabled && onSwipe != nil
            && (back ? way : -way) >= need && mayGo(back: back)
            // once the page is being dragged the gesture is sideways, however it wandered since
            && (slide != nil || abs(t.x) > 2 * abs(t.y))
            // a tab switched or a folder opened in the middle of it keeps the history as it is
            && (page?() ?? "") == startPage
        guard let s = slide else {
            if go { onSwipe?(back) }
            return
        }
        guard go else {
            s.settle(commit: false) { [weak self, weak s] in
                guard let s else { return }
                if self?.slide === s { self?.slide = nil }
                s.removeFromSuperview()
            }
            return
        }
        // the place is opened the moment the fingers lift, and listed under the page while that
        // finishes its way; waiting for the end of the animation made every swipe feel slow
        slide = nil
        s.leaving = true
        onSwipe?(back)
        s.leaving = false
        let arrived = arrived
        s.settle(commit: true) { [weak s] in s?.leave(when: arrived) }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            drop()
            travel = nil
        }
    }

    /// The layout changed under the gesture (another view, a page of the app's own).
    override func viewDidHide() {
        super.viewDidHide()
        drop()
        travel = nil
    }

    private func drop() {
        slide?.removeFromSuperview()
        slide = nil
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        // Blank viewport space outside the document still belongs to the file pane.
        // Leave scrollers, controls, and ordinary item clicks on their native paths.
        if hit === contentView || hit === self,
           contentView.frame.contains(convert(point, from: superview)),
           NSApp.currentEvent?.type == .leftMouseDown,
           let documentView, documentView is FileTableView || documentView is TileCollectionView {
            return documentView
        }
        return hit
    }

    private var belowVisible = false

    override func reflectScrolledClipView(_ cview: NSClipView) {
        super.reflectScrolledClipView(cview)
        guard drawBelowDocument != nil && AppSettings.alternatingRows && AppSettings.extendAlternatingRows else {
            belowVisible = false
            return
        }
        // Only invalidate when the area below the document is (or just was) visible (issue 3600).
        let docBottom = documentView.map { convert($0.bounds, from: $0).maxY } ?? 0
        let nowVisible = docBottom < bounds.maxY
        if nowVisible || belowVisible { needsDisplay = true }
        belowVisible = nowVisible
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        drawBelowDocument?(dirtyRect)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        emptyMenu?() ?? super.menu(for: event)
    }

    /// The document can still move sideways towards its start (back) or its end (forward).
    private func canScrollSideways(towardsStart: Bool) -> Bool {
        guard let doc = documentView else { return false }
        let visible = contentView.bounds, width = doc.frame.width
        guard width > visible.width + 1 else { return false }
        return towardsStart ? visible.minX > 0.5 : visible.maxX < width - 0.5
    }
}

/// The two pages of a swipe: the current list and the place it leads to. Going back the current
/// one slides away to the right and uncovers the earlier one; going forward the next one slides
/// in from the right over the current one.
@MainActor
final class SwipeSlide: NSView {
    let back: Bool
    /// How far the page has been dragged, 0 to the full width.
    private(set) var offset: CGFloat = 0
    private let top: SwipePage
    private let bottom: SwipePage
    /// The shade over the lower page, which lifts as that page is uncovered.
    private let shade = SwipeShade()
    /// The page the swipe started on, and whether it is being left right now.
    let current: NSImage
    var leaving = false
    private var whenSettled: (() -> Void)?

    override var isFlipped: Bool { true }
    /// The gesture stays with the list under this view.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    init(frame: NSRect, back: Bool, current: NSImage, destination: NSImage?, name: String) {
        self.back = back
        self.current = current
        let size = NSRect(origin: .zero, size: frame.size)
        let now = SwipePage(frame: size, picture: current, name: "")
        let next = SwipePage(frame: size, picture: destination, name: name)
        (top, bottom) = back ? (now, next) : (next, now)
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        // above whatever the card gains while the slide is on it (a page shown the first time)
        layer?.zPosition = 100
        addSubview(bottom)
        shade.frame = size
        shade.wantsLayer = true
        shade.layer?.backgroundColor = NSColor.black.cgColor
        addSubview(shade)
        addSubview(top)
        top.wantsLayer = true
        top.shadow = NSShadow()
        top.layer?.shadowColor = NSColor.black.cgColor
        top.layer?.shadowOpacity = 0.4
        top.layer?.shadowRadius = 18
        bottom.wantsLayer = true
        move(to: 0)
    }

    required init?(coder: NSCoder) { fatalError() }

    /// Opaque behind the pages: the real list under the slide must not show through a faded one.
    override func draw(_ dirtyRect: NSRect) {
        Self.fillCard(bounds, for: self)
    }

    /// The card's own background, made solid.
    static func fillCard(_ rect: NSRect, for view: NSView) {
        NSColor.windowBackgroundColor.setFill()
        rect.fill()
        Palette.of(view).cardBg.setFill()
        rect.fill(using: .sourceOver)
    }

    /// How things stand with the page dragged `x` far, as on an iPhone: the upper page goes with
    /// the fingers, the lower one follows a little way behind, out of a shade and into full colour.
    private func pose(_ x: CGFloat) -> (top: CGFloat, bottom: CGFloat, shade: CGFloat, fade: CGFloat) {
        let w = max(bounds.width, 1)
        // how much of the lower page is uncovered
        let open = back ? x / w : 1 - x / w
        let upper = back ? x : w - x
        // only a little way: a list's names are at its left edge, and more would carry them off
        return (upper, -0.12 * w * (1 - open), 0.35 * (1 - open), 0.55 + 0.45 * open)
    }

    func move(to x: CGFloat) {
        offset = min(max(x, 0), bounds.width)
        let p = pose(offset)
        top.setFrameOrigin(NSPoint(x: p.top, y: 0))
        bottom.setFrameOrigin(NSPoint(x: p.bottom, y: 0))
        bottom.alphaValue = p.fade
        shade.alphaValue = p.shade
    }

    /// The fingers lifted: the page goes on to the end, or back where it was.
    func settle(commit: Bool, then done: @escaping () -> Void) {
        let target = commit ? bounds.width : 0
        whenSettled = done
        guard window != nil else { return settleNow() }
        let end = pose(target)
        let left = abs(target - offset) / max(bounds.width, 1)
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.1 + 0.14 * left
            // quick away and a long soft landing
            ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.85, 0.25, 1)
            top.animator().setFrameOrigin(NSPoint(x: end.top, y: 0))
            bottom.animator().setFrameOrigin(NSPoint(x: end.bottom, y: 0))
            bottom.animator().alphaValue = end.fade
            shade.animator().alphaValue = end.shade
        }, completionHandler: { [weak self] in
            MainActor.assumeIsolated { self?.settleNow() }
        })
    }

    /// Ends the settling at once (also when its animation ends). Runs only the first time.
    func settleNow() {
        let done = whenSettled
        whenSettled = nil
        done?()
    }

    /// Goes once the place is listed (or after two seconds: by then the list says it is loading).
    func leave(when arrived: (() -> Bool)?, tries: Int = 120) {
        guard window != nil else { return removeFromSuperview() }
        if arrived?() ?? true || tries == 0 { return removeFromSuperview() }
        // once a frame
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.016) { [weak self] in
            self?.leave(when: arrived, tries: tries - 1)
        }
    }
}

private final class SwipeShade: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// One page of a swipe: a card's picture, or the folder's name where it has not been seen yet.
@MainActor
private final class SwipePage: NSView {
    private let picture: NSImage?
    private let name: String

    override var isFlipped: Bool { true }

    init(frame: NSRect, picture: NSImage?, name: String) {
        self.picture = picture
        self.name = name
        super.init(frame: frame)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func draw(_ dirtyRect: NSRect) {
        // opaque and in the card's own colour: the other page must not show through
        SwipeSlide.fillCard(bounds, for: self)
        if let picture {
            picture.draw(
                in: NSRect(origin: .zero, size: picture.size), from: .zero, operation: .sourceOver,
                fraction: 1, respectFlipped: true, hints: nil)
            return
        }
        let text = NSAttributedString(
            string: name,
            attributes: [.font: NSFont.systemFont(ofSize: 15, weight: .medium), .foregroundColor: NSColor.secondaryLabelColor])
        let size = text.size()
        text.draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2))
    }
}
