import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'models/notification.dart';
import 'providers.dart';

/// Reloads the provider it is called in when the poll brings a change
/// ([changesProvider], `changes.since`) that [when] accepts. This is the one
/// way a list follows the changes made by other users and on other screens:
///
/// ```dart
/// final rows = FutureProvider.autoDispose((ref) {
///   reloadOnChanges(ref, (c) => c.isDocument);
///   return ref.watch(apiProvider).list();
/// });
/// ```
///
/// The provider rebuilds itself (`ref.invalidateSelf`): an `AsyncView` keeps
/// the old rows on the screen while the new ones load, and Riverpod drops a
/// stale answer.
///
/// A change of the roles ([ChangeNotification.isAccess]) reloads every such
/// provider regardless of [when]: the server answers each list according to the
/// caller's rights (the rows of the types the user may view, the
/// `availableActions` with the reason for a missing right, «Зміна прав під час
/// роботи»), so the screen follows the new roles without a page reload.
void reloadOnChanges(Ref ref, bool Function(ChangeNotification change) when) {
  ref.listen(changesProvider, (_, next) {
    final change = next.value;
    if (change != null && (change.isAccess || when(change))) {
      ref.invalidateSelf();
    }
  });
}

/// A screen that holds what the user typed (a document form, a catalog item
/// card), or that reports a colleague's change to a row it shows (a journal),
/// is not rebuilt by a provider when the poll brings a change. It hears here
/// each change that [when] accepts, and every change of the roles
/// ([ChangeNotification.isAccess], as in [reloadOnChanges]), and merges it
/// itself (keeps the edits, reads again what is unchanged, says who changed
/// what). Its data still load through their providers ([reloadOnChanges]); this
/// is the only other way a widget follows the poll.
void followChangesOnScreen(
  WidgetRef ref,
  bool Function(ChangeNotification change) when,
  void Function(ChangeNotification change) onChange,
) {
  ref.listen(changesProvider, (_, next) {
    final change = next.value;
    if (change != null && (change.isAccess || when(change))) onChange(change);
  });
}

/// Calls [follow] immediately on a polled change that [when] accepts (or a
/// change of the roles, as in [reloadOnChanges]), including the user's own
/// change, and opens a window of [delay]: the changes within it cause one more
/// call when it ends (which opens the next window). Use it instead of
/// [reloadOnChanges] for a provider that asks again by itself without
/// rebuilding: a conditional read whose `notModified` keeps what is shown
/// (`report.keyBalance.list` of «Головна»).
void followChanges(
  Ref ref,
  bool Function(ChangeNotification change) when,
  void Function() follow, {
  Duration delay = Duration.zero,
}) {
  Timer? window;
  var pending = false;
  void open() {
    if (delay <= Duration.zero) return;
    window = Timer(delay, () {
      window = null;
      if (!pending) return;
      pending = false;
      follow();
      open();
    });
  }

  ref.listen(changesProvider, (_, next) {
    final change = next.value;
    if (change == null || !(change.isAccess || when(change))) return;
    if (window != null) {
      pending = true;
      return;
    }
    follow();
    open();
  });
  ref.onDispose(() {
    window?.cancel();
    window = null;
  });
}
