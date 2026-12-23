/// What a session of this window leaves behind, and when it goes.
///
/// A window serves one user in one database at a time, but its memory outlives
/// the session: the answers the providers keep, the calls and the refusals the
/// diagnostics remember (`ClientDiagnostics`, read by the screen context of the
/// modules and by a bug report) and the prepared forms nobody opened
/// (`PreparedForms`). Another user signing in to the same tab, another database
/// or a database reset starts a new **epoch** ([SessionEpoch.next], from
/// `reloadClientState`): what the previous one left is forgotten, and a late
/// answer to a call it made is not remembered for the new one
/// (`ClientDiagnostics.recordCall`).
///
/// «Вийти» forgets the calls and the refusals at once
/// (`ClientDiagnostics.newSession`, `AuthController.logout`). The answers the
/// providers keep go when the next session starts: nothing in the shell reads
/// them while the login screen is shown, and forgetting them earlier would only
/// ask the server again without a session.
library;

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'prepared_forms.dart';
import 'providers.dart';

/// The epoch of the client state, which grows with every new session of the
/// window (a login, another database, a database reset or restore).
final sessionEpochProvider = NotifierProvider<SessionEpoch, int>(
  SessionEpoch.new,
);

/// Why a prepared form of the previous session did not open.
const sessionChangedReason =
    'Сеанс змінився: форму, підготовлену в попередньому сеансі, не відкрито';

class SessionEpoch extends Notifier<int> {
  /// The answers kept for this session ([keepForSession]): how each one is
  /// let go.
  final _kept = <void Function()>{};

  @override
  int build() => 0;

  /// Starts a new session: the kept answers go (a provider nobody watches now
  /// is disposed, so the next one reads it anew, without the previous value;
  /// one on the screen loads again), the diagnostics forget the calls and
  /// refusals of the previous session, and the prepared forms nobody opened are
  /// dropped ([PreparedForms.dropAll]).
  void next() {
    final kept = List.of(_kept);
    _kept.clear();
    for (final release in kept) {
      release();
    }
    ref.read(clientDiagnosticsProvider).newSession();
    ref.read(preparedFormsProvider).dropAll(sessionChangedReason);
    state++;
  }

  void _keep(void Function() release) => _kept.add(release);

  void _drop(void Function() release) => _kept.remove(release);
}

/// Keeps the answer of the auto-disposed provider of [ref] for the session:
/// like a provider that is never disposed, it outlives the screens that read it
/// (the cards of «Головна», the status of the closing), but only until the next
/// session ([SessionEpoch.next]). A provider that is never disposed would show
/// the next user the previous user's answer while it loads again (`AsyncValue`
/// keeps it), and that answer may contain figures the next user has no right to
/// see.
///
/// ```dart
/// final balances = FutureProvider.autoDispose.family<…>((ref, key) {
///   keepForSession(ref);
///   reloadOnChanges(ref, dashboardChanged);
///   return …;
/// });
/// ```
void keepForSession(Ref ref) {
  final link = ref.keepAlive();
  final epoch = ref.read(sessionEpochProvider.notifier);
  void release() {
    // Watched now: it loads again for the new session. Watched only by a paused
    // reader (a page under another one): it loads again when the reader comes
    // back, not with the previous session's answer. Watched by nobody: it is
    // disposed (the invalidation drops the link too).
    ref.invalidateSelf(asReload: true);
    link.close();
  }

  epoch._keep(release);
  ref.onDispose(() => epoch._drop(release));
}
