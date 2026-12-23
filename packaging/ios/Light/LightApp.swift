import Darwin
import SwiftUI
import UIKit

@main
struct LightApp: App {
    var body: some Scene {
        WindowGroup {
            LightControllerHost()
                .preferredColorScheme(.dark)
        }
    }
}

private struct LightControllerHost: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> LightViewController {
        LightViewController()
    }

    func updateUIViewController(_ controller: LightViewController, context: Context) {}

    static func dismantleUIViewController(_ controller: LightViewController, coordinator: ()) {
        controller.stopFrames()
    }
}

private final class LightSession {
    let handle: OpaquePointer
    private let decoder = JSONDecoder()

    init?() {
        guard let handle = light_ios_create() else { return nil }
        self.handle = handle
    }

    deinit {
        light_ios_destroy(handle)
    }

    func frame(columns: UInt16, rows: UInt16) -> TerminalFrame? {
        guard let json = light_ios_frame(handle, columns, rows) else { return nil }
        defer { light_ios_string_free(json) }
        return try? decoder.decode(TerminalFrame.self, from: Data(bytes: json, count: strlen(json)))
    }

    func key(_ key: String) {
        key.withCString { _ = light_ios_key(handle, $0) }
    }
}

final class LightViewController: UIViewController {
    private let grid = TerminalGridView()
    private let viewport = UIScrollView()
    private let toolbar = UIStackView()
    private let status = UILabel()
    private let queryKeyboard = QueryKeyboard()
    private var session: LightSession?
    private var displayLink: CADisplayLink?
    private var screen: UInt8?
    private var toolbarWidth: CGFloat = 0
    private var requestedKeyboard = false
    private var gridWidth: NSLayoutConstraint!
    private var gridHeight: NSLayoutConstraint!

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = TerminalGridView.defaultBackground
        viewport.backgroundColor = view.backgroundColor
        viewport.alwaysBounceHorizontal = false
        viewport.addSubview(grid)
        toolbar.axis = .horizontal
        toolbar.alignment = .fill
        toolbar.distribution = .fillEqually
        toolbar.spacing = 6
        status.textColor = .white
        status.textAlignment = .center
        status.numberOfLines = 0
        status.font = .preferredFont(forTextStyle: .body)
        status.isHidden = true
        let children: [UIView] = [viewport, grid, toolbar, status]
        for child in children {
            child.translatesAutoresizingMaskIntoConstraints = false
        }
        view.addSubview(viewport)
        view.addSubview(toolbar)
        view.addSubview(status)
        view.addSubview(queryKeyboard)
        queryKeyboard.key = { [weak self] key in self?.send(key) }
        let accessories = UIToolbar()
        accessories.items = [
            UIBarButtonItem(title: "Cancel", style: .plain, target: self, action: #selector(cancelQuery)),
            UIBarButtonItem(barButtonSystemItem: .flexibleSpace, target: nil, action: nil),
            UIBarButtonItem(title: "Apply query", style: .done, target: self, action: #selector(applyQuery))
        ]
        accessories.sizeToFit()
        queryKeyboard.accessory = accessories
        gridWidth = grid.widthAnchor.constraint(equalToConstant: 1)
        gridHeight = grid.heightAnchor.constraint(equalToConstant: 1)
        let safeArea = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            viewport.topAnchor.constraint(equalTo: safeArea.topAnchor),
            viewport.leadingAnchor.constraint(equalTo: safeArea.leadingAnchor),
            viewport.trailingAnchor.constraint(equalTo: safeArea.trailingAnchor),
            viewport.bottomAnchor.constraint(equalTo: toolbar.topAnchor, constant: -6),
            toolbar.leadingAnchor.constraint(equalTo: safeArea.leadingAnchor, constant: 8),
            toolbar.trailingAnchor.constraint(equalTo: safeArea.trailingAnchor, constant: -8),
            toolbar.bottomAnchor.constraint(equalTo: safeArea.bottomAnchor, constant: -4),
            toolbar.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            status.centerYAnchor.constraint(equalTo: viewport.centerYAnchor),
            status.leadingAnchor.constraint(equalTo: safeArea.leadingAnchor, constant: 20),
            status.trailingAnchor.constraint(equalTo: safeArea.trailingAnchor, constant: -20),
            grid.topAnchor.constraint(equalTo: viewport.contentLayoutGuide.topAnchor),
            grid.bottomAnchor.constraint(equalTo: viewport.contentLayoutGuide.bottomAnchor),
            grid.leadingAnchor.constraint(equalTo: viewport.contentLayoutGuide.leadingAnchor),
            grid.trailingAnchor.constraint(equalTo: viewport.contentLayoutGuide.trailingAnchor),
            gridWidth, gridHeight
        ])

        grid.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapGrid(_:))))
        grid.activate = { [weak self] in
            guard let self, self.screen == 0 else { return false }
            self.send("Enter")
            return true
        }
        NotificationCenter.default.addObserver(self, selector: #selector(appWillResignActive(_:)),
            name: UIApplication.willResignActiveNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(appDidBecomeActive(_:)),
            name: UIApplication.didBecomeActiveNotification, object: nil)
        restart()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        startFrames()
    }

    override func viewWillDisappear(_ animated: Bool) {
        stopFrames()
        super.viewWillDisappear(animated)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if let screen, (view.bounds.width < 600) != (toolbarWidth < 600) {
            configureToolbar(for: screen)
        }
        drawFrame()
    }

    private func startFrames() {
        guard displayLink == nil, viewIfLoaded?.window != nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(onDisplayRefresh(_:)))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    func stopFrames() {
        displayLink?.invalidate()
        displayLink = nil
    }

    @objc private func onDisplayRefresh(_ link: CADisplayLink) {
        drawFrame()
    }

    @objc private func appWillResignActive(_ notification: Notification) {
        stopFrames()
    }

    @objc private func appDidBecomeActive(_ notification: Notification) {
        startFrames()
    }

    private func restart() {
        session = LightSession()
        viewport.setContentOffset(.zero, animated: false)
        screen = nil
        if session == nil {
            status.text = "Could not start Light."
            status.isHidden = false
            configureToolbar(for: 2)
        } else {
            status.isHidden = true
            configureToolbar(for: 0)
            drawFrame()
        }
    }

    private func drawFrame() {
        guard let session, viewport.bounds.width > 0, viewport.bounds.height > 0 else { return }
        let currentScreen = light_ios_screen(session.handle)
        if currentScreen != screen {
            configureToolbar(for: currentScreen)
        }
        if currentScreen == 2 {
            queryKeyboard.resignFirstResponder()
            requestedKeyboard = false
            status.text = "Light session ended."
            status.isHidden = false
            grid.frameContents = nil
            return
        }
        grid.fit(to: viewport.bounds.size)
        let columns = max(72, min(160, Int(viewport.bounds.width / grid.cellWidth)))
        let rows = max(22, min(80, Int(viewport.bounds.height / grid.cellHeight)))
        let width = CGFloat(columns) * grid.cellWidth
        let height = CGFloat(rows) * grid.cellHeight
        if gridWidth.constant != width { gridWidth.constant = width }
        if gridHeight.constant != height { gridHeight.constant = height }
        guard let frame = session.frame(columns: UInt16(columns), rows: UInt16(rows)) else {
            status.text = "Could not draw the Light lab."
            status.isHidden = false
            return
        }
        status.isHidden = true
        grid.frameContents = frame
        if frame.editing_query != requestedKeyboard {
            requestedKeyboard = frame.editing_query
            if requestedKeyboard {
                queryKeyboard.becomeFirstResponder()
            } else {
                queryKeyboard.resignFirstResponder()
            }
        }
    }

    @objc private func tapGrid(_ recognizer: UITapGestureRecognizer) {
        guard let session, let frame = grid.frameContents else { return }
        let point = recognizer.location(in: grid)
        guard point.x >= 0, point.y >= 0 else { return }
        let column = Int(point.x / grid.cellWidth)
        let row = Int(point.y / grid.cellHeight)
        guard column < frame.columns, row < frame.rows else { return }
        _ = light_ios_tap(session.handle, UInt16(column), UInt16(row))
        drawFrame()
    }

    private func send(_ key: String) {
        session?.key(key)
        drawFrame()
    }

    @objc private func applyQuery() { send("Enter") }
    @objc private func cancelQuery() { send("Escape") }

    private func configureToolbar(for newScreen: UInt8) {
        screen = newScreen
        toolbarWidth = view.bounds.width
        grid.accessibilityLabel = newScreen == 0 ? "Let there be light" : "Light laboratory terminal"
        grid.accessibilityTraits = newScreen == 0 ? .button : .staticText
        for row in toolbar.arrangedSubviews {
            toolbar.removeArrangedSubview(row)
            row.removeFromSuperview()
        }
        toolbar.axis = .vertical
        toolbar.alignment = .fill
        toolbar.distribution = .fill
        toolbar.spacing = 6

        func addRow(equalWidths: Bool) {
            let row = UIStackView()
            row.axis = .horizontal
            row.alignment = .fill
            row.distribution = equalWidths ? .fillEqually : .fill
            row.spacing = 6
            toolbar.addArrangedSubview(row)
        }
        func lastButton() -> UIButton? {
            (toolbar.arrangedSubviews.last as? UIStackView)?.arrangedSubviews.last as? UIButton
        }
        func prominent() {
            guard let button = lastButton() else { return }
            button.configuration?.background.backgroundColor = button.tintColor
            button.configuration?.baseForegroundColor = .black
            button.setContentHuggingPriority(UILayoutPriority(rawValue: UILayoutPriority.defaultLow.rawValue - 1), for: .horizontal)
        }
        func narrow() {
            guard let button = lastButton() else { return }
            button.widthAnchor.constraint(greaterThanOrEqualToConstant: 56).isActive = true
            button.setContentHuggingPriority(.required, for: .horizontal)
        }

        switch newScreen {
        case 0:
            addRow(equalWidths: false)
            addButton("←", accessibilityLabel: "Move left") { $0.send("Left") }
            narrow()
            addButton("Enter lab") { $0.send("Enter") }
            prominent()
            addButton("→", accessibilityLabel: "Move right") { $0.send("Right") }
            narrow()
        case 1:
            let compact = view.bounds.width < 600
            addRow(equalWidths: true)
            addButton("Overview") { $0.send("1") }
            addButton("Step") { $0.send(".") }
            if compact { addRow(equalWidths: true) }
            addButton("Benchmarks") { $0.send("4") }
            addButton("Run benchmark", accessibilityLabel: "Run selected benchmark") {
                $0.session?.key("4")
                $0.send("r")
            }
        default:
            addRow(equalWidths: true)
            addButton("Restart Light") { $0.restart() }
            prominent()
        }
    }

    private func addButton(_ title: String, accessibilityLabel: String? = nil,
                           action: @escaping (LightViewController) -> Void) {
        var configuration = UIButton.Configuration.tinted()
        configuration.title = title
        configuration.titleAlignment = .center
        configuration.titleLineBreakMode = .byWordWrapping
        configuration.buttonSize = .medium
        configuration.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 8, bottom: 10, trailing: 8)
        configuration.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = UIFont.preferredFont(forTextStyle: .callout)
            return outgoing
        }
        let button = UIButton(configuration: configuration)
        button.accessibilityLabel = accessibilityLabel ?? title
        button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        button.addAction(UIAction { [weak self] _ in
            if let self { action(self) }
        }, for: .touchUpInside)
        let row = toolbar.arrangedSubviews.last as? UIStackView ?? toolbar
        row.addArrangedSubview(button)
    }
}

private final class QueryKeyboard: UIView, UIKeyInput {
    var key: ((String) -> Void)?
    var accessory: UIView?
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var autocorrectionType: UITextAutocorrectionType = .no
    var returnKeyType: UIReturnKeyType = .done
    override var canBecomeFirstResponder: Bool { true }
    override var inputAccessoryView: UIView? { accessory }
    var hasText: Bool { true }

    func insertText(_ text: String) {
        for scalar in text.unicodeScalars where scalar != "\r" {
            key?(scalar == "\n" ? "Enter" : String(scalar))
        }
    }

    func deleteBackward() { key?("Backspace") }
}
