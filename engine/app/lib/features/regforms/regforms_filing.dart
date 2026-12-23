import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/ui/ds/tokens/ds_tone.dart';

/// The tone of a filing-state cell, as the server judged it
/// (`regforms::filing`): filed is success, rejected is error, exported waits
/// for the receipt, the rest is neutral. «подано» comes only from the journal
/// of submissions: the client paints what it is told and derives no state from
/// the journal rows.
extension RegformFilingKindTone on RegformFilingKind {
  StatusTone get tone => switch (this) {
    RegformFilingKind.filed => StatusTone.success,
    RegformFilingKind.rejected => StatusTone.error,
    RegformFilingKind.exported => StatusTone.pending,
    RegformFilingKind.notFiled ||
    RegformFilingKind.beforeStart => StatusTone.neutral,
  };
}

/// Parses the receipt status of an exported file in the journal with
/// [RegformStatus.parse]; an unknown status fails.
RegformStatus regformStatusOf(String code) =>
    RegformStatus.parse(code) ??
    (throw FormatException('Невідомий статус подання «$code»'));

/// The receipt of an exported file of the journal ([RegformStatus]): the
/// tone of its row.
extension RegformStatusTone on RegformStatus {
  StatusTone get tone => switch (this) {
    RegformStatus.accepted => StatusTone.success,
    RegformStatus.rejected => StatusTone.error,
    RegformStatus.exported => StatusTone.pending,
  };
}

/// How what filed a report reads next to its date.
extension RegformFilingOriginText on RegformFilingOrigin {
  String get text => switch (this) {
    RegformFilingOrigin.export => 'квитанція до вивантаженого XML',
    RegformFilingOrigin.mark => 'позначка бухгалтера',
    RegformFilingOrigin.opening => 'до початку обліку (вступні дані)',
  };
}

/// The filing state of a report for a period (`RegformFilingState`).
class RegFilingState {
  const RegFilingState({
    required this.form,
    required this.period,
    required this.kind,
    required this.label,
    this.key,
    this.filedOn,
    this.receipt,
    this.filedBy,
    this.exportedOn,
    this.marked = false,
    this.filings = 0,
  });

  factory RegFilingState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RegFilingState(
      form: r.stringOr('form', ''),
      period: r.stringOr('period', ''),
      key: r.optString('key'),
      kind:
          RegformFilingKind.parse(r.requireString('state')) ??
          (throw FormatException(
            'Невідомий стан подання «${r.requireString('state')}»',
          )),
      label: r.stringOr('stateLabel', ''),
      filedOn: r.optString('filedOn'),
      receipt: r.optString('receipt'),
      filedBy: switch (r.optString('filedBy')) {
        null => null,
        final code =>
          RegformFilingOrigin.parse(code) ??
              (throw FormatException('Невідоме походження подання «$code»')),
      },
      exportedOn: r.optString('exportedOn'),
      marked: r.boolOr('marked', false),
      filings: r.intOr('filings', 0),
    );
  }

  final String form;
  final String period;
  final String? key;
  final RegformFilingKind kind;

  /// The server's wording: «подано», «XML вивантажено», «не подано»…
  final String label;
  final String? filedOn;
  final String? receipt;
  final RegformFilingOrigin? filedBy;
  final String? exportedOn;

  /// Whether the accountant's mark is on the report and can be removed.
  final bool marked;

  /// How many documents of the report are filed.
  final int filings;

  bool get isFiled => kind == RegformFilingKind.filed;
}

/// The filing of a declaration document (`extra.filing` of `doc.get`,
/// `RegformDocumentFiling`): the state of its report and the document's
/// own part in it.
class RegDocumentFiling {
  const RegDocumentFiling({
    required this.report,
    required this.filed,
    this.superseded = false,
  });

  /// `null` if the document is not a filed report (no `extra.filing`).
  static RegDocumentFiling? ofExtra(Object? extra) {
    if (extra is! Map) return null;
    final f = extra['filing'];
    if (f is! Map) return null;
    final json = asJsonMap(f, 'extra.filing');
    return RegDocumentFiling(
      report: RegFilingState.fromJson(json),
      filed: json['filed'] == true,
      superseded: json['superseded'] == true,
    );
  }

  final RegFilingState report;

  /// The document itself is marked filed.
  final bool filed;

  /// A later filed document of the period corrects it.
  final bool superseded;
}

/// `regforms.filing.set`: the accountant marks a report, or its declaration
/// [document], as filed on [filedOn] with the [receipt], or removes the mark.
class RegFilingApi {
  const RegFilingApi(this.rpc);

  final Rpc rpc;

  Future<RegFilingState> set({
    required String org,
    required String form,
    required String period,
    required bool filed,
    String? key,
    String? document,
    String? filedOn,
    String? receipt,
  }) async => RegFilingState.fromJson(
    asJsonMap(
      await rpc.call('regforms.filing.set', {
        'org': org,
        'form': form,
        'period': period,
        'filed': filed,
        'key': ?key,
        'document': ?document,
        'filedOn': ?filedOn,
        if (receipt != null && receipt.isNotEmpty) 'receipt': receipt,
      }),
      'regforms.filing.set',
    ),
  );
}

final regFilingApiProvider = Provider<RegFilingApi>(
  (ref) => RegFilingApi(ref.watch(rpcProvider)),
);
