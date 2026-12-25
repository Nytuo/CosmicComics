import UIKit
import WidgetKit

/// Hands what the widget shows over to it. The app writes it in its own
/// folder, which widgets cannot read: only a shared one is open to both.
@objc(CosmicWidgetBridge)
final class WidgetBridge: NSObject {
  private static let group = "group.fr.nytuo.cosmiccomics"

  @objc static func start() {
    NotificationCenter.default.addObserver(
      forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main
    ) { _ in share() }
    LaunchLinks.start()
  }

  private static func share() {
    let files = FileManager.default
    guard
      let shared = files.containerURL(forSecurityApplicationGroupIdentifier: group),
      let support = files.urls(for: .applicationSupportDirectory, in: .userDomainMask).first,
      let app = Bundle.main.bundleIdentifier
    else { return }
    let from = support.appendingPathComponent(app).appendingPathComponent("widget")
    let to = shared.appendingPathComponent("widget")
    guard files.fileExists(atPath: from.path) else { return }
    try? files.removeItem(at: to)
    try? files.copyItem(at: from, to: to)
    WidgetCenter.shared.reloadAllTimelines()
  }
}

/// Opens what the app was started for: a book of the widget or a file. The
/// window library (tao) only hears of links once it runs, and drops the one
/// that started it. So that one is kept, then given to it again.
private enum LaunchLinks {
  private static var waiting: Set<UIOpenURLContext> = []

  static func start() {
    let center = NotificationCenter.default
    center.addObserver(
      forName: UIApplication.didFinishLaunchingNotification, object: nil, queue: nil
    ) { _ in listen() }
    center.addObserver(
      forName: UIScene.didActivateNotification, object: nil, queue: .main
    ) { note in
      guard let scene = note.object as? UIScene, !waiting.isEmpty else { return }
      let links = waiting
      waiting = []
      scene.delegate?.scene?(scene, openURLContexts: links)
    }
  }

  /// Reads the links iOS gives with the scene, on their way to the library.
  private static func listen() {
    typealias Connect = @convention(c) (
      AnyObject, Selector, UIScene, UISceneSession, UIScene.ConnectionOptions
    ) -> Void
    let name = #selector(UISceneDelegate.scene(_:willConnectTo:options:))
    guard let library = NSClassFromString("TaoSceneDelegate"),
      let method = class_getInstanceMethod(library, name)
    else { return }
    let original = unsafeBitCast(method_getImplementation(method), to: Connect.self)
    let reading: @convention(block) (
      AnyObject, UIScene, UISceneSession, UIScene.ConnectionOptions
    ) -> Void = { target, scene, session, options in
      waiting.formUnion(options.urlContexts)
      original(target, name, scene, session, options)
    }
    method_setImplementation(method, imp_implementationWithBlock(reading))
  }
}
