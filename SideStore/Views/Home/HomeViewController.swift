//
//  HomeViewController.swift
//  Ianvil
//

import SwiftUI
import UIKit

/// First tab. Draws its own header, so the navigation bar only shows on pushed screens.
final class HomeViewController: UIHostingController<AnyView> {
    init(actions: HomeActions) {
        super.init(rootView: AnyView(EmptyView()))

        var actions = actions
        actions.openNews = { [weak self] item in
            guard let self else { return }
            if let url = item.externalURL {
                self.openWebURL(url, preferredTintColor: item.tintColor)
            } else if let app = item.storeApp {
                self.navigationController?.pushViewController(AppViewController.makeAppViewController(app: app), animated: true)
            }
        }
        actions.enableJIT = { [weak self] in self?.enableJIT(for: $0) }
        self.rootView = AnyView(HomeView(actions: actions).environment(\.managedObjectContext, DatabaseManager.shared.viewContext))
        self.title = NSLocalizedString("Home", comment: "")
        self.navigationItem.largeTitleDisplayMode = .never
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidLoad() {
        super.viewDidLoad()
        self.view.backgroundColor = .altBackground
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        self.navigationController?.setNavigationBarHidden(true, animated: animated)
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        // Only for a pushed screen: on a tab change the bar would flash over the old tab.
        guard self.navigationController?.topViewController !== self else { return }
        self.navigationController?.setNavigationBarHidden(false, animated: animated)
    }
}
