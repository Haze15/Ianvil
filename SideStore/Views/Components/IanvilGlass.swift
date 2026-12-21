//
//  IanvilGlass.swift
//  Ianvil
//

import SwiftUI

extension View {
    /// Liquid Glass button on iOS 26+, stock bordered button on older systems.
    @ViewBuilder
    func ianvilButton(prominent: Bool = false) -> some View {
        if #available(iOS 26.0, tvOS 26.0, *) {
            if prominent {
                self.buttonStyle(.glassProminent)
            } else {
                self.buttonStyle(.glass)
            }
        } else if prominent {
            self.buttonStyle(.borderedProminent)
        } else {
            self.buttonStyle(.bordered)
        }
    }

    /// Liquid Glass surface on iOS 26+, blur material on older systems.
    @ViewBuilder
    func ianvilGlass<S: Shape>(in shape: S, interactive: Bool = false) -> some View {
        if #available(iOS 26.0, tvOS 26.0, *) {
            self.glassEffect(.regular.interactive(interactive), in: shape)
        } else {
            self.background(.ultraThinMaterial, in: shape)
        }
    }
}
