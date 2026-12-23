import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  /// The size of the window on every desktop (linux/runner, windows/runner).
  private static let initialSize = NSSize(width: 1440, height: 900)

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    self.contentViewController = flutterViewController
    placeOnScreen()

    RegisterGeneratedPlugins(registry: flutterViewController)

    super.awakeFromNib()
  }

  /// The initial size in the middle of the screen, or as much of it as the screen
  /// has between the menu bar and the Dock.
  private func placeOnScreen() {
    var frame = frameRect(forContentRect: NSRect(origin: .zero, size: Self.initialSize))
    if let visible = (self.screen ?? NSScreen.main)?.visibleFrame {
      frame.size.width = min(frame.width, visible.width)
      frame.size.height = min(frame.height, visible.height)
      frame.origin.x = visible.midX - frame.width / 2
      frame.origin.y = visible.midY - frame.height / 2
    }
    self.setFrame(frame, display: true)
  }
}
