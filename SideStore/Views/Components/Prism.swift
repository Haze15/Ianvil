//
//  Prism.swift
//  Ianvil
//
//  Multicolour spectrum shared by the UIKit and SwiftUI screens.
//  Colours come from Prism Download Manager (MIT, FortoGraphy).
//

import SwiftUI
import UIKit

enum Prism {
    static let violet = UIColor(red: 0.545, green: 0.482, blue: 1.000, alpha: 1)
    static let blue = UIColor(red: 0.275, green: 0.659, blue: 1.000, alpha: 1)
    static let cyan = UIColor(red: 0.184, green: 0.796, blue: 0.902, alpha: 1)
    static let teal = UIColor(red: 0.180, green: 0.827, blue: 0.663, alpha: 1)
    static let green = UIColor(red: 0.478, green: 0.839, blue: 0.416, alpha: 1)
    static let amber = UIColor(red: 0.949, green: 0.757, blue: 0.306, alpha: 1)
    static let rose = UIColor(red: 1.000, green: 0.498, blue: 0.561, alpha: 1)

    static let spectrum = [violet, blue, cyan, teal, green, amber, rose]
    static let gradientColors = [violet, UIColor(red: 0.365, green: 0.576, blue: 1, alpha: 1), cyan, green, amber]

    /// One accent per tab, in tab order: News, Sources, Browse, My Apps, Settings.
    static let tabs = [blue, green, violet, amber, rose]

    static func color(_ index: Int) -> UIColor { spectrum[index % spectrum.count] }

    static let gradient = LinearGradient(colors: gradientColors.map { Color(uiColor: $0) }, startPoint: .leading, endPoint: .trailing)

    /// Button background: spectrum when enabled, grey when not.
    static func fill(_ enabled: Bool) -> AnyShapeStyle {
        enabled ? AnyShapeStyle(gradient) : AnyShapeStyle(Color.gray.opacity(0.4))
    }
}

// MARK: - UIKit

/// Left-to-right gradient, placed behind the content of a button or bar.
final class PrismGradientView: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }

    var colors: [UIColor] = Prism.gradientColors {
        didSet { self.update() }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        self.isUserInteractionEnabled = false
        self.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        // A configured button adds its title below this view; the title must stay visible.
        self.layer.zPosition = -1
        self.update()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    private func update() {
        guard let gradient = self.layer as? CAGradientLayer else { return }
        gradient.startPoint = CGPoint(x: 0, y: 0.5)
        gradient.endPoint = CGPoint(x: 1, y: 0.5)
        gradient.colors = self.colors.map(\.cgColor)
    }
}

/// Near-black canvas with three soft pools of light.
final class PrismBackgroundView: UIView {
    private struct Pool {
        let color: UIColor
        let alpha: CGFloat
        let center: CGPoint
        let radius: CGSize
    }

    private let pools: [(Pool, CAGradientLayer)]

    init(accent: UIColor = Prism.violet) {
        self.pools = [
            Pool(color: accent, alpha: 0.34, center: CGPoint(x: 0.1, y: 0), radius: CGSize(width: 1.0, height: 0.42)),
            Pool(color: Prism.cyan, alpha: 0.17, center: CGPoint(x: 0, y: 0.95), radius: CGSize(width: 0.9, height: 0.38)),
            Pool(color: Prism.rose, alpha: 0.14, center: CGPoint(x: 1, y: 0.72), radius: CGSize(width: 0.8, height: 0.34))
        ].map { ($0, CAGradientLayer()) }

        super.init(frame: .zero)

        self.isUserInteractionEnabled = false
        self.accessibilityElementsHidden = true
        self.backgroundColor = .altBackground

        for (pool, layer) in self.pools {
            layer.type = .radial
            layer.colors = [pool.color.withAlphaComponent(pool.alpha).cgColor, pool.color.withAlphaComponent(0).cgColor]
            layer.startPoint = pool.center
            layer.endPoint = CGPoint(x: pool.center.x + pool.radius.width, y: pool.center.y + pool.radius.height)
            self.layer.addSublayer(layer)
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard self.window != nil, !UIAccessibility.isReduceMotionEnabled else { return }

        // Runs in the render server: no work for the app while the pools drift.
        for (index, (pool, layer)) in self.pools.enumerated() {
            let drift = CGPoint(x: index == 1 ? 0.35 : -0.3, y: index == 0 ? 0.1 : -0.14)
            let radius = CGPoint(x: pool.center.x + pool.radius.width, y: pool.center.y + pool.radius.height)
            for (keyPath, point) in [("startPoint", pool.center), ("endPoint", radius)] {
                let animation = CABasicAnimation(keyPath: keyPath)
                animation.fromValue = point
                animation.toValue = CGPoint(x: point.x + drift.x, y: point.y + drift.y)
                animation.duration = 9 + Double(index) * 2.5
                animation.autoreverses = true
                animation.repeatCount = .infinity
                animation.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                animation.isRemovedOnCompletion = false
                layer.add(animation, forKey: keyPath)
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        self.pools.forEach { $0.1.frame = self.bounds }
        CATransaction.commit()
    }
}

extension UIView {
    /// Puts the Prism canvas behind the content. In a scroll view it stays still while the content scrolls.
    func addPrismBackground(accent: UIColor = Prism.violet) {
        let background = PrismBackgroundView(accent: accent)
        background.translatesAutoresizingMaskIntoConstraints = false
        // Cells and the collection view's own backgroundView stay above it, whatever the subview order.
        background.layer.zPosition = -1000
        self.insertSubview(background, at: 0)
        self.backgroundColor = .altBackground

        let guide = (self as? UIScrollView)?.frameLayoutGuide
        NSLayoutConstraint.activate([
            background.topAnchor.constraint(equalTo: guide?.topAnchor ?? self.topAnchor),
            background.bottomAnchor.constraint(equalTo: guide?.bottomAnchor ?? self.bottomAnchor),
            background.leadingAnchor.constraint(equalTo: guide?.leadingAnchor ?? self.leadingAnchor),
            background.trailingAnchor.constraint(equalTo: guide?.trailingAnchor ?? self.trailingAnchor)
        ])
    }
}

extension UIColor {
    /// The next colour along the spectrum, used as the far end of a one-colour button's gradient.
    var prismNeighbour: UIColor {
        var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0, alpha: CGFloat = 0
        guard self.getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha) else { return self }
        return UIColor(hue: (hue + 0.92).truncatingRemainder(dividingBy: 1), saturation: saturation, brightness: brightness, alpha: alpha)
    }
}

// MARK: - SwiftUI

struct PrismBackground: UIViewRepresentable {
    var accent: UIColor = Prism.violet

    func makeUIView(context: Context) -> PrismBackgroundView { PrismBackgroundView(accent: self.accent) }
    func updateUIView(_ view: PrismBackgroundView, context: Context) {}
}

/// App icon with a spectrum halo, used by the splash and onboarding screens.
struct PrismLogo: View {
    var size: CGFloat
    @State private var isBreathing = false

    var body: some View {
        Image(uiImage: UIImage(named: "AppIcon") ?? UIImage(named: "AppIcon60x60") ?? UIImage(systemName: "app.fill")!)
            .resizable()
            .aspectRatio(contentMode: .fit)
            .frame(width: self.size, height: self.size)
            .cornerRadius(self.size * 0.23)
            .background(
                AngularGradient(colors: (Prism.spectrum + [Prism.violet]).map { Color(uiColor: $0) }, center: .center)
                    .frame(width: self.size * 1.2, height: self.size * 1.2)
                    .clipShape(Circle())
                    .blur(radius: self.size * 0.26)
                    .opacity(self.isBreathing ? 0.9 : 0.55)
            )
            .animation(.easeInOut(duration: 1.8).repeatForever(autoreverses: true), value: self.isBreathing)
            .onAppear { self.isBreathing = true }
    }
}
