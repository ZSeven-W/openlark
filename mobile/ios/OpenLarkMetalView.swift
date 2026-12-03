import Metal
import QuartzCore
import UIKit

private final class OpenLarkHiddenTextProxy: UITextView, UITextViewDelegate {
    private static let sentinel = "\u{200B}"

    var onCommitText: ((String) -> Void)?
    var onPreeditChanged: ((String) -> Void)?
    var onSpecialKey: ((String, UInt32) -> Void)?
    var onHardwarePresses: ((Set<UIPress>) -> Bool)?
    var imeCaretSize: CGSize = CGSize(width: 2, height: 20)

    private var isUpdatingSentinel = false

    override init(frame: CGRect, textContainer: NSTextContainer?) {
        super.init(frame: frame, textContainer: textContainer)
        configure()
    }

    required init?(coder: NSCoder) {
        super.init(coder: coder)
        configure()
    }

    private func configure() {
        delegate = self
        backgroundColor = .clear
        textColor = .clear
        tintColor = .clear
        alpha = 0.01
        isUserInteractionEnabled = true
        isScrollEnabled = false
        textContainerInset = .zero
        textContainer.lineFragmentPadding = 0
        autocorrectionType = .no
        autocapitalizationType = .none
        spellCheckingType = .no
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        resetSentinel()
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        false
    }

    override func caretRect(for position: UITextPosition) -> CGRect {
        CGRect(
            origin: .zero,
            size: CGSize(width: max(2, imeCaretSize.width), height: max(16, imeCaretSize.height))
        )
    }

    override func firstRect(for range: UITextRange) -> CGRect {
        CGRect(
            origin: .zero,
            size: CGSize(width: max(2, imeCaretSize.width), height: max(16, imeCaretSize.height))
        )
    }

    func resetSentinel() {
        isUpdatingSentinel = true
        text = Self.sentinel
        selectedRange = NSRange(location: Self.sentinel.utf16.count, length: 0)
        isUpdatingSentinel = false
    }

    override func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        super.setMarkedText(markedText, selectedRange: selectedRange)
        let pre = (markedText ?? "").replacingOccurrences(of: Self.sentinel, with: "")
        onPreeditChanged?(pre)
    }

    override func unmarkText() {
        super.unmarkText()
        onPreeditChanged?("")
    }

    override func deleteBackward() {
        if markedTextRange == nil && ((text ?? "").isEmpty || selectedRange.location == 0) {
            onSpecialKey?("backspace", 0)
            resetSentinel()
            return
        }
        super.deleteBackward()
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if onHardwarePresses?(presses) == true {
            return
        }
        super.pressesBegan(presses, with: event)
    }

    func textView(
        _ textView: UITextView,
        shouldChangeTextIn range: NSRange,
        replacementText text: String
    ) -> Bool {
        if isUpdatingSentinel {
            return true
        }
        if markedTextRange != nil {
            return true
        }
        if text.isEmpty && range.length > 0 {
            onSpecialKey?("backspace", 0)
            return false
        }
        if text == "\n" {
            onSpecialKey?("enter", 0)
            return false
        }
        if text == "\t" {
            onSpecialKey?("tab", 0)
            return false
        }
        return true
    }

    func textViewDidChange(_ textView: UITextView) {
        if isUpdatingSentinel {
            return
        }
        if let marked = markedTextRange {
            let pre = (self.text(in: marked) ?? "").replacingOccurrences(of: Self.sentinel, with: "")
            onPreeditChanged?(pre)
            return
        }
        onPreeditChanged?("")
        let raw = text ?? ""
        let committed = raw.replacingOccurrences(of: Self.sentinel, with: "")
        resetSentinel()
        if !committed.isEmpty {
            onCommitText?(committed)
        }
    }
}

public final class OpenLarkMetalView: UIView {
    private var handle: OpaquePointer?
    private var displayLink: CADisplayLink?
    private var didTearDown = false
    private var lastPixelWidth: UInt32 = 0
    private var lastPixelHeight: UInt32 = 0
    private var lastScale: Float = 0
    private var lastSafeInsets: UIEdgeInsets = .zero
    private var lastCornerInsets: UIEdgeInsets = .zero
    private var lastOcclusions: [Float] = []
    private var lastDivisions: [Float] = []
    private var keyboardOverlapHeight: CGFloat = 0
    private var keyboardObservers: [NSObjectProtocol] = []
    private var lastImeCaretRect: CGRect = .zero
    private var lastPreedit: String = ""
    private let textProxy = OpenLarkHiddenTextProxy()

    public override var canBecomeFirstResponder: Bool {
        true
    }

    public override class var layerClass: AnyClass {
        CAMetalLayer.self
    }

    private var metalLayer: CAMetalLayer {
        guard let metal = layer as? CAMetalLayer else {
            preconditionFailure("OpenLarkMetalView must be backed by CAMetalLayer")
        }
        return metal
    }

    public override init(frame: CGRect) {
        super.init(frame: frame)
        commonInit()
    }

    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        commonInit()
    }

    private func commonInit() {
        isMultipleTouchEnabled = false
        isOpaque = true
        backgroundColor = .white
        contentMode = .redraw
        clipsToBounds = true

        textProxy.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        textProxy.onCommitText = { [weak self] committed in
            self?.commitTextInput(committed)
        }
        textProxy.onPreeditChanged = { [weak self] preedit in
            self?.updatePreedit(preedit)
        }
        textProxy.onSpecialKey = { [weak self] keyName, mods in
            self?.dispatchKeyEvent(keyName, modifiers: mods)
        }
        textProxy.onHardwarePresses = { [weak self] presses in
            self?.handleHardwarePresses(presses) ?? false
        }
        addSubview(textProxy)

        let nc = NotificationCenter.default
        let changeObs = nc.addObserver(
            forName: UIResponder.keyboardWillChangeFrameNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            self?.handleKeyboardNotification(note, hiding: false)
        }
        let hideObs = nc.addObserver(
            forName: UIResponder.keyboardWillHideNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            self?.handleKeyboardNotification(note, hiding: true)
        }
        keyboardObservers = [changeObs, hideObs]
    }

    public override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil && superview == nil {
            teardown()
        } else {
            setNeedsLayout()
        }
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        guard !didTearDown, let window = window, bounds.width > 0, bounds.height > 0 else {
            return
        }

        let scale = Float(max(1.0, window.screen.scale))
        let pw = UInt32(max(1, (bounds.width * CGFloat(scale)).rounded()))
        let ph = UInt32(max(1, (bounds.height * CGFloat(scale)).rounded()))
        let insets = resolvedBaseSafeArea(window: window)

        contentScaleFactor = CGFloat(scale)
        let surface = metalLayer
        surface.contentsScale = CGFloat(scale)
        surface.device = surface.device ?? MTLCreateSystemDefaultDevice()
        surface.pixelFormat = .bgra8Unorm
        surface.framebufferOnly = false
        surface.presentsWithTransaction = false
        surface.drawableSize = CGSize(width: CGFloat(pw), height: CGFloat(ph))

        if handle == nil {
            guard let created = openlark_mobile_create(
                pw,
                ph,
                scale,
                Float(insets.top),
                Float(insets.bottom)
            ) else {
                NSLog("[OpenLarkMetalView] openlark_mobile_create returned null")
                return
            }
            let viewPtr = Unmanaged.passUnretained(self).toOpaque()
            let attachStatus = openlark_mobile_attach_metal_layer(created, viewPtr, pw, ph, scale)
            if attachStatus != 0 {
                NSLog("[OpenLarkMetalView] openlark_mobile_attach_metal_layer failed: %d", attachStatus)
            }
            handle = created
            lastPixelWidth = pw
            lastPixelHeight = ph
            lastScale = scale
            syncDisplayMetrics(handle: created, window: window, force: true)

            let link = CADisplayLink(target: self, selector: #selector(onTick))
            link.add(to: .main, forMode: .common)
            displayLink = link
            _ = openlark_mobile_render_frame(created)
        } else {
            if pw != lastPixelWidth || ph != lastPixelHeight || scale != lastScale {
                openlark_mobile_resize(
                    handle,
                    pw,
                    ph,
                    scale,
                    Float(insets.top),
                    Float(insets.bottom)
                )
                lastPixelWidth = pw
                lastPixelHeight = ph
                lastScale = scale
            }
            syncDisplayMetrics(handle: handle!, window: window, force: false)
        }
    }

    public override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        guard !didTearDown, let handle = handle, let window = window, bounds.width > 0, bounds.height > 0 else {
            return
        }
        syncDisplayMetrics(handle: handle, window: window, force: false)
    }

    private func resolvedBaseSafeArea(window: UIWindow) -> UIEdgeInsets {
        let local = safeAreaInsets
        let win = window.safeAreaInsets
        return UIEdgeInsets(
            top: max(local.top, win.top),
            left: max(local.left, win.left),
            bottom: max(max(local.bottom, win.bottom), keyboardOverlapHeight),
            right: max(local.right, win.right)
        )
    }

    private func handleKeyboardNotification(_ notification: Notification, hiding: Bool) {
        guard !didTearDown, let window = window else { return }
        if hiding {
            keyboardOverlapHeight = 0
        } else if let frameVal = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect {
            let localKb = convert(frameVal, from: window.screen.coordinateSpace)
            let overlap = bounds.intersection(localKb).height
            keyboardOverlapHeight = overlap.isFinite ? max(0, overlap) : 0
        }
        if let handle = handle, bounds.width > 0, bounds.height > 0 {
            syncDisplayMetrics(handle: handle, window: window, force: false)
            _ = openlark_mobile_render_frame(handle)
        }
    }

    private func syncImeCursorRect() {
        guard !didTearDown, let handle = handle, bounds.width > 0, bounds.height > 0 else {
            return
        }
        var raw: [Float] = [0, 0, 0, 0]
        let hasRect = raw.withUnsafeMutableBufferPointer { buf in
            openlark_mobile_ime_cursor_rect(handle, buf.baseAddress) == 1
        }
        guard hasRect else { return }

        let cw = max(2, CGFloat(raw[2]))
        let ch = max(16, CGFloat(raw[3]))
        let maxX = max(0, bounds.width - 24)
        let maxY = max(0, bounds.height - max(20, ch))
        let cx = min(max(0, CGFloat(raw[0])), maxX)
        let cy = min(max(0, CGFloat(raw[1])), maxY)
        let targetFrame = CGRect(x: cx, y: cy, width: max(24, cw), height: max(20, ch))

        let delta = abs(targetFrame.origin.x - lastImeCaretRect.origin.x)
            + abs(targetFrame.origin.y - lastImeCaretRect.origin.y)
            + abs(targetFrame.size.width - lastImeCaretRect.size.width)
            + abs(targetFrame.size.height - lastImeCaretRect.size.height)
        if delta > 0.5 {
            lastImeCaretRect = targetFrame
            textProxy.imeCaretSize = CGSize(width: cw, height: ch)
            textProxy.frame = targetFrame
            if textProxy.isFirstResponder && textProxy.markedTextRange == nil {
                textProxy.inputDelegate?.selectionWillChange(textProxy)
                textProxy.inputDelegate?.selectionDidChange(textProxy)
            }
        }
    }

    private func updatePreedit(_ preedit: String) {
        guard !didTearDown, let handle = handle else { return }
        if preedit == lastPreedit {
            return
        }
        lastPreedit = preedit
        _ = preedit.withCString { cStr in
            openlark_mobile_set_preedit(handle, cStr)
        }
        _ = openlark_mobile_render_frame(handle)
        syncImeCursorRect()
    }

    private func syncKeyboardResponder() {
        guard !didTearDown, let handle = handle, window != nil else { return }
        syncImeCursorRect()
        let wants = openlark_mobile_wants_text_input(handle) == 1
        if wants {
            if !textProxy.isFirstResponder {
                _ = textProxy.becomeFirstResponder()
            }
        } else {
            updatePreedit("")
            if textProxy.isFirstResponder {
                textProxy.resignFirstResponder()
            }
        }
    }

    private func commitTextInput(_ committed: String) {
        guard !didTearDown, let handle = handle else { return }
        lastPreedit = ""
        _ = committed.withCString { cStr in
            openlark_mobile_text_input(handle, cStr)
        }
        _ = openlark_mobile_render_frame(handle)
        syncKeyboardResponder()
    }

    private func dispatchKeyEvent(_ keyName: String, modifiers: UInt32) {
        guard !didTearDown, let handle = handle else { return }
        _ = keyName.withCString { cStr in
            openlark_mobile_key_event(handle, cStr, modifiers)
        }
        _ = openlark_mobile_render_frame(handle)
        syncKeyboardResponder()
    }

    private func handleHardwarePresses(_ presses: Set<UIPress>) -> Bool {
        guard !didTearDown, handle != nil else { return false }
        var handled = false
        for press in presses {
            guard let key = press.key else { continue }
            var mods: UInt32 = 0
            if key.modifierFlags.contains(.shift) { mods |= 1 }
            if key.modifierFlags.contains(.control) { mods |= 2 }
            if key.modifierFlags.contains(.alternate) { mods |= 4 }
            if key.modifierFlags.contains(.command) { mods |= 8 }

            if (mods & 8) != 0 && key.keyCode == .keyboardV {
                if let paste = UIPasteboard.general.string, !paste.isEmpty {
                    commitTextInput(paste)
                }
                handled = true
                continue
            }

            if (mods & (2 | 4 | 8)) != 0 && key.keyCode == .keyboardDeleteOrBackspace {
                dispatchKeyEvent("backspace", modifiers: mods)
                handled = true
                continue
            }

            let specialName: String? = switch key.keyCode {
            case .keyboardLeftArrow: "arrowleft"
            case .keyboardRightArrow: "arrowright"
            case .keyboardUpArrow: "arrowup"
            case .keyboardDownArrow: "arrowdown"
            case .keyboardEscape: "escape"
            case .keyboardTab: "tab"
            case .keyboardDeleteForward: "delete"
            case .keyboardHome: "home"
            case .keyboardEnd: "end"
            default: nil
            }
            if let k = specialName {
                dispatchKeyEvent(k, modifiers: mods)
                handled = true
                continue
            }

            if (mods & (2 | 4 | 8)) != 0 {
                let raw = key.charactersIgnoringModifiers.lowercased()
                if !raw.isEmpty {
                    dispatchKeyEvent(raw, modifiers: mods)
                    handled = true
                    continue
                }
            }

            if !textProxy.isFirstResponder {
                switch key.keyCode {
                case .keyboardReturnOrEnter:
                    dispatchKeyEvent("enter", modifiers: mods)
                    handled = true
                case .keyboardDeleteOrBackspace:
                    dispatchKeyEvent("backspace", modifiers: mods)
                    handled = true
                case .keyboardSpacebar:
                    dispatchKeyEvent(" ", modifiers: mods)
                    handled = true
                default:
                    if !key.characters.isEmpty {
                        commitTextInput(key.characters)
                        handled = true
                    }
                }
            }
        }
        return handled
    }

    private func syncDisplayMetrics(handle: OpaquePointer, window: UIWindow, force: Bool) {
        let baseSafe = resolvedBaseSafeArea(window: window)
        var cornerSafe = baseSafe

        if #available(iOS 26.0, *) {
            let hInsets = edgeInsets(for: .safeArea(cornerAdaptation: .horizontal))
            let vInsets = edgeInsets(for: .safeArea(cornerAdaptation: .vertical))
            cornerSafe = UIEdgeInsets(
                top: max(baseSafe.top, max(hInsets.top, vInsets.top)),
                left: max(baseSafe.left, max(hInsets.left, vInsets.left)),
                bottom: max(baseSafe.bottom, max(hInsets.bottom, vInsets.bottom)),
                right: max(baseSafe.right, max(hInsets.right, vInsets.right))
            )
        }

        var occlusions: [Float] = []
        var divisions: [Float] = []

        if #available(iOS 27.1, *) {
            for region in reservedRegions(kind: .occlusion) where region.isActive {
                let r = region.frame
                if r.width > 0 && r.height > 0 {
                    occlusions.append(Float(r.origin.x))
                    occlusions.append(Float(r.origin.y))
                    occlusions.append(Float(r.size.width))
                    occlusions.append(Float(r.size.height))
                }
            }
            for region in reservedRegions(kind: .division) where region.isActive {
                let r = region.frame
                if r.width > 0 && r.height > 0 {
                    divisions.append(Float(r.origin.x))
                    divisions.append(Float(r.origin.y))
                    divisions.append(Float(r.size.width))
                    divisions.append(Float(r.size.height))
                }
            }
        }

        if let sbFrame = window.windowScene?.statusBarManager?.statusBarFrame, !sbFrame.isEmpty {
            let localSb = convert(sbFrame, from: window)
            if localSb.width > 0 && localSb.height > 0 && localSb.width < bounds.width * 0.65 {
                let alreadyCovered = stride(from: 0, to: occlusions.count, by: 4).contains { idx in
                    let rx = CGFloat(occlusions[idx])
                    let ry = CGFloat(occlusions[idx + 1])
                    let rw = CGFloat(occlusions[idx + 2])
                    let rh = CGFloat(occlusions[idx + 3])
                    let existing = CGRect(x: rx, y: ry, width: rw, height: rh)
                    return existing.intersects(localSb)
                }
                if !alreadyCovered {
                    occlusions.append(Float(localSb.origin.x))
                    occlusions.append(Float(localSb.origin.y))
                    occlusions.append(Float(localSb.size.width))
                    occlusions.append(Float(localSb.size.height))
                }
            }
        }

        if !force
            && baseSafe == lastSafeInsets
            && cornerSafe == lastCornerInsets
            && occlusions == lastOcclusions
            && divisions == lastDivisions
        {
            return
        }

        lastSafeInsets = baseSafe
        lastCornerInsets = cornerSafe
        lastOcclusions = occlusions
        lastDivisions = divisions

        NSLog(
            "[OpenLarkMetalView] displayMetrics bounds=(%.1f, %.1f) safe=(t:%.1f r:%.1f b:%.1f l:%.1f) corner=(t:%.1f r:%.1f b:%.1f l:%.1f) occ=%@ div=%@",
            bounds.width,
            bounds.height,
            baseSafe.top,
            baseSafe.right,
            baseSafe.bottom,
            baseSafe.left,
            cornerSafe.top,
            cornerSafe.right,
            cornerSafe.bottom,
            cornerSafe.left,
            occlusions.description,
            divisions.description
        )

        let occCount = UInt32(occlusions.count / 4)
        let divCount = UInt32(divisions.count / 4)
        occlusions.withUnsafeBufferPointer { occBuf in
            divisions.withUnsafeBufferPointer { divBuf in
                _ = openlark_mobile_set_display_metrics(
                    handle,
                    Float(baseSafe.top),
                    Float(baseSafe.right),
                    Float(baseSafe.bottom),
                    Float(baseSafe.left),
                    Float(cornerSafe.top),
                    Float(cornerSafe.right),
                    Float(cornerSafe.bottom),
                    Float(cornerSafe.left),
                    occBuf.baseAddress,
                    occCount,
                    divBuf.baseAddress,
                    divCount
                )
            }
        }
    }

    @objc private func onTick() {
        guard !didTearDown, let handle = handle else { return }
        _ = openlark_mobile_render_frame(handle)
        syncImeCursorRect()
    }

    public override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let handle = handle, let pt = touches.first?.location(in: self) else { return }
        _ = openlark_mobile_pointer(handle, 0, Float(pt.x), Float(pt.y))
    }

    public override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let handle = handle, let pt = touches.first?.location(in: self) else { return }
        _ = openlark_mobile_pointer(handle, 1, Float(pt.x), Float(pt.y))
    }

    public override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let handle = handle, let pt = touches.first?.location(in: self) else { return }
        _ = openlark_mobile_pointer(handle, 2, Float(pt.x), Float(pt.y))
        _ = openlark_mobile_render_frame(handle)
        syncKeyboardResponder()
    }

    public override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let handle = handle, let pt = touches.first?.location(in: self) else { return }
        _ = openlark_mobile_pointer(handle, 3, Float(pt.x), Float(pt.y))
    }

    public override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if handleHardwarePresses(presses) {
            return
        }
        super.pressesBegan(presses, with: event)
    }

    public func teardown() {
        guard !didTearDown else { return }
        updatePreedit("")
        didTearDown = true
        for obs in keyboardObservers {
            NotificationCenter.default.removeObserver(obs)
        }
        keyboardObservers.removeAll()
        if textProxy.isFirstResponder {
            textProxy.resignFirstResponder()
        }
        displayLink?.invalidate()
        displayLink = nil
        if let h = handle {
            openlark_mobile_destroy(h)
            handle = nil
        }
    }

    deinit {
        teardown()
    }
}
