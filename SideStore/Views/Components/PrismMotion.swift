//
//  PrismMotion.swift
//  Ianvil
//
//  Shared UIKit animations. All of them respect Reduce Motion.
//

import UIKit

extension UIView {
    /// Shrinks a card while a finger is on it.
    func animatePress(_ isPressed: Bool) {
        let scale: CGFloat = UIAccessibility.isReduceMotionEnabled ? 1 : 0.96
        UIView.animate(withDuration: 0.35, delay: 0, usingSpringWithDamping: 0.6, initialSpringVelocity: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
            self.transform = isPressed ? CGAffineTransform(scaleX: scale, y: scale) : .identity
        }
    }

    /// Makes the rows of the list on this screen rise into place, one after the other.
    func animateListEntrance() {
        guard let list = (self as? UIScrollView) ?? self.subviews.lazy.compactMap({ $0 as? UIScrollView }).first else { return }
        list.layoutIfNeeded()

        let rows = list.subviews
            .filter { $0 is UICollectionReusableView || $0 is UITableViewCell || $0 is UITableViewHeaderFooterView || ($0 is UIScrollView && $0.subviews.contains { $0 is UICollectionViewCell }) }
            .filter { $0.frame.intersects(list.bounds) }
            .sorted { ($0.frame.minY, $0.frame.minX) < ($1.frame.minY, $1.frame.minX) }

        // Layer animations leave the views' own transform and alpha alone, which the layout and reuse code set.
        let now = CACurrentMediaTime()
        for (index, row) in rows.enumerated() {
            let begin = now + Double(min(index, 14)) * 0.045

            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = 0
            fade.duration = 0.3
            fade.beginTime = begin
            fade.fillMode = .backwards
            row.layer.add(fade, forKey: "prismFade")

            guard !UIAccessibility.isReduceMotionEnabled else { continue }
            let rise = CASpringAnimation(keyPath: "transform.translation.y")
            rise.fromValue = 44
            rise.toValue = 0
            rise.damping = 16
            rise.stiffness = 170
            rise.duration = rise.settlingDuration
            rise.beginTime = begin
            rise.fillMode = .backwards
            row.layer.add(rise, forKey: "prismRise")
        }
    }

    fileprivate var descendants: [UIView] { self.subviews + self.subviews.flatMap(\.descendants) }
}

extension UITabBar {
    /// Bounces the icon of the tab at `index`. Does nothing if the bar's icons cannot be matched to its items.
    func bounceIcon(at index: Int) {
        guard #available(iOS 17.0, tvOS 17.0, *), !UIAccessibility.isReduceMotionEnabled, let count = self.items?.count else { return }

        let icons = self.descendants
            .compactMap { $0 as? UIImageView }
            .filter { $0.image?.isSymbolImage == true }
        // The bar may hold several copies of an icon (normal and selected) at the same place.
        let columns = Dictionary(grouping: icons) { Int(($0.convert($0.bounds, to: self).midX / 8).rounded()) }
        guard columns.count == count, let column = columns.keys.sorted()[safe: index] else { return }
        columns[column]?.forEach { $0.addSymbolEffect(.bounce) }
    }
}

/// Rounded outline around an app icon that shows how much of its signature is left.
final class ExpiryRingView: UIView {
    /// 0...1, or nil to hide the ring.
    var fraction: CGFloat? {
        didSet {
            guard self.fraction != oldValue else { return }
            self.update()
        }
    }

    static let lineWidth: CGFloat = 3

    private let track = CAShapeLayer()
    private let gradient = CAGradientLayer()
    private let mask_ = CAShapeLayer()

    override init(frame: CGRect) {
        super.init(frame: frame)
        self.isUserInteractionEnabled = false
        self.isAccessibilityElement = false

        for shape in [self.track, self.mask_] {
            shape.fillColor = nil
            shape.lineWidth = Self.lineWidth
            shape.lineCap = .round
            shape.strokeColor = UIColor.white.cgColor
        }
        self.track.opacity = 0.12
        self.gradient.startPoint = CGPoint(x: 0, y: 0)
        self.gradient.endPoint = CGPoint(x: 1, y: 1)
        self.gradient.mask = self.mask_
        self.layer.addSublayer(self.track)
        self.layer.addSublayer(self.gradient)
        self.update()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layoutSubviews() {
        super.layoutSubviews()

        let rect = self.bounds.insetBy(dx: Self.lineWidth / 2, dy: Self.lineWidth / 2)
        // Starts at the top centre, so a full ring empties like a clock.
        let path = UIBezierPath(prismClock: rect, cornerRadius: rect.height * 0.25).cgPath
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for layer in [self.track, self.gradient, self.mask_] { layer.frame = self.bounds }
        self.track.path = path
        self.mask_.path = path
        CATransaction.commit()
    }

    private func update() {
        self.isHidden = (self.fraction == nil)
        guard let fraction = self.fraction else { return }

        let colors: [UIColor]
        switch fraction {
        case ..<0.2: colors = [Prism.rose, Prism.amber]
        case ..<0.45: colors = [Prism.amber, Prism.green]
        default: colors = [Prism.violet, Prism.cyan, Prism.green]
        }
        self.gradient.colors = colors.map(\.cgColor)

        let end = max(0.02, min(1, fraction))
        self.mask_.strokeEnd = end
        guard !UIAccessibility.isReduceMotionEnabled else { return }
        let draw = CABasicAnimation(keyPath: "strokeEnd")
        draw.fromValue = 0
        draw.toValue = end
        draw.duration = 0.9
        draw.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
        self.mask_.add(draw, forKey: "draw")
    }
}

private extension UIBezierPath {
    /// Rounded rectangle drawn clockwise from the middle of its top edge.
    convenience init(prismClock rect: CGRect, cornerRadius r: CGFloat) {
        self.init()
        self.move(to: CGPoint(x: rect.midX, y: rect.minY))
        self.addArc(withCenter: CGPoint(x: rect.maxX - r, y: rect.minY + r), radius: r, startAngle: -.pi / 2, endAngle: 0, clockwise: true)
        self.addArc(withCenter: CGPoint(x: rect.maxX - r, y: rect.maxY - r), radius: r, startAngle: 0, endAngle: .pi / 2, clockwise: true)
        self.addArc(withCenter: CGPoint(x: rect.minX + r, y: rect.maxY - r), radius: r, startAngle: .pi / 2, endAngle: .pi, clockwise: true)
        self.addArc(withCenter: CGPoint(x: rect.minX + r, y: rect.minY + r), radius: r, startAngle: .pi, endAngle: .pi * 1.5, clockwise: true)
        self.close()
    }
}

extension InstalledApp {
    /// Share of the signature's life that is left, from 1 (just signed) to 0 (expired).
    var signatureFraction: CGFloat {
        let life = self.expirationDate.timeIntervalSince(self.refreshedDate)
        guard life > 0 else { return 0 }
        return CGFloat(max(0, min(1, self.expirationDate.timeIntervalSinceNow / life)))
    }
}
