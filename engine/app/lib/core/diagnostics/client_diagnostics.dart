/// What the client remembers for a bug report: the last RPC calls, recent
/// errors (Flutter errors, uncaught asynchronous ones, and the error snack bars
/// and banners the user saw) and the object open on the page. Everything is
/// kept in small ring buffers in memory and read only when the user reports a
/// problem. The calls still running are tracked too, and in a browser the calls
/// survive a page reload ([DiagnosticsStore]).
library;

import 'dart:async';
import 'dart:collection';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../json.dart';
import '../format/plural.dart';
import '../rpc/rpc_exception.dart';
import '../screen_edits.dart';
import '../validation/validation_errors.dart';
import 'ui_events.dart';
import 'diagnostics_store.dart';

/// The build of the client (`--dart-define=OBLIK_BUILD=…` of the release).
const String clientBuild = String.fromEnvironment('OBLIK_BUILD');

/// A fixed-size buffer: adding to a full buffer drops the oldest item.
class RingBuffer<T> {
  RingBuffer(this.capacity) : assert(capacity > 0);

  final int capacity;
  final _items = ListQueue<T>();

  void add(T item) {
    if (_items.length == capacity) _items.removeFirst();
    _items.addLast(item);
  }

  /// Oldest first.
  List<T> toList() => List.unmodifiable(_items);

  T? get last => _items.isEmpty ? null : _items.last;

  int get length => _items.length;

  void clear() => _items.clear();
}

/// One JSON-RPC call of the client.
class RpcCallRecord {
  RpcCallRecord({
    required this.method,
    required this.params,
    required this.startedAt,
    required this.duration,
    this.requestId,
    this.background = false,
    this.errorCode,
    this.errorMessage,
    this.errorKind,
    this.errorFields = const [],
    this.batch = false,
    this.local = false,
  });

  final String method;

  /// Never sent: the form rejected the action under the rules of its type
  /// before any request ([ClientDiagnostics.recordLocalRefusal]). The method is
  /// the one it would have called.
  final bool local;

  /// The `requestId` sent with the call. The same value appears in the
  /// operation in the journal of changes and in the server's request log
  /// (`--log-format json`), so a line of the report can be found there.
  final String? requestId;

  /// Sent as a call made without the user (`background: true`).
  final bool background;

  /// A copy of the parameters: passwords and tokens replaced, very long
  /// strings shortened ([sanitizeParams]).
  final Object? params;
  final DateTime startedAt;
  final Duration duration;
  final int? errorCode;
  final String? errorMessage;

  /// The failure's `error.data.kind` (`FORBIDDEN`, `BUSY`); `null` if none.
  final String? errorKind;

  /// The `messages` in the failure's `error.data`, read by the shared adapter
  /// ([ValidationErrors]): each field's message with its path
  /// (`header.counterparty`, `goods[2].qty`) or its pointer (LIVR 3).
  final List<ValidationError> errorFields;

  /// Sent inside a batch (the duration is the batch's).
  final bool batch;

  bool get isError => errorCode != null;

  JsonMap toJson() => {
    'method': method,
    'requestId': ?requestId,
    if (background) 'background': true,
    'params': ?params,
    'startedAt': startedAt.toUtc().toIso8601String(),
    'durationMs': duration.inMilliseconds,
    if (batch) 'batch': true,
    if (local) 'local': true,
    if (errorCode != null)
      'error': {
        'code': errorCode,
        'message': errorMessage ?? '',
        'kind': ?errorKind,
        if (errorFields.isNotEmpty)
          'messages': [for (final f in errorFields) fieldErrorJson(f)],
      },
  };
}

/// A call that succeeded ([ClientDiagnostics.succeeded]).
class RpcCallDone {
  const RpcCallDone(this.method, this.params);

  final String method;

  /// The params without secrets (`sanitizeParams`).
  final Object? params;
}

/// A call sent and not answered yet: what «довго думає» at the moment of a
/// report. A finished call alone does not tell that.
class PendingCall {
  PendingCall({
    required this.method,
    required this.startedAt,
    this.requestId,
    this.background = false,
  });

  final String method;
  final DateTime startedAt;
  final String? requestId;
  final bool background;

  /// How long the call has been running as of [now].
  Duration runningAt(DateTime now) => now.difference(startedAt);

  JsonMap toJson(DateTime now) => {
    'method': method,
    'requestId': ?requestId,
    if (background) 'background': true,
    'startedAt': startedAt.toUtc().toIso8601String(),
    'runningMs': runningAt(now).inMilliseconds,
  };
}

/// A field message as a bug report and the screen context
/// (`shell/screen_context.dart`) give it: the path in the server's notation,
/// plus the pointer and the code if the server sent them.
JsonMap fieldErrorJson(ValidationError e) => {
  'field': ?e.fieldPath,
  'pointer': ?e.pointer,
  'code': ?e.code,
  'message': e.message,
};

/// One error the client met or showed.
class ClientErrorRecord {
  ClientErrorRecord({
    required this.kind,
    required this.message,
    required this.at,
    this.stack,
    this.count = 1,
  });

  /// `flutter` (FlutterError), `async` (uncaught), `snack` (an error snack
  /// bar), `banner` (an error banner or panel).
  final String kind;
  final String message;
  final DateTime at;
  final String? stack;

  /// Number of consecutive occurrences of this error.
  int count;

  JsonMap toJson() => {
    'kind': kind,
    'message': message,
    'at': at.toUtc().toIso8601String(),
    'stack': ?stack,
    if (count > 1) 'count': count,
  };
}

/// What a page currently shows, for the report and the screen context of the
/// modules (`shell/screen_context.dart`): the open document or catalog item, or
/// the parameters of a report.
class PageContext {
  const PageContext({
    required this.kind,
    this.title,
    this.data,
    this.applyEdits,
    this.focusField,
  });

  /// `document`, `catalogItem`, `report`.
  final String kind;
  final String? title;
  final Object? data;

  /// Applies a module's set of changes to the form's fields
  /// (`core/screen_edits.dart`; `ScreenContextReader.applyEdits`). `null` if
  /// the page does not support it (a report, and in the first version a catalog
  /// card). Not included in a bug report.
  final ScreenEditsApply? applyEdits;

  /// Moves the keyboard focus to the field at a given path for a module
  /// (`core/screen_edits.dart`; `ScreenContextReader.focusField`); `null` if
  /// the page does not support it (a report). Not included in a bug report.
  final ScreenFieldFocus? focusField;

  JsonMap toJson() => {'kind': kind, 'title': ?title, 'data': ?data};
}

/// Returns the page context when a report is collected (`null` if there is
/// nothing to add now).
typedef PageContextSource = PageContext? Function();

/// Whether a parameter key names a secret whose value never goes into a report.
bool _isSecretKey(String key) {
  final k = key.toLowerCase();
  return k.contains('password') || k == 'token' || k.endsWith('token');
}

/// Strings longer than this are shortened in the call log (a bank statement
/// in base64).
const int maxParamString = 2000;

/// A copy of RPC parameters for the log: passwords and tokens as `***`,
/// long strings shortened, depth limited.
Object? sanitizeParams(Object? value, {int depth = 0}) {
  if (depth > 12) return '…';
  return switch (value) {
    final Map<Object?, Object?> m => {
      for (final e in m.entries)
        '${e.key}': _isSecretKey('${e.key}') && e.value != null
            ? '***'
            : sanitizeParams(e.value, depth: depth + 1),
    },
    final List<Object?> l => [
      for (final v in l.take(500)) sanitizeParams(v, depth: depth + 1),
      if (l.length > 500) '… ще ${l.length - 500}',
    ],
    final String s when s.length > maxParamString =>
      '${s.substring(0, maxParamString)}… '
          '(${counted(s.length, 'символ', 'символи', 'символів')})',
    _ => value,
  };
}

/// This client's diagnostics: one per app ([instance]); tests create their own.
///
/// [changes] signals that what it holds for the screen context
/// (`shell/screen_context.dart`) may have changed: a page appeared or
/// disappeared, a page changed what it shows, or a call failed.
class ClientDiagnostics {
  ClientDiagnostics({int calls = 50, int errors = 30, this.ui})
    : rpcCalls = RingBuffer(calls),
      errors = RingBuffer(errors);

  static final instance = ClientDiagnostics(ui: UiEvents.instance);

  /// UI events (`ui_events.dart`): form rejections and errors are sent there
  /// too; `null` if nowhere.
  final UiEvents? ui;

  final RingBuffer<RpcCallRecord> rpcCalls;
  final RingBuffer<ClientErrorRecord> errors;

  /// The window session the calls belong to; every [newSession] increments it.
  /// A caller reads it when a call starts and passes it back to [recordCall]
  /// with the answer.
  int get session => _session;
  int _session = 0;

  /// Starts a new window session («Вийти», another user, another database, a
  /// database reset: `core/session_epoch.dart`) and forgets the calls and
  /// errors of the previous one. The modules' screen context must not give the
  /// next user the previous user's rejections as the context of a question, and
  /// a bug report must not send them as the next user's. The pages stay: their
  /// owners remove them when they go away.
  void newSession() {
    _session++;
    rpcCalls.clear();
    errors.clear();
    _pending.clear();
    previousPage = null;
    _scheduleSave();
    _changes.fire();
  }

  final _succeeded = StreamController<RpcCallDone>.broadcast();

  /// The user's successful calls, as their answers arrive: no polling, nothing
  /// from an ended session, and params without secrets, as a bug report keeps
  /// them. A module of an edition follows what the user does through them (for
  /// example, to make an offer after the first posted document).
  Stream<RpcCallDone> get succeeded => _succeeded.stream;

  final _pending = <int, PendingCall>{};
  int _nextPending = 0;

  /// A call is sent: remembered as running until [callEnded] with the
  /// returned id (`HttpRpcClient.call`).
  int callStarted({
    required String method,
    String? requestId,
    bool background = false,
  }) {
    final id = _nextPending++;
    if (polling.contains(method) || _unlogged.contains(method)) return id;
    _pending[id] = PendingCall(
      method: method,
      startedAt: DateTime.now(),
      requestId: requestId,
      background: background,
    );
    _scheduleSave();
    return id;
  }

  /// The call [id] of [callStarted] is answered (or failed).
  void callEnded(int id) {
    if (_pending.remove(id) != null) _scheduleSave();
  }

  /// The calls running now, the oldest first.
  List<PendingCall> pendingCalls() => List.unmodifiable(_pending.values);

  /// What the previous page of the browser tab left before a reload: the calls
  /// it made and those still running when it closed ([attachStore]). `null` if
  /// nothing (a fresh tab, the desktop client).
  JsonMap? previousPage;

  /// How long this page took to load ([noteFirstFrame]); `null` if unknown.
  LoadTiming? loadTiming;

  DiagnosticsStore? _store;
  Timer? _saving;

  /// Keeps the calls in [store] across a reload of the page and reads what
  /// the previous page of the tab left there ([previousPage]).
  void attachStore(DiagnosticsStore store) {
    _store = store;
    final text = store.read();
    if (text != null && text.isNotEmpty) {
      try {
        final left = jsonDecode(text);
        if (left is Map<String, Object?>) previousPage = left;
      } on FormatException {
        previousPage = null;
      }
    }
    store.onLeave(flush);
    flush();
  }

  /// Records that the first frame of this page is on screen. [navigation] is
  /// the browser's navigation timing; its `nowMs` is the time of the frame.
  void noteFirstFrame(LoadTiming? navigation) {
    if (navigation == null) return;
    loadTiming = {
      for (final e in navigation.entries)
        if (e.key != 'nowMs') e.key: e.value,
      'firstFrameMs': navigation['nowMs'],
    };
  }

  /// Schedules a store write after a burst of calls, not on every call.
  void _scheduleSave() {
    if (_store == null || _saving != null) return;
    _saving = Timer(const Duration(milliseconds: 500), flush);
  }

  /// Writes this page's calls, running calls and load timing to the store now
  /// (the page is going away).
  void flush() {
    _saving?.cancel();
    _saving = null;
    final store = _store;
    if (store == null) return;
    final now = DateTime.now();
    store.write(
      jsonEncode({
        'savedAt': now.toUtc().toIso8601String(),
        'loadTiming': ?loadTiming,
        'rpcCalls': [for (final c in rpcCalls.toList()) c.toJson()],
        'pendingCalls': [for (final c in _pending.values) c.toJson(now)],
      }),
    );
  }

  final _pages = <Object, PageContextSource>{};
  final _changes = _Changes();

  /// Fires when a page appears ([setPage]) or disappears ([removePage]), when a
  /// page reports that what it shows may have changed ([pageChanged]) and when
  /// a call fails ([recordCall]). It fires every time, even on each keystroke
  /// in a form; the modules' screen context filters it down to the changes a
  /// module cares about (`ScreenContextReader.changes`).
  Listenable get changes => _changes;

  /// Methods whose parameters are not logged at all.
  static const _unlogged = {
    'bug.report',
    // The user's tokens (masked anyway, but here not logged even as `***`).
    'bug.token.set',
    'bug.token.check',
  };

  /// The client's polling: `changes.since` every 3 s and `presence.set` every
  /// 20 s. Successful polls are not recorded; otherwise a window left open for
  /// a few minutes would push out of the log the calls after which the
  /// accountant pressed «Повідомити про проблему». A failed one is recorded (no
  /// connection, 1007: why the server «disappeared»). The modules' screen
  /// context skips them as the last error of a call
  /// (`shell/screen_context.dart`). A module of an edition that polls its own
  /// method adds it ([addPolling]).
  static final Set<String> polling = {'changes.since', 'presence.set'};

  /// [method] is polled by a module of an edition: its successful calls are
  /// not remembered either ([polling]).
  static void addPolling(String method) => polling.add(method);

  /// UI appearance preferences (`ui.prefs.*`, `core/ui_prefs.dart`): when the
  /// server does not accept them, the client keeps them in the browser and
  /// tells the user nothing. A rejection of these calls goes into the log of a
  /// problem report, but it does not count as the last rejection the user saw:
  /// the screen context of the modules skips it, as it does the [polling].
  static const unseen = {'ui.prefs.get', 'ui.prefs.set'};

  /// Records a finished call. [session] is the [session] at the time the call
  /// started: an answer to a call of a session that has since ended (sent
  /// before «Вийти», answered with «вхід не виконано» after it) is not
  /// recorded.
  void recordCall({
    required String method,
    required Object? params,
    required DateTime startedAt,
    required Duration duration,
    String? requestId,
    bool background = false,
    int? errorCode,
    String? errorMessage,
    String? errorKind,
    List<ValidationError> errorFields = const [],
    bool batch = false,
    int? session,
  }) {
    if (_unlogged.contains(method)) return;
    if (session != null && session != _session) return;
    final failed = errorCode != null || errorMessage != null;
    if (!failed && polling.contains(method)) return;
    if (!failed) _succeeded.add(RpcCallDone(method, sanitizeParams(params)));
    _scheduleSave();
    rpcCalls.add(
      RpcCallRecord(
        method: method,
        params: sanitizeParams(params),
        requestId: requestId,
        background: background,
        startedAt: startedAt,
        duration: duration,
        errorCode: errorCode,
        errorMessage: errorMessage,
        errorKind: errorKind,
        errorFields: List.unmodifiable(errorFields),
        batch: batch,
      ),
    );
    if (failed) _changes.fire();
  }

  /// Records a rejection a form found under the rules of its type before a
  /// request (the required fields of «Провести»). It is stored as a failed call
  /// of [method] (the one the form would have called) that was never sent, so
  /// the modules' screen context (`ScreenContext.lastError`) holds it like a
  /// server rejection, and for just as long. [error] has the code 1001, the
  /// text of the banner and the field paths as the server sends them.
  void recordLocalRefusal(String method, RpcException error) {
    ui?.refusal(method, ValidationErrors.of(error).all);
    rpcCalls.add(
      RpcCallRecord(
        method: method,
        params: null,
        startedAt: DateTime.now(),
        duration: Duration.zero,
        errorCode: error.code,
        errorMessage: error.message,
        errorKind: error.kind,
        errorFields: List.unmodifiable(ValidationErrors.of(error).all),
        local: true,
      ),
    );
    _changes.fire();
  }

  /// Records an error; an immediate repeat of the same error only increments
  /// its count (a banner rebuilt many times is one error).
  void recordError(String kind, String message, {String? stack}) {
    final text = message.trim();
    if (text.isEmpty) return;
    final last = errors.last;
    if (last != null && last.kind == kind && last.message == text) {
      last.count++;
      return;
    }
    // A snack bar or a banner of an error: its kind only, never its text.
    if (kind == 'snack' || kind == 'banner') ui?.error(kind);
    errors.add(
      ClientErrorRecord(
        kind: kind,
        message: text.length > 4000 ? '${text.substring(0, 4000)}…' : text,
        at: DateTime.now(),
        stack: stack == null || stack.isEmpty
            ? null
            : stack.length > 6000
            ? stack.substring(0, 6000)
            : stack,
      ),
    );
  }

  /// A page tells what it shows while [owner] lives; the latest one wins (a
  /// card opened over a document).
  void setPage(Object owner, PageContextSource source) {
    _pages.remove(owner);
    _pages[owner] = source;
    _changes.fire();
  }

  void removePage(Object owner) {
    if (_pages.remove(owner) != null) _changes.fire();
  }

  /// Called by the page of [owner] when what it shows may have changed: another
  /// object, its state (saved, posted), its parameters or the typed input. It
  /// is cheap, as it only marks the change, so a page may call it on every
  /// change of its state (`PageContextState` of `page_context_state.dart` does
  /// so on every `setState`).
  void pageChanged(Object owner) {
    if (_pages.containsKey(owner)) _changes.fire();
  }

  /// Owners currently showing a secret (a newly issued agent token, agent
  /// settings with the path of `ledgerd`).
  final _secrets = <Object, String?>{};

  /// [owner] is showing a secret, so a bug report takes no screenshot while it
  /// is on screen. [reason] is what the report says instead of the screenshot,
  /// in the owner's words (`null` for the program's own wording,
  /// [secretReason]).
  void showSecret(Object owner, {String? reason}) {
    _secrets.remove(owner);
    _secrets[owner] = reason;
  }

  void hideSecret(Object owner) => _secrets.remove(owner);

  /// Whether a secret is on the screen now.
  bool get secretShown => _secrets.isNotEmpty;

  /// Why there is no screenshot: the reason from the last owner that gave one;
  /// `null` if none did (the token of an agent).
  String? get secretReason => _secrets.values.whereType<String>().lastOrNull;

  /// The context of the top-most page that has one.
  PageContext? currentPage() {
    for (final source in _pages.values.toList().reversed) {
      try {
        final page = source();
        if (page != null) return page;
      } on Object catch (e) {
        return PageContext(kind: 'error', title: 'Контекст сторінки: $e');
      }
    }
    return null;
  }

  /// The contexts of every page that has one, the top-most first; a page
  /// whose context fails is left out ([currentPage] reports it).
  List<PageContext> openPages() => [
    for (final source in _pages.values.toList().reversed) ?_safely(source),
  ];

  static PageContext? _safely(PageContextSource source) {
    try {
      return source();
    } on Object {
      return null;
    }
  }

  /// Forgets everything (tests).
  @visibleForTesting
  void clear() {
    rpcCalls.clear();
    errors.clear();
    _pending.clear();
    previousPage = null;
    loadTiming = null;
    _pages.clear();
    _secrets.clear();
    _changes.fire();
  }

  /// Chains onto the Flutter and platform error handlers: errors are recorded,
  /// then handled as before.
  void installErrorHandlers() {
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      ui?.error(
        'flutter',
        type: details.exception.runtimeType.toString(),
        stack: details.stack?.toString(),
      );
      recordError(
        'flutter',
        details.exceptionAsString(),
        stack: details.stack?.toString(),
      );
      if (previous != null) {
        previous(details);
      } else {
        FlutterError.presentError(details);
      }
    };
    final platform = PlatformDispatcher.instance.onError;
    PlatformDispatcher.instance.onError = (error, stack) {
      ui?.error(
        'async',
        type: error.runtimeType.toString(),
        stack: stack.toString(),
      );
      recordError('async', '$error', stack: stack.toString());
      return platform?.call(error, stack) ?? false;
    };
  }
}

/// A [ChangeNotifier] whose owner notifies listeners by calling [fire]
/// ([notifyListeners] is protected).
class _Changes extends ChangeNotifier {
  void fire() => notifyListeners();
}
