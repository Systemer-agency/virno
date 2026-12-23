import 'dart:async';

import 'package:flutter/foundation.dart';

/// A result computed from inputs the user keeps changing, such as the preview
/// of the report builder. A run starts [delay] after the last change
/// ([schedule]) and never overlaps the previous one (a change during a run
/// triggers another after it, with the inputs at that point). The last [result]
/// (or [error]) stays shown while the next run is in progress ([running]).
/// [inputs] returns the current inputs (the canonical spec): a run for the
/// inputs already shown is not repeated.
class LatestRun<T> extends ChangeNotifier {
  LatestRun({
    required this.delay,
    required this.inputs,
    required this.run,
    this.ready,
  });

  final Duration delay;
  final String Function() inputs;
  final Future<T> Function() run;

  /// Whether the inputs can be run at all (they need a source and a measure);
  /// `null` means always.
  final bool Function()? ready;

  T? _result;
  Object? _error;
  bool _running = false;
  bool _again = false;
  String? _shown;
  Timer? _timer;
  bool _disposed = false;

  /// The answer of the last successful run, kept while the next one runs.
  T? get result => _result;

  /// The error of the last run; `null` after a success.
  Object? get error => _error;

  /// A run is on its way.
  bool get running => _running;

  /// The inputs of the [result] or [error] shown.
  String? get shown => _shown;

  /// The inputs changed: a run after [delay] ([immediate] — at once), unless
  /// they are the ones shown (an [immediate] run happens anyway).
  void schedule({bool immediate = false}) {
    _timer?.cancel();
    if (!(ready?.call() ?? true)) return;
    if (!immediate && inputs() == _shown) return;
    if (immediate) {
      unawaited(_start());
    } else {
      _timer = Timer(delay, () => unawaited(_start()));
    }
  }

  Future<void> _start() async {
    _timer?.cancel();
    if (_disposed || !(ready?.call() ?? true)) return;
    if (_running) {
      _again = true;
      return;
    }
    final asked = inputs();
    _running = true;
    notifyListeners();
    try {
      final r = await run();
      if (_disposed) return;
      _result = r;
      _error = null;
    } on Object catch (e) {
      if (_disposed) return;
      _error = e;
    } finally {
      if (!_disposed) {
        _shown = asked;
        _running = false;
        notifyListeners();
      }
    }
    if (_again && !_disposed) {
      _again = false;
      if (inputs() != _shown) await _start();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    super.dispose();
  }
}
