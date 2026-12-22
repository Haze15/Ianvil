//
//  SplashView.swift
//  SideStore
//
//  Created by Magesh K on 14/8/26.
//  Copyright © 2026 SideStore. All rights reserved.
//

import SwiftUI

@MainActor
final class SplashViewModel: ObservableObject {
    @Published var status: String = ""

    func updateStatus(_ text: String) {
        status = text
    }
}

struct SplashView: View {
    @ObservedObject var viewModel: SplashViewModel

    var body: some View {
        ZStack {
            #if !os(tvOS)
                PrismBackground()
                    .ignoresSafeArea()
            #else
                Color.black
                    .ignoresSafeArea()
            #endif

            VStack(spacing: 16) {
                Spacer()

                PrismLogo(size: 104)

                Text(Bundle.main.infoDictionary?["CFBundleDisplayName"] as? String ?? "Ianvil")
                    .font(.system(size: 24, weight: .bold))
                    .foregroundColor(.primary)

                Spacer()

                if !viewModel.status.isEmpty {
                    Text(viewModel.status)
                        .font(.system(size: 14))
                        .foregroundColor(.secondary)
                        .transition(.opacity)
                }
            }
            .padding(.bottom, 48)
        }
    }
}
