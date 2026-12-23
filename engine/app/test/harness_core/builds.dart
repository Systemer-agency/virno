// Counts widget builds from a given moment on, to answer «what does a response
// of the server build anew» (for example, a whole document form rebuilt on
// every response that came after that moment).
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// Counts the builds of the widgets that [matches] accepts, from its creation
/// on, through `debugOnRebuildDirtyWidget` (every build of an element: a new
/// one, a `setState`, a dependency, a new widget from the parent). It stops
/// when the test ends (`addTearDown`) or at [stop]; a watch created while
/// another one is running calls that one too.
class BuildWatch {
  BuildWatch(this._matches) {
    _previous = debugOnRebuildDirtyWidget;
    debugOnRebuildDirtyWidget = _onBuild;
    addTearDown(stop);
  }

  final bool Function(Widget widget) _matches;
  RebuildDirtyWidgetCallback? _previous;
  bool _stopped = false;

  /// The builds counted so far.
  int get count => _count;
  int _count = 0;

  void _onBuild(Element element, bool builtOnce) {
    _previous?.call(element, builtOnce);
    if (!_stopped && _matches(element.widget)) _count++;
  }

  /// Stops counting; [count] keeps what was counted.
  void stop() {
    if (_stopped) return;
    _stopped = true;
    if (debugOnRebuildDirtyWidget == _onBuild) {
      debugOnRebuildDirtyWidget = _previous;
    }
  }
}
