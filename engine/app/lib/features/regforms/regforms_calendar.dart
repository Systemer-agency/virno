import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/ui/ds/tokens/ds_tone.dart';
import 'regforms_filing.dart';
import '../../core/models/server_enums.g.dart';

// The state of a calendar line is a generated enum.
export '../../core/models/server_enums.g.dart' show RegformCalendarState;

/// One line of the reporting calendar (`regforms.calendar.list`): a report to
/// file or a tax to pay, with its deadline, state and sums.
class RegCalendarLine {
  const RegCalendarLine({
    required this.kind,
    required this.form,
    required this.title,
    required this.period,
    required this.periodLabel,
    required this.due,
    required this.state,
    required this.stateLabel,
    this.note,
    this.filing,
    this.switchable = false,
    this.tax,
    this.accrued,
    this.paid,
    this.balance,
  });

  factory RegCalendarLine.fromJson(JsonMap json) {
    final r = JsonReader(json);
    String? amount(String key) => json[key]?.toString();
    return RegCalendarLine(
      kind: r.stringOr('kind', 'FILE'),
      form: r.stringOr('form', ''),
      title: r.stringOr('title', ''),
      period: r.stringOr('period', ''),
      periodLabel: r.stringOr('periodLabel', ''),
      due: r.stringOr('due', ''),
      state: regformCalendarStateOf(r.requireString('state')),
      stateLabel: r.stringOr('stateLabel', ''),
      note: json['note'] as String?,
      filing: switch (json['filing']) {
        final Map<String, Object?> f => RegFilingState.fromJson(f),
        _ => null,
      },
      switchable: json['switchable'] == true,
      tax: json['tax'] as String?,
      accrued: amount('accrued'),
      paid: amount('paid'),
      balance: amount('balance'),
    );
  }

  /// `FILE` — подати звіт, `PAY` — сплатити податок.
  final String kind;

  /// The form: the report, or the one that declares the tax.
  final String form;
  final String title;

  /// `2026-11`, `2026-Q4`, `2026-Y`.
  final String period;
  final String periodLabel;

  /// The last day, ISO.
  final String due;

  /// The state the server judged (`RegformCalendarState`).
  final RegformCalendarState state;
  final String stateLabel;
  final String? note;

  /// For a report: the state of its filing in the journal of submissions, the
  /// same one that the «Регламентована звітність» grid and the declaration
  /// show.
  final RegFilingState? filing;

  /// Whether the report carries the accountant's «подано» mark, which can be
  /// removed.
  bool get marked => filing?.marked ?? false;

  /// Filed by a receipt or by the opening data, so there is no mark to set or
  /// remove here.
  bool get filedElsewhere => (filing?.isFiled ?? false) && !marked;

  /// A Держстат form: the organization might not file it.
  final bool switchable;
  final String? tax;
  final String? accrued;
  final String? paid;
  final String? balance;

  bool get isReport => kind == 'FILE';

  /// Nothing more to do: filed, paid, not filed by the organization.
  bool get done => state.done;

  /// Identifies the table row: one report or one tax of one period.
  String get key => '$kind:$form:$period:${tax ?? ''}';
}

/// Parses a calendar line's state with [RegformCalendarState.parse]; an unknown
/// state fails the whole response.
RegformCalendarState regformCalendarStateOf(String code) =>
    RegformCalendarState.parse(code) ??
    (throw FormatException('Невідомий стан рядка календаря «$code»'));

/// What the client derives from the state of a line of the calendar.
extension RegformCalendarStateView on RegformCalendarState {
  /// Nothing more to do: filed, paid, not filed by the organization.
  bool get done => switch (this) {
    RegformCalendarState.filed ||
    RegformCalendarState.paid ||
    RegformCalendarState.notFiled => true,
    RegformCalendarState.notExported ||
    RegformCalendarState.exported ||
    RegformCalendarState.expected ||
    RegformCalendarState.overdue => false,
  };

  StatusTone get tone => switch (this) {
    RegformCalendarState.filed ||
    RegformCalendarState.paid => StatusTone.success,
    RegformCalendarState.overdue => StatusTone.error,
    RegformCalendarState.notFiled => StatusTone.neutral,
    RegformCalendarState.exported => StatusTone.pending,
    RegformCalendarState.notExported ||
    RegformCalendarState.expected => StatusTone.warning,
  };
}

/// Methods of the reporting calendar.
class RegCalendarApi {
  const RegCalendarApi(this.rpc);

  final Rpc rpc;

  /// The lines for the current and next month relative to the business date.
  Future<List<RegCalendarLine>> list(String org) async => [
    for (final j in asJsonList(
      await rpc.call('regforms.calendar.list', {'org': org}),
      'regforms.calendar.list',
    ))
      RegCalendarLine.fromJson(asJsonMap(j, 'regforms.calendar.list')),
  ];

  /// Marks the report filed by the accountant on the business date, or
  /// takes the mark off (`regforms.filing.set`).
  Future<void> setFilingMark(
    String org,
    RegCalendarLine line, {
    required bool filed,
  }) async {
    await RegFilingApi(rpc)
        .set(org: org, form: line.form, period: line.period, filed: filed);
  }

  /// Switches the form of Держстат off for the organization, or back on.
  Future<void> setFormFiled(
    String org,
    String form, {
    required bool files,
  }) async {
    await rpc.call('regforms.calendar.setFormFiled', {
      'org': org,
      'form': form,
      'files': files,
    });
  }
}

final regCalendarApiProvider = Provider<RegCalendarApi>(
  (ref) => RegCalendarApi(ref.watch(rpcProvider)),
);

/// An organization's calendar. Documents, exports and marks change it, and any
/// change reloads it.
final regCalendarProvider = FutureProvider.autoDispose
    .family<List<RegCalendarLine>, String>((ref, org) {
      reloadOnChanges(ref, (_) => true);
      return ref.watch(regCalendarApiProvider).list(org);
    });
