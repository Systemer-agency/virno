import '../json.dart';
import '../models/server_enums.g.dart';

/// Error codes from the API contract plus client-side transport codes.
abstract final class RpcErrorCode {
  static const parseError = -32700;
  static const invalidRequest = -32600;
  static const methodNotFound = -32601;
  static const invalidParams = -32602;
  static const internalError = -32603;

  static const validation = 1001;
  static const periodLocked = 1002;
  static const insufficientStock = 1003;
  static const notFound = 1004;
  static const conflict = 1005;
  static const businessRule = 1006;

  /// Login and access: either the session is lost
  /// ([RpcException.isSessionLost]: no session, it ended, the user is disabled
  /// or unknown), or this one call is rejected while the session stays
  /// ([RpcException.isForbidden]: `FORBIDDEN`, `WRONG_BASE`).
  static const auth = 1007;

  /// A rule of the books is violated (`data.violations`): the operation was
  /// rolled back, a defect of the program.
  static const integrity = 1008;

  /// The database is busy with another write or is being upgraded (`data.kind`:
  /// `BUSY`, `UPGRADING`; `data.retryAfterMs`). The call did not start, and the
  /// client retries it by itself.
  static const busy = 1009;

  /// A value stored in the database cannot be read as its field requires
  /// (`data.messages` naming the fields, `data.document`): the document is
  /// damaged, so the accountant opens it, fixes the fields and writes it. This
  /// is not a parameter error (1001).
  static const damaged = 1010;

  /// Client-side: the server could not be reached.
  static const network = -1;

  /// Client-side: the server did not answer in time.
  static const timeout = -2;

  /// Client-side: HTTP error or a response that is not valid JSON-RPC.
  static const badResponse = -3;

  /// Client-side: a server-level method that changes something (a new database,
  /// a bug report) got no answer. The call may or may not have run, so the
  /// client does not retry it by itself; the caller re-reads the state (the
  /// list of databases …).
  static const unconfirmed = -4;
}

/// Field-level message from `error.data.messages`.
class FieldMessage {
  const FieldMessage({required this.field, required this.message});

  final String? field;
  final String message;

  @override
  String toString() => field == null ? message : '$field: $message';
}

/// Typed JSON-RPC error. [message] is always human-readable Ukrainian text.
class RpcException implements Exception {
  const RpcException({
    required this.code,
    required this.message,
    this.data,
    this.httpStatus,
  });

  factory RpcException.fromJson(Object? error) {
    if (error is! Map) {
      return RpcException(
        code: RpcErrorCode.badResponse,
        message: 'Сервер повернув помилку в невідомому форматі',
        data: error,
      );
    }
    final r = JsonReader(asJsonMap(error));
    final code = r.optInt('code') ?? RpcErrorCode.internalError;
    final message = r.optString('message');
    return RpcException(
      code: code,
      message: (message == null || message.isEmpty)
          ? _defaultMessage(code)
          : message,
      data: error['data'],
    );
  }

  final int code;
  final String message;
  final Object? data;

  /// The HTTP status of an answer that is not JSON-RPC ([RpcErrorCode.badResponse]).
  final int? httpStatus;

  static String _defaultMessage(int code) => switch (code) {
    RpcErrorCode.parseError => 'Сервер не зміг розібрати запит',
    RpcErrorCode.invalidRequest => 'Некоректний запит до сервера',
    RpcErrorCode.methodNotFound => 'Метод не підтримується сервером',
    RpcErrorCode.invalidParams => 'Некоректні параметри запиту',
    RpcErrorCode.validation => 'Помилка перевірки даних',
    RpcErrorCode.periodLocked => 'Період закритий для змін',
    RpcErrorCode.insufficientStock => 'Недостатньо залишку',
    RpcErrorCode.notFound => 'Об\'єкт не знайдено',
    RpcErrorCode.conflict => 'Об\'єкт змінено іншим користувачем',
    RpcErrorCode.businessRule => 'Порушено правило обліку',
    RpcErrorCode.auth => 'Вхід не виконано. Увійдіть у базу',
    RpcErrorCode.busy => 'База зайнята іншою операцією. Спробуйте ще раз',
    _ => 'Внутрішня помилка сервера',
  };

  /// `error.data.kind`: `UPPER_SNAKE` (`VALIDATION`, `OTHER_SESSIONS`, `NOT_HIRED`).
  String? get kind {
    final d = data;
    if (d is Map && d['kind'] != null) return d['kind'].toString();
    return null;
  }

  /// `error.data.messages` as typed list.
  List<FieldMessage> get messages {
    final d = data;
    if (d is! Map) return const [];
    final raw = d['messages'];
    if (raw is! List) return const [];
    return [
      for (final m in raw)
        if (m is Map)
          FieldMessage(
            field: m['field']?.toString(),
            message: m['message']?.toString() ?? '',
          )
        else if (m != null)
          FieldMessage(field: null, message: m.toString()),
    ];
  }

  /// Messages addressed to a particular field path (e.g. `goods[2].qty`).
  List<String> messagesFor(String field) => [
    for (final m in messages)
      if (m.field == field) m.message,
  ];

  bool get isValidation => code == RpcErrorCode.validation;
  bool get isPeriodLocked => code == RpcErrorCode.periodLocked;
  bool get isNotFound => code == RpcErrorCode.notFound;
  bool get isConflict => code == RpcErrorCode.conflict;
  bool get isAuth => code == RpcErrorCode.auth;

  /// 1007 that ends the session of the call: a kind that
  /// [AuthErrorKindSession.endsSession], or without a kind (a server before
  /// the kinds).
  bool get isSessionLost {
    if (!isAuth) return false;
    final k = kind;
    return k == null || (AuthErrorKind.parse(k)?.endsSession ?? false);
  }

  /// A 1007 that rejects this one call while the session stays: `FORBIDDEN` (no
  /// right, an agent token that may only read), `WRONG_BASE` (an action on a
  /// database other than the session's) and any other kind. The user stays
  /// where they are and sees [message], the server's text saying which right is
  /// missing and who grants it. They never get the login screen, where they
  /// would lose what they typed at every rejection.
  bool get isForbidden => isAuth && !isSessionLost;

  bool get isBusy => code == RpcErrorCode.busy;

  /// 1009 `UPGRADING`: the database is being upgraded after a program update
  /// (the server does it in the background after it starts), so the client
  /// retries the call for minutes, not three times.
  bool get isUpgrading => isBusy && BusyKind.parse(kind) == BusyKind.upgrading;
  bool get isUnconfirmed => code == RpcErrorCode.unconfirmed;
  bool get isTransport =>
      code == RpcErrorCode.network ||
      code == RpcErrorCode.timeout ||
      code == RpcErrorCode.badResponse ||
      code == RpcErrorCode.unconfirmed;

  /// Whether the answer may have been lost after the server took the call: no
  /// connection, no answer in time, or a proxy in front of the server lost it
  /// (HTTP 502, 503, 504).
  bool get isLostInTransit =>
      code == RpcErrorCode.network ||
      code == RpcErrorCode.timeout ||
      (code == RpcErrorCode.badResponse &&
          const {502, 503, 504}.contains(httpStatus));

  /// `error.data.retryAfterMs` of 1009: when the server suggests to repeat.
  Duration? get retryAfter {
    final d = data;
    if (d is! Map) return null;
    final ms = d['retryAfterMs'];
    return ms is num && ms >= 0 ? Duration(milliseconds: ms.round()) : null;
  }

  @override
  String toString() => 'RpcException($code): $message';
}

/// Whether a kind of 1007 means that the session of the call is gone (1007), so
/// the client shows the login screen.
extension AuthErrorKindSession on AuthErrorKind {
  bool get endsSession => switch (this) {
    AuthErrorKind.notLoggedIn ||
    AuthErrorKind.sessionEnded ||
    AuthErrorKind.userDisabled ||
    AuthErrorKind.unknownUser => true,
    // An action on a database other than the session's: the session stays.
    AuthErrorKind.wrongBase => false,
  };
}
