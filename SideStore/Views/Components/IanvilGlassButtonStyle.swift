//
//  IanvilGlassButtonStyle.swift
//  Ianvil
//
//  Drop-in replacement for .bordered / .borderedProminent that renders as
//  Liquid Glass on iOS 26+, and falls back to the stock bordered look on
//  earlier iOS so the app keeps its iOS 15 deployment target.
//

import SwiftUI

struct IanvilGlassButtonStyle: ButtonStyle {
    var prominent: Bool

    func makeBody(configuration: Configuration) -> some View {
        if #available(iOS 26.0, *) {
            configuration.label
                .padding(.horizontal, prominent ? 18 : 14)
                .padding(.vertical, 8)
                .glassEffect(
                    prominent ? .regular.tint(Color("Primary")).interactive() : .regular.interactive(),
                    in: .capsule
                )
                .opacity(configuration.isPressed ? 0.7 : 1)
        } else {
            configuration.label
                .buttonStyle(prominent ? .borderedProminent : .bordered)
        }
    }
}
