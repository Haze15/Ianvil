//
//  HomeView.swift
//  Ianvil
//

import CoreData
import SwiftUI

struct HomeActions {
    var installIPA: () -> Void = {}
    var refreshAll: () -> Void = {}
    var addSource: () -> Void = {}
    var enableJIT: (InstalledApp) -> Void = { _ in }
    var showApps: () -> Void = {}
    var signIn: () -> Void = {}
    var openNews: (NewsItem) -> Void = { _ in }
}

struct HomeView: View {
    let actions: HomeActions

    @SwiftUI.FetchRequest private var apps: FetchedResults<InstalledApp>
    @SwiftUI.FetchRequest private var news: FetchedResults<NewsItem>
    @SwiftUI.FetchRequest private var accounts: FetchedResults<Account>
    @State private var isShown = false

    init(actions: HomeActions) {
        self.actions = actions

        let apps = InstalledApp.activeAppsFetchRequest()
        apps.sortDescriptors = [NSSortDescriptor(keyPath: \InstalledApp.expirationDate, ascending: true)]
        self._apps = SwiftUI.FetchRequest(fetchRequest: apps, animation: .spring())
        self._news = SwiftUI.FetchRequest(fetchRequest: NewsItem.sortedFetchRequest(for: nil), animation: .spring())

        let accounts = NSFetchRequest<Account>(entityName: "Account")
        accounts.sortDescriptors = []
        accounts.predicate = NSPredicate(format: "%K == YES", #keyPath(Account.isActiveAccount))
        self._accounts = SwiftUI.FetchRequest(fetchRequest: accounts)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                self.hero.rise(0, self.isShown)
                if self.accounts.isEmpty { self.signIn.rise(1, self.isShown) }
                self.quickActions.rise(2, self.isShown)
                self.myApps.rise(3, self.isShown)
                if !self.news.isEmpty { self.announcements }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .frame(maxWidth: 700)
            .frame(maxWidth: .infinity)
        }
        .background(PrismBackground(accent: Prism.blue).ignoresSafeArea())
        .onAppear { self.isShown = true }
        .onDisappear { self.isShown = false }
    }

    // MARK: Hero

    private var hero: some View {
        VStack(alignment: .leading, spacing: 22) {
            HStack(spacing: 22) {
                PrismLogo(size: 76)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(self.greeting)
                        .font(.subheadline)
                        .foregroundColor(.secondary)
                    Text("Ianvil")
                        .font(.system(size: 42, weight: .bold, design: .rounded))
                        .foregroundStyle(Prism.gradient)
                        .accessibilityAddTraits(.isHeader)
                }
            }
            .padding(.leading, 10)

            if let next = self.apps.first {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Text(next.expirationDate > Date() ? "First app expires" : "First app expired")
                            .foregroundColor(.secondary)
                        Spacer()
                        Text(next.expirationDate.formatted(.relative(presentation: .numeric)))
                            .fontWeight(.semibold)
                    }
                    .font(.subheadline)
                    SpectrumBar(fraction: self.isShown ? next.signatureFraction : 0)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding(20)
        .prismCard(tint: Prism.violet)
    }

    private var greeting: String {
        let hello: String
        switch Calendar.current.component(.hour, from: Date()) {
        case 5..<12: hello = NSLocalizedString("Good morning", comment: "")
        case 12..<18: hello = NSLocalizedString("Good afternoon", comment: "")
        default: hello = NSLocalizedString("Good evening", comment: "")
        }
        guard let name = self.accounts.first?.firstName, !name.isEmpty else { return hello }
        return "\(hello), \(name)"
    }

    private var signIn: some View {
        SwiftUI.Button(action: self.actions.signIn) {
            HStack(spacing: 14) {
                Image(systemName: "person.crop.circle.badge.plus")
                    .font(.title2)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Sign in with your Apple ID").font(.headline)
                    Text("Needed to install and refresh apps").font(.subheadline)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.footnote.weight(.bold))
            }
            .foregroundColor(.black)
            .padding(18)
            .background(Prism.gradient, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        }
        .buttonStyle(PressStyle())
    }

    // MARK: Actions

    private var quickActions: some View {
        HStack(spacing: 12) {
            QuickAction(title: "Install IPA", symbol: "square.and.arrow.down.fill", color: Prism.blue, action: self.actions.installIPA)
            QuickAction(title: "Refresh all", symbol: "arrow.triangle.2.circlepath", color: Prism.amber, action: self.actions.refreshAll)
            QuickAction(title: "Add source", symbol: "plus.square.on.square", color: Prism.green, action: self.actions.addSource)
            Menu {
                Section("Enable JIT") {
                    if self.jitApps.isEmpty { Text("Install an app first") }
                    ForEach(self.jitApps, id: \.objectID) { app in
                        SwiftUI.Button(app.name) { self.actions.enableJIT(app) }
                    }
                }
            } label: {
                QuickActionLabel(title: "JIT", symbol: "bolt.fill", color: Prism.violet)
            }
            .accessibilityLabel("Enable JIT")
        }
    }

    private var jitApps: [InstalledApp] {
        self.apps.filter { $0.bundleIdentifier != StoreApp.altstoreAppID }
    }

    // MARK: Apps

    private var myApps: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .firstTextBaseline) {
                SectionTitle("My Apps")
                Spacer()
                SwiftUI.Button("See all", action: self.actions.showApps)
                    .foregroundColor(Color(uiColor: Prism.amber))
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 14) {
                    ForEach(self.apps, id: \.objectID) { app in
                        AppTile(app: app, isShown: self.isShown)
                    }
                }
                .padding(.horizontal, 20)
            }
            .padding(.horizontal, -20)
        }
    }

    // MARK: Announcements

    private var announcements: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionTitle("Announcements").rise(4, self.isShown)
            ForEach(Array(self.news.prefix(10).enumerated()), id: \.element.objectID) { index, item in
                NewsCard(item: item) { self.actions.openNews(item) }
                    .rise(5 + index, self.isShown)
                    .scrollFade()
            }
        }
    }
}

// MARK: - Pieces

private struct SectionTitle: View {
    let title: LocalizedStringKey
    init(_ title: LocalizedStringKey) { self.title = title }

    var body: some View {
        Text(self.title)
            .font(.title2.bold())
            .accessibilityAddTraits(.isHeader)
    }
}

private struct QuickAction: View {
    let title: LocalizedStringKey
    let symbol: String
    let color: UIColor
    let action: () -> Void
    @State private var taps = 0

    var body: some View {
        SwiftUI.Button {
            self.taps += 1
            self.action()
        } label: {
            QuickActionLabel(title: self.title, symbol: self.symbol, color: self.color, taps: self.taps)
        }
        .buttonStyle(PressStyle())
    }
}

private struct QuickActionLabel: View {
    let title: LocalizedStringKey
    let symbol: String
    let color: UIColor
    var taps = 0

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: self.symbol)
                .font(.title2.weight(.semibold))
                .foregroundColor(Color(uiColor: self.color))
                .bounce(on: self.taps)
                .frame(height: 30)
            Text(self.title)
                .font(.footnote.weight(.medium))
                .foregroundColor(.primary)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 18)
        .padding(.horizontal, 6)
        .contentShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .ianvilGlass(in: RoundedRectangle(cornerRadius: 24, style: .continuous), interactive: true)
    }
}

private struct AppTile: View {
    @ObservedObject var app: InstalledApp
    let isShown: Bool
    @State private var icon: UIImage?

    var body: some View {
        SwiftUI.Button { UIApplication.shared.open(self.app.openAppURL) } label: {
            VStack(spacing: 10) {
                Group {
                    if let icon = self.icon {
                        Image(uiImage: icon).resizable().scaledToFill()
                    } else {
                        Color.white.opacity(0.08)
                    }
                }
                .frame(width: 62, height: 62)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                .padding(6)
                .overlay(ExpiryRing(fraction: self.isShown ? self.app.signatureFraction : nil))

                VStack(spacing: 2) {
                    Text(self.app.name)
                        .font(.subheadline.weight(.semibold))
                        .foregroundColor(.primary)
                    Text(self.app.expirationDate > Date() ? self.app.expirationDate.formatted(.relative(presentation: .numeric)) : NSLocalizedString("Expired", comment: ""))
                        .font(.caption)
                        .foregroundColor(.secondary)
                }
                .lineLimit(1)
            }
            .frame(width: 100)
            .padding(.vertical, 16)
            .prismCard(tint: self.app.storeApp?.tintColor ?? Prism.blue)
        }
        .buttonStyle(PressStyle())
        .accessibilityElement(children: .combine)
        .task(id: self.app.bundleIdentifier) { self.icon = try? await self.app.loadIcon() }
    }
}

private struct ExpiryRing: UIViewRepresentable {
    let fraction: CGFloat?

    func makeUIView(context: Context) -> ExpiryRingView { ExpiryRingView() }
    func updateUIView(_ view: ExpiryRingView, context: Context) { view.fraction = self.fraction }
}

private struct NewsCard: View {
    @ObservedObject var item: NewsItem
    let action: () -> Void

    private var isLink: Bool { self.item.externalURL != nil || self.item.storeApp != nil }

    var body: some View {
        if self.isLink {
            SwiftUI.Button(action: self.action) { self.card }.buttonStyle(PressStyle())
        } else {
            self.card
        }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(self.item.date.formatted(date: .abbreviated, time: .omitted))
                    .font(.caption.weight(.semibold))
                    .foregroundColor(Color(uiColor: self.item.tintColor))
                Spacer()
                if self.isLink {
                    Image(systemName: "arrow.up.right")
                        .font(.caption.weight(.bold))
                        .foregroundColor(.secondary)
                }
            }
            Text(self.item.title)
                .font(.headline)
                .foregroundColor(.primary)
            Text(self.item.caption)
                .font(.subheadline)
                .foregroundColor(.secondary)
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(18)
        .prismCard(tint: self.item.tintColor)
        .accessibilityElement(children: .combine)
    }
}

/// Spectrum revealed from the left as the bar fills.
private struct SpectrumBar: View {
    let fraction: CGFloat

    var body: some View {
        GeometryReader { geometry in
            Capsule().fill(Color.white.opacity(0.1))
            Prism.gradient
                .mask(alignment: .leading) {
                    Capsule().frame(width: geometry.size.width * max(0.03, self.fraction))
                }
        }
        .frame(height: 8)
        .animation(.spring(response: 0.9, dampingFraction: 0.85).delay(0.25), value: self.fraction)
        .accessibilityHidden(true)
    }
}

private struct PressStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !self.reduceMotion ? 0.95 : 1)
            .animation(.spring(response: 0.3, dampingFraction: 0.6), value: configuration.isPressed)
    }
}

private struct Rise: ViewModifier {
    let index: Int
    let isShown: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .opacity(self.isShown ? 1 : 0)
            .offset(y: self.isShown || self.reduceMotion ? 0 : 36)
            .animation(.spring(response: 0.55, dampingFraction: 0.78).delay(Double(self.index) * 0.06), value: self.isShown)
    }
}

private extension View {
    func rise(_ index: Int, _ isShown: Bool) -> some View {
        self.modifier(Rise(index: index, isShown: isShown))
    }

    func prismCard(tint: UIColor) -> some View {
        let shape = RoundedRectangle(cornerRadius: 24, style: .continuous)
        let color = Color(uiColor: tint)
        return self
            .background(LinearGradient(colors: [color.opacity(0.22), color.opacity(0.07)], startPoint: .topLeading, endPoint: .bottomTrailing), in: shape)
            .background(Color.white.opacity(0.04), in: shape)
            .overlay(shape.strokeBorder(LinearGradient(colors: [color.opacity(0.55), .white.opacity(0.06)], startPoint: .topLeading, endPoint: .bottomTrailing)))
    }

    @ViewBuilder
    func bounce(on value: Int) -> some View {
        if #available(iOS 17.0, tvOS 17.0, *) {
            self.symbolEffect(.bounce, value: value)
        } else {
            self
        }
    }

    /// Cards shrink and fade a little as they leave the screen.
    @ViewBuilder
    func scrollFade() -> some View {
        if #available(iOS 17.0, tvOS 17.0, *) {
            self.scrollTransition { content, phase in
                content
                    .opacity(phase.isIdentity ? 1 : 0.35)
                    .scaleEffect(phase.isIdentity ? 1 : 0.94)
            }
        } else {
            self
        }
    }
}
