/// Desktop: nothing to guard (see `unload_guard.dart`).
class UnloadGuard {
  /// Whether the guard is armed; on the desktop it only remembers the flag.
  bool active = false;

  void dispose() => active = false;
}
