import 'package:flutter/foundation.dart';

/// Allows one server call at a time. A document editor never overlaps a save, a
/// posting, a command and a reread of the same document, and its buttons stay
/// busy meanwhile. A wizard computes one step at a time and shows the last
/// computation's error above the step ([attempt], [error]) until the next try.
/// Screens run their actions through `ActionHost` / `runAction`; a model, or a
/// computation that is not an action, goes through a gate.
class CallGate {
  CallGate({this.onChange});

  /// Called when [running] turns on or off (a model notifies its listeners).
  final VoidCallback? onChange;

  bool _running = false;
  Object? _error;

  /// Whether a call is running now.
  bool get running => _running;

  /// The error of the last [attempt]; `null` once the next one starts or
  /// [clearError].
  Object? get error => _error;

  /// The user dismisses the error.
  void clearError() {
    if (_error == null) return;
    _error = null;
    onChange?.call();
  }

  /// [run] that keeps the error of [call] in [error] instead of throwing
  /// it: `null` when refused or failed.
  Future<T?> attempt<T>(Future<T> Function() call) async {
    if (_running) return null;
    _error = null;
    try {
      return await run(call);
    } on Object catch (e) {
      _error = e;
      onChange?.call();
      return null;
    }
  }

  /// Runs [call] unless another one is running, in which case it returns `null`
  /// immediately and calls nothing. [running] is on while [call] runs.
  Future<T?> run<T>(Future<T> Function() call) async {
    if (_running) return null;
    _running = true;
    onChange?.call();
    try {
      return await call();
    } finally {
      _running = false;
      onChange?.call();
    }
  }
}
