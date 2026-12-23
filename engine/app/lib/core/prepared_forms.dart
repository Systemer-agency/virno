import 'dart:math';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'json.dart';
import 'rpc/rpc_exception.dart';

/// What a prepared form is a form of.
enum PreparedFormKind {
  /// A new document (`/documents/new/<type>?draft=<key>`).
  document,

  /// A new catalog item (`/catalogs/<type>/new?draft=<key>`).
  catalogItem,

  /// Unsaved report settings that the report screen opens with
  /// (`/reports/<code>?draft=<key>`). The report builder takes
  /// `{spec, from?, to?, org?}`, as built by the assistant.
  reportSettings,
}

/// What became of a form opened with an initial body ([PreparedForms]): the
/// caller that put the body learns it through its [PreparedFormListener].
///
/// The order is: [PreparedFormOpened] or [PreparedFormRefused] once; then
/// any number of [PreparedFormSaved]; then [PreparedFormClosed] once.
sealed class PreparedFormOutcome {
  const PreparedFormOutcome();
}

/// The form is open with the body as the server returned it: a document after
/// `doc.recalculate` (its sums, field states and warnings), an item after the
/// card took it. [notAccepted] lists what the form did not take from the body,
/// each line written for the user (the server's messages, or the fields the
/// type does not have); it is empty if the form took everything.
final class PreparedFormOpened extends PreparedFormOutcome {
  const PreparedFormOpened({required this.body, this.notAccepted = const []});

  final JsonMap body;
  final List<String> notAccepted;
}

/// The form did not open with the body; [reason] says why (the body is of
/// another type, the server rejected the type, the key is gone). The user sees
/// the same reason, and an ordinary empty form may appear instead.
final class PreparedFormRefused extends PreparedFormOutcome {
  const PreparedFormRefused(this.reason);

  final String reason;
}

/// The user saved the form ([posted] if they also posted the document): [body]
/// is what the server saved, and [id] is the saved object.
final class PreparedFormSaved extends PreparedFormOutcome {
  const PreparedFormSaved({
    required this.body,
    required this.id,
    this.posted = false,
  });

  final JsonMap body;
  final String? id;
  final bool posted;
}

/// The form is closed. [saved] says it was saved at least once before;
/// otherwise it was closed without saving.
final class PreparedFormClosed extends PreparedFormOutcome {
  const PreparedFormClosed({required this.saved});

  final bool saved;
}

typedef PreparedFormListener = void Function(PreparedFormOutcome outcome);

/// One form opened with an initial body. The form reports what becomes of it
/// ([report]) until it closes ([close]). A form that hands over to the page of
/// the saved object (the address a new object gets with its first save) passes
/// the session on, and that page reports and closes it.
class PreparedFormSession {
  PreparedFormSession._(this.key, this.kind, this.type, this.body, this._on);

  /// The one-time key of the address (`?draft=<key>`).
  final String key;
  final PreparedFormKind kind;

  /// The type of the document or catalog.
  final String type;

  /// The initial body as it was put.
  final JsonMap body;

  final PreparedFormListener? _on;

  bool _opened = false;
  bool _closed = false;

  /// The form was saved at least once.
  bool get saved => _saved;
  bool _saved = false;

  bool get closed => _closed;

  /// Tells the caller [outcome]. Nothing is sent after [close], and the first
  /// outcome ([PreparedFormOpened] or [PreparedFormRefused]) is sent only once.
  void report(PreparedFormOutcome outcome) {
    if (_closed) return;
    switch (outcome) {
      case PreparedFormOpened() || PreparedFormRefused():
        if (_opened) return;
        _opened = true;
      case PreparedFormSaved():
        _saved = true;
      case PreparedFormClosed():
        _closed = true;
    }
    final on = _on;
    if (on == null) return;
    try {
      on(outcome);
    } on Object {
      // A failure in the caller is not the form's problem: the form carries on.
    }
  }

  /// The form is gone: [PreparedFormClosed] once.
  void close() => report(PreparedFormClosed(saved: _saved));
}

/// The initial bodies of new forms, kept only in the client's memory, not in
/// the address or in browser storage: a page reload forgets them, and the form
/// opens empty, like an ordinary new one.
///
/// [put] stores a body under a new one-time key. The form at the address with
/// that key takes it ([claim]) once. A second form at the same address (reached
/// through the browser history after the first was saved) gets nothing and
/// opens empty.
class PreparedForms {
  PreparedForms({Random? random}) : _random = random ?? Random.secure();

  final Random _random;
  final _waiting = <String, PreparedFormSession>{};

  /// Keeps [body] of a new [kind] of [type] under a new key and returns the
  /// key; [onOutcome] hears what becomes of the form.
  String put(
    PreparedFormKind kind,
    String type,
    JsonMap body, {
    PreparedFormListener? onOutcome,
  }) {
    final key = _newKey();
    _waiting[key] = PreparedFormSession._(
      key,
      kind,
      type,
      deepCopyMap(body),
      onOutcome,
    );
    return key;
  }

  /// Takes and removes the body under [key] for a form of [kind]; `null` if
  /// there is no such key (after a reload, a key already taken, an address
  /// typed by hand).
  PreparedFormSession? claim(String key, PreparedFormKind kind) {
    final session = _waiting[key];
    if (session == null || session.kind != kind) return null;
    _waiting.remove(key);
    return session;
  }

  /// A key nobody will claim (the navigation to the form failed): its
  /// body is dropped and [reason] reported.
  void drop(String key, String reason) =>
      _waiting.remove(key)?.report(PreparedFormRefused(reason));

  /// Called when the window starts another session (`core/session_epoch.dart`).
  /// An unclaimed body belongs to the previous user: its address with the key
  /// may remain in the browser history, and the next user's «Назад» must not
  /// open a form with it. Every body is dropped and [reason] reported.
  void dropAll(String reason) {
    for (final key in List.of(_waiting.keys)) {
      drop(key, reason);
    }
  }

  String _newKey() {
    const alphabet = 'abcdefghijkmnpqrstuvwxyz23456789';
    while (true) {
      final key = String.fromCharCodes([
        for (var i = 0; i < 12; i++)
          alphabet.codeUnitAt(_random.nextInt(alphabet.length)),
      ]);
      if (!_waiting.containsKey(key)) return key;
    }
  }
}

/// Whether the body is kept for «Повторити» after a failure while a form with
/// an initial body opens: the server could not answer (a network error, a
/// timeout, a server failure such as HTTP 5xx or an internal error, a busy
/// server), rather than rejected the body or its type. A form that keeps the
/// body shows the error with «Повторити» and opens with the same body again;
/// until then it tells the caller that put the body nothing.
bool keepsPreparedBody(Object error) =>
    error is RpcException &&
    (error.isTransport ||
        error.isBusy ||
        error.code == RpcErrorCode.internalError);

/// The initial bodies of this client ([PreparedForms]).
final preparedFormsProvider = Provider<PreparedForms>((ref) => PreparedForms());
