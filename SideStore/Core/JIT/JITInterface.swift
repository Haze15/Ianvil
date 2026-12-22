//
//  JITInterface.swift
//  Ianvil
//

import UIKit

extension UIViewController {
    func enableJIT(for installedApp: InstalledApp) {
        AppManager.shared.enableJIT(for: installedApp) { result in
            guard case .failure(let error) = result else { return }
            DispatchQueue.main.async {
                ToastView(error: error, opensLog: true).show(in: self) // AppManager already logged it.
            }
        }
    }
}

extension JITScript {
    /// Choice of the script for one app, for apps that Ianvil does not know.
    @MainActor
    static func menu(for bundleID: String, appName: String) -> UIMenu {
        let current = self.choice(for: bundleID)
        func item(_ title: String, _ choice: Choice, subtitle: String? = nil) -> UIAction {
            let action = UIAction(title: title, state: current == choice ? .on : .off) { _ in
                self.setChoice(choice, for: bundleID)
            }
            if #available(iOS 16.0, tvOS 16.0, *) { action.subtitle = subtitle }
            return action
        }

        let none = NSLocalizedString("No Script", comment: "")
        let automatic = item(NSLocalizedString("Automatic", comment: ""), .automatic, subtitle: self.automatic(forAppNamed: appName)?.title ?? none)
        return UIMenu(title: NSLocalizedString("JIT Script", comment: ""), image: UIImage(systemName: "bolt.badge.automatic"),
                      children: [automatic] + self.allCases.map { item($0.title, .script($0)) } + [item(none, .none)])
    }
}
