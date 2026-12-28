import 'package:flutter/foundation.dart';

import 'desk_panel.dart';

/// The native build has no frame: the page opens in the browser.
DeskPanel platformDeskPanel() => const _NoPanel();

class _NoPanel extends DeskPanel {
  const _NoPanel();

  @override
  bool get embeds => false;

  @override
  bool get alive => false;

  @override
  bool get shown => false;

  @override
  void open(
    String address,
    DeskPanelLook look, {
    required VoidCallback onLeft,
    required ValueChanged<Object?> onMessage,
  }) {}

  @override
  void show() {}

  @override
  void close() {}

  @override
  void hide() {}

  @override
  void wait() {}

  @override
  void warn(Uri page, {required VoidCallback onRetry}) {}

  @override
  void unwarn() {}

  @override
  void paint(DeskPanelLook look) {}

  @override
  void destroy() {}
}
