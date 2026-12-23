import UIKit

struct TerminalFrame: Decodable, Equatable {
    let columns: Int
    let rows: Int
    let editing_query: Bool
    let cells: [Cell]

    struct Cell: Decodable, Equatable {
        let x: Int
        let y: Int
        let text: String
        let fg: String?
        let bg: String?
        let bold: Bool
        let dim: Bool
        let italic: Bool
        let underline: Bool
        let reverse: Bool
    }
}

final class TerminalGridView: UIView {
    static let defaultBackground = UIColor(red: 8 / 255, green: 11 / 255, blue: 15 / 255, alpha: 1)
    private var regularFont = UIFont.monospacedSystemFont(ofSize: 11, weight: .regular)
    private var boldFont = UIFont.monospacedSystemFont(ofSize: 11, weight: .bold)
    private var viewportSize = CGSize.zero
    private var palette: [String: UIColor] = [:]
    var activate: (() -> Bool)?

    private(set) var cellWidth: CGFloat = 7
    private(set) var cellHeight: CGFloat = 14
    var frameContents: TerminalFrame? {
        didSet {
            if frameContents != oldValue { setNeedsDisplay() }
        }
    }

    init() {
        super.init(frame: .zero)
        backgroundColor = Self.defaultBackground
        isOpaque = true
        isAccessibilityElement = true
    }

    required init?(coder: NSCoder) { nil }

    override func accessibilityActivate() -> Bool {
        activate?() ?? false
    }

    func fit(to size: CGSize) {
        guard size != viewportSize else { return }
        viewportSize = size
        for halfPoints in stride(from: 26, through: 16, by: -1) {
            let pointSize = CGFloat(halfPoints) / 2
            let font = UIFont.monospacedSystemFont(ofSize: pointSize, weight: .regular)
            let width = ("M" as NSString).size(withAttributes: [.font: font]).width
            let height = ceil(font.lineHeight)
            if (width * 72 <= size.width && height * 22 <= size.height) || halfPoints == 16 {
                regularFont = font
                boldFont = .monospacedSystemFont(ofSize: pointSize, weight: .bold)
                cellWidth = width
                cellHeight = height
                setNeedsDisplay()
                return
            }
        }
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        context.setFillColor(Self.defaultBackground.cgColor)
        context.fill(rect)
        guard let frameContents else { return }
        let cells = frameContents.cells.filter {
            cellRect($0).intersects(rect.insetBy(dx: -cellWidth, dy: 0))
        }
        for cell in cells {
            let background = cell.reverse
                ? color(cell.fg) ?? .white
                : color(cell.bg) ?? Self.defaultBackground
            context.setFillColor(background.cgColor)
            context.fill(cellRect(cell))
        }
        for cell in cells where !cell.text.isEmpty && cell.text != " " {
            let foreground = cell.reverse
                ? color(cell.bg) ?? Self.defaultBackground
                : color(cell.fg) ?? .white
            var font = cell.bold ? boldFont : regularFont
            if cell.italic,
               let descriptor = font.fontDescriptor.withSymbolicTraits(
                   font.fontDescriptor.symbolicTraits.union(.traitItalic)) {
                font = UIFont(descriptor: descriptor, size: font.pointSize)
            }
            var attributes: [NSAttributedString.Key: Any] = [
                .font: font,
                .foregroundColor: cell.dim ? foreground.withAlphaComponent(0.55) : foreground
            ]
            if cell.underline {
                attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
            }
            (cell.text as NSString).draw(at: cellRect(cell).origin, withAttributes: attributes)
        }
    }

    private func cellRect(_ cell: TerminalFrame.Cell) -> CGRect {
        CGRect(x: CGFloat(cell.x) * cellWidth, y: CGFloat(cell.y) * cellHeight,
               width: cellWidth, height: cellHeight)
    }

    private func color(_ hex: String?) -> UIColor? {
        guard let hex, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        if let cached = palette[hex] { return cached }
        let color = UIColor(red: CGFloat(value >> 16 & 255) / 255,
                            green: CGFloat(value >> 8 & 255) / 255,
                            blue: CGFloat(value & 255) / 255, alpha: 1)
        palette[hex] = color
        return color
    }
}
