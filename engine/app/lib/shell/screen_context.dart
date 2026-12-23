// What the screen shows now, for a client module that reads it: the page
// address, the object open on the page and the last failed call, plus a
// notification when this changes, so a module need not ask every second.
// Read-only, taken from providers the client already has: the router and the
// diagnostics of bug reports (`core/diagnostics/client_diagnostics.dart`). The
// core does not know who reads it.
import 'dart:convert';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../core/diagnostics/client_diagnostics.dart';
import '../core/json.dart';
import '../core/models/server_enums.g.dart';
import '../core/providers.dart';
import '../core/screen_edits.dart';
import '../core/validation/validation_errors.dart';
import 'router.dart';

/// The screen at one moment ([ScreenContextReader.read]).
final class ScreenContext {
  const ScreenContext({required this.location, this.object, this.lastError});

  /// The address of the page on top: `/documents/<id>`,
  /// `/reports/trial_balance?from=…`.
  final Uri location;

  /// The document, catalog item or report that the page shows; `null` if there
  /// is none (a journal, a section, the dashboard). It comes from the topmost
  /// page that has an object: when a page without one (the F1 help) is open
  /// over a form, this is the form underneath, while [location] is the address
  /// of the page on top.
  final ScreenObject? object;

  /// The last call to the server that failed, without the polling of the client
  /// and the refusals it keeps to itself (the preferences of the look); `null`:
  /// none since the start.
  final ScreenCallError? lastError;

  JsonMap toJson() => {
    'location': location.toString(),
    'object': ?object?.toJson(),
    'lastError': ?lastError?.toJson(),
  };
}

/// What kind of object a page shows.
enum ScreenObjectKind {
  /// A document form: [ScreenObject.type] is its type code.
  document,

  /// A catalog item card: [ScreenObject.type] is the catalog code.
  catalogItem,

  /// A report: [ScreenObject.type] is its code, and [ScreenObject.params] are
  /// the parameters it is generated with.
  report,
}

/// The object a page shows, as it is now.
final class ScreenObject {
  const ScreenObject({
    required this.kind,
    required this.type,
    this.id,
    this.title,
    this.params,
    this.body,
    this.unsaved = false,
  });

  final ScreenObjectKind kind;

  /// The type code: of a document type, a catalog or a report.
  final String type;

  /// The id of the document or catalog item. A new document has the id that
  /// `doc.new` gave its draft (`version` 0 in [body]); a new catalog item and a
  /// report have none.
  final String? id;

  /// What the page calls it: «Видаткова накладна РН-000012», «Контрагенти:
  /// ТОВ «Альфа»», «Оборотно-сальдова відомість».
  final String? title;

  /// The parameters of a report.
  final JsonMap? params;

  /// The document or catalog item form as it is on screen, including typed but
  /// unsaved input: the body of `doc.get` (header, tables, totals) or of
  /// `catalog.get` (code, name, data).
  final JsonMap? body;

  /// The form has changes that are not saved.
  final bool unsaved;

  /// Whether this is a posted document (`status` in [body] is `POSTED`);
  /// `false` for a draft or for anything but a document.
  bool get posted =>
      kind == ScreenObjectKind.document &&
      body?['status'] == DocStatus.posted.wire;

  /// A document or an element marked for deletion (`deletionMark` of
  /// [body]).
  bool get deletionMark => body?['deletionMark'] == true;

  /// The version of the saved document or catalog item (`version` in [body]).
  /// It grows with each save and posting; `0` for a document never saved;
  /// `null` if unknown (a report, a new catalog item).
  int? get version => switch (body?['version']) {
    final int v => v,
    _ => null,
  };

  /// The stamp of the form in its current state ([screenStamp]). It is opaque:
  /// a module passes it back in [ScreenEdits.stamp], and
  /// [ScreenContextReader.applyEdits] applies the changes only while the form
  /// still has it. `null` for a report.
  String? get stamp => kind == ScreenObjectKind.report
      ? null
      : screenStamp(body, unsaved: unsaved);

  JsonMap toJson() => {
    'kind': kind.name,
    'type': type,
    'id': ?id,
    'title': ?title,
    'params': ?params,
    'body': ?body,
    if (unsaved) 'unsaved': true,
    'stamp': ?stamp,
  };

  /// The object from the [PageContext] that the page gives the diagnostics;
  /// `null` for a kind or shape that this reader does not know.
  static ScreenObject? ofPage(PageContext page) {
    final data = page.data;
    if (data is! Map) return null;
    final map = asJsonMap(data);
    switch (page.kind) {
      case 'document' || 'catalogItem':
        final type = map['type'];
        if (type is! String) return null;
        final body = {
          for (final e in map.entries)
            if (e.key != 'unsavedChanges') e.key: e.value,
        };
        return ScreenObject(
          kind: page.kind == 'document'
              ? ScreenObjectKind.document
              : ScreenObjectKind.catalogItem,
          type: type,
          id: switch (map['id']) {
            final String id when id.isNotEmpty => id,
            _ => null,
          },
          title: page.title,
          body: body,
          unsaved: map['unsavedChanges'] == true,
        );
      case 'report':
        final code = map['code'];
        if (code is! String) return null;
        return ScreenObject(
          kind: ScreenObjectKind.report,
          type: code,
          title: page.title,
          params: switch (map['params']) {
            final Map<Object?, Object?> p => asJsonMap(p),
            _ => null,
          },
        );
    }
    return null;
  }
}

/// A call to the server that failed.
final class ScreenCallError {
  const ScreenCallError({
    required this.method,
    required this.message,
    required this.at,
    this.code,
    this.kind,
    this.fields = const [],
    this.requestId,
    this.local = false,
  });

  /// The method called: `doc.post`; for a [local] rejection, the one the form
  /// would have called (`doc.save`, also for «Провести», which saves with
  /// `post`; `catalog.save` in a card).
  final String method;

  /// The error code (1001 for fields, 1002 for an accounting rule…); `null` if
  /// there was no answer (no connection).
  final int? code;

  /// The server message, as the user saw it.
  final String message;

  /// `error.data.kind` of the response (`FORBIDDEN`, `BUSY`); `null` if there
  /// is none.
  final String? kind;

  /// The field messages (`messages` in the `error.data` of error 1001 and of
  /// accounting rule errors), read by the shared adapter ([ValidationErrors]).
  /// [ValidationError.fieldPath] is the field path in server notation
  /// (`header.counterparty`, `goods[2].qty`; `null` for the whole object);
  /// [ValidationError.pointer] and [ValidationError.code] are set if the server
  /// sent them. Empty if there are no messages.
  final List<ValidationError> fields;

  /// When the call was made.
  final DateTime at;

  /// The `requestId` of the call; the change journal and the server log record
  /// the same one.
  final String? requestId;

  /// The form rejected the action by the rules of its type and sent nothing
  /// (the required fields of «Провести»): there is no [requestId], and the code
  /// is 1001.
  final bool local;

  JsonMap toJson() => {
    'method': method,
    'code': ?code,
    'message': message,
    'kind': ?kind,
    if (fields.isNotEmpty)
      'fields': [for (final f in fields) fieldErrorJson(f)],
    'at': at.toUtc().toIso8601String(),
    'requestId': ?requestId,
    if (local) 'local': true,
  };

  static ScreenCallError of(RpcCallRecord call) => ScreenCallError(
    method: call.method,
    code: call.errorCode,
    kind: call.errorKind,
    fields: call.errorFields,
    message: call.errorMessage ?? '',
    at: call.startedAt,
    requestId: call.requestId,
    local: call.local,
  );
}

/// Reads the screen when a module asks ([read]). Nothing is collected in
/// between, so the module gets the state at the moment of asking. [changes]
/// tells it when to ask again.
final class ScreenContextReader {
  ScreenContextReader(this._ref) {
    _ref.onDispose(_changes.dispose);
  }

  final Ref _ref;

  late final _changes = _ScreenChanges(this);

  /// Fires once after a frame in which what [read] returns has changed in a way
  /// a module cares about: a page was opened or closed (a new address too, such
  /// as that of a journal with a different filter), another object was opened,
  /// the object was saved, posted, marked for deletion or got its first unsaved
  /// change (or lost the last one through a save), a report got other
  /// parameters, or a call failed. It does not fire on every keystroke in a
  /// form that already has unsaved changes, or for a title that follows the
  /// typed input: [read] reads the body when it is needed. The notification
  /// carries no data; the listener calls [read].
  ///
  /// Nothing is watched while nobody listens. An exception in a listener is
  /// reported (`FlutterError.reportError`), and the other listeners are still
  /// notified. While the window draws no frames (a hidden browser tab), the
  /// notification waits for the next frame.
  Listenable get changes => _changes;

  ScreenContext read() {
    final diagnostics = _ref.read(clientDiagnosticsProvider);
    Uri location;
    try {
      // The page on top (`GoRouter.state`): a page pushed over another (a form
      // opened from a journal, a form with an initial body) is not in the
      // delegate's configuration, which keeps the page under it.
      location = _ref.read(routerProvider).state.uri;
    } on Object {
      location = Uri();
    }
    final page = diagnostics.currentPage();
    final failed = diagnostics.rpcCalls.toList().reversed.where(
      (c) =>
          (c.isError || c.errorMessage != null) &&
          !ClientDiagnostics.polling.contains(c.method) &&
          !ClientDiagnostics.unseen.contains(c.method),
    );
    return ScreenContext(
      location: location,
      object: page == null ? null : ScreenObject.ofPage(page),
      lastError: failed.isEmpty ? null : ScreenCallError.of(failed.first),
    );
  }

  /// Puts [edits] into the form on top of the screen, as if the user had typed
  /// them («Зміни у відкритій формі»): all of them or none. It rejects them
  /// immediately if the form on top is not the [ScreenEdits.target]
  /// ([ScreenEditCode.otherForm], also for a card opened over the form, a page
  /// without a form or a form that takes no changes) or no longer has the
  /// [ScreenEdits.stamp] ([ScreenEditCode.changed]). The form handles the rest
  /// ([PageContext.applyEdits]). Nothing is saved.
  Future<ScreenEditResult> applyEdits(ScreenEdits edits) async {
    final page = _ref.read(clientDiagnosticsProvider).currentPage();
    final object = page == null ? null : ScreenObject.ofPage(page);
    final apply = page?.applyEdits;
    final target = edits.target;
    if (object == null ||
        apply == null ||
        object.kind.name != target.kind ||
        object.type != target.type ||
        object.id != target.id) {
      return ScreenEditResult.whole(
        ScreenEditCode.otherForm,
        'На екрані інша форма — запитайте ще раз',
      );
    }
    if (object.stamp != edits.stamp) {
      return ScreenEditResult.whole(
        ScreenEditCode.changed,
        'Документ змінився — запитайте ще раз',
      );
    }
    return apply(edits);
  }

  /// Moves the keyboard focus to the field at [path] of the form [target], the
  /// way «Наступна помилка» (F8) jumps to a place. The path is the one the form
  /// gives in the copy of a rejection (`RefusalField.path`). Safe to call after
  /// an `await`: a form closed meanwhile gives [ScreenFocusCode.closed]; one
  /// still open under another page (a card opened from its field) gives
  /// [ScreenFocusCode.otherForm]. The target is matched as for [applyEdits],
  /// without a stamp: where a field is does not depend on what is typed.
  ScreenFocusCode focusField(ScreenEditTarget target, String path) {
    final diagnostics = _ref.read(clientDiagnosticsProvider);
    bool isTarget(PageContext page) {
      final o = ScreenObject.ofPage(page);
      return o != null &&
          o.kind.name == target.kind &&
          o.type == target.type &&
          o.id == target.id;
    }

    final page = diagnostics.currentPage();
    if (page != null && isTarget(page)) {
      return page.focusField?.call(path) ?? ScreenFocusCode.otherForm;
    }
    return diagnostics.openPages().any(isTarget)
        ? ScreenFocusCode.otherForm
        : ScreenFocusCode.closed;
  }
}

/// The screen context for modules: `ref.read(screenContextProvider).read()`;
/// `.changes` says when to read it again.
final screenContextProvider = Provider<ScreenContextReader>(
  ScreenContextReader.new,
);

/// Implements [ScreenContextReader.changes]: it listens to the router and the
/// diagnostics only while it has listeners, and after a frame in which they
/// report anything it compares what a module cares about ([_signature]) with
/// the previous value.
final class _ScreenChanges implements Listenable {
  _ScreenChanges(this._reader);

  final ScreenContextReader _reader;
  final _listeners = <VoidCallback>[];
  final _sources = <Listenable>[];

  /// The [_signature] the listeners were last notified of; `null` while not
  /// attached.
  String? _last;
  bool _scheduled = false;
  bool _disposed = false;

  @override
  void addListener(VoidCallback listener) {
    if (_disposed) return;
    _listeners.add(listener);
    if (_listeners.length == 1) _attach();
  }

  @override
  void removeListener(VoidCallback listener) {
    if (_listeners.remove(listener) && _listeners.isEmpty) _detach();
  }

  void dispose() {
    _disposed = true;
    _listeners.clear();
    _detach();
  }

  void _attach() {
    final ref = _reader._ref;
    try {
      _sources.add(ref.read(routerProvider).routerDelegate);
    } on Object {
      // No router (a test of a module without the app): the pages and the calls
      // are still heard.
    }
    _sources.add(ref.read(clientDiagnosticsProvider).changes);
    for (final s in _sources) {
      s.addListener(_heard);
    }
    _last = _signature(_reader.read());
  }

  void _detach() {
    for (final s in _sources) {
      s.removeListener(_heard);
    }
    _sources.clear();
    _last = null;
  }

  /// A source has changed: the page for a new address is built in the next
  /// frame, so the screen is compared once after that frame.
  void _heard() {
    if (_scheduled) return;
    _scheduled = true;
    SchedulerBinding.instance
      ..addPostFrameCallback((_) {
        _scheduled = false;
        _compare();
      })
      ..ensureVisualUpdate();
  }

  void _compare() {
    if (_disposed || _listeners.isEmpty) return;
    final now = _signature(_reader.read());
    if (now == _last) return;
    _last = now;
    for (final listener in List.of(_listeners)) {
      try {
        listener();
      } on Object catch (e, stack) {
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: e,
            stack: stack,
            library: 'screen context',
            context: ErrorDescription('while telling a module of a change'),
          ),
        );
      }
    }
  }

  /// What of [screen] a module cares about: not the body (what is typed)
  /// and not the title (a card's title follows the typed name).
  static String _signature(ScreenContext screen) {
    final o = screen.object;
    final e = screen.lastError;
    return jsonEncode([
      screen.location.toString(),
      if (o == null)
        null
      else
        [
          o.kind.name,
          o.type,
          o.id,
          o.params,
          o.unsaved,
          o.posted,
          o.deletionMark,
          o.version,
        ],
      if (e == null)
        null
      else
        [e.method, e.requestId, e.at.microsecondsSinceEpoch],
    ], toEncodable: (v) => '$v');
  }
}
