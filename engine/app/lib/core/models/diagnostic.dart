import '../json.dart';
import 'trace.dart';
import 'report.dart';
import 'server_enums.g.dart';

/// The display name of a diagnostic severity.
extension DiagnosticSeverityLabel on DiagnosticSeverity {
  String get label => switch (this) {
    DiagnosticSeverity.error => 'Помилка',
    DiagnosticSeverity.warning => 'Попередження',
    DiagnosticSeverity.info => 'Інформація',
  };
}

/// Explained problem reported by closing steps and checks.
class Diagnostic {
  const Diagnostic({
    required this.severity,
    required this.code,
    required this.message,
    this.cause,
    this.fix,
    this.link,
    this.table,
  });

  factory Diagnostic.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return Diagnostic(
      severity:
          DiagnosticSeverity.parse(r.optString('severity')) ??
          DiagnosticSeverity.info,
      code: r.stringOr('code', ''),
      message: r.stringOr('message', ''),
      cause: r.optString('cause'),
      fix: r.optString('fix'),
      link: DrillTarget.fromJson(json['link']),
      table: switch (r.optMap('table')) {
        final t? => TraceTable.fromJson(t),
        null => null,
      },
    );
  }

  final DiagnosticSeverity severity;
  final String code;
  final String message;
  final String? cause;
  final String? fix;
  final DrillTarget? link;

  /// A breakdown of the number the diagnostic names (for the inventory of the
  /// vacation reserve, a row per employee), in the form of a table of a
  /// calculation explanation; `null` if none.
  final TraceTable? table;
}
