import '../json.dart';

/// A notice from the server's catalogue in a field of a response (`warnings`,
/// `notes`, `problems` of a method, the notices above a report), shaped like a
/// document warning: `{field, message, code, cause, fix}` (`FieldWarning`).
/// Every notice has a code; the action (`fix.how`) says what to do.
/// `JsonReader.notices` reads it, and `ServerNotices` or [line] shows it in
/// full: the message, the cause and the action.
/// `test/architecture/response_notices_test.dart` checks that every such field
/// of every method reaches the accountant.
class ServerNotice {
  const ServerNotice({
    required this.message,
    this.field = '',
    this.code,
    this.cause,
    this.how,
  });

  factory ServerNotice.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ServerNotice(
      message: r.stringOr('message', ''),
      field: r.stringOr('field', ''),
      code: r.optString('code'),
      cause: r.optString('cause'),
      how: JsonReader(r.mapOr('fix')).optString('how'),
    );
  }

  /// The text for the accountant.
  final String message;

  /// The path of the field the notice is about; empty for the whole object.
  final String field;

  /// The code of the catalogue (`vat.unit_missing`).
  final String? code;

  /// Why, when the message does not say it.
  final String? cause;

  /// What to do; `null` for an informational notice.
  final String? how;

  /// The cause and the action, shown under the message, without repeating what
  /// the message already says: a document message often ends with its action
  /// («… Заповніть код у рядку або в картці номенклатури»), and the accountant
  /// should read it once (the comparison ignores case and a final period).
  List<String> get details {
    final said = _norm(message);
    final out = <String>[];
    for (final d in [?cause, ?how]) {
      final t = d.trim();
      if (t.isNotEmpty && !said.contains(_norm(t)) && !out.contains(t)) {
        out.add(t);
      }
    }
    return out;
  }

  /// The notice on one line, for places where a list of banners does not fit (a
  /// table cell, a result line): the message and its [details], each as a
  /// sentence. A message without details stays as the server wrote it. Banners
  /// are `ServerNotices` (`core/ui/ds`).
  String get line {
    final parts = [if (message.trim().isNotEmpty) message.trim(), ...details];
    return parts.length < 2 ? parts.join() : parts.map(_sentence).join(' ');
  }

  static String _norm(String s) {
    final t = s.trim().toLowerCase();
    return t.endsWith('.') ? t.substring(0, t.length - 1).trimRight() : t;
  }

  static String _sentence(String s) =>
      RegExp(r'[.!?…:]$').hasMatch(s) ? s : '$s.';

  @override
  String toString() => line;
}

/// The text of a row's note (the last column of a result table): the row's own
/// [parts], joined by «. », then the full [notices], each as its
/// [ServerNotice.line] ended as a sentence (the note holds several of them).
String noteWithNotices(List<String> parts, List<ServerNotice> notices) {
  final own = parts.join('. ');
  final lines = [
    for (final n in notices)
      if (n.line.isNotEmpty) ServerNotice._sentence(n.line),
  ].join(' ');
  if (lines.isEmpty) return own;
  return own.isEmpty ? lines : '$own. $lines';
}
