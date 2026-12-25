import '../../core/format/decimal.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';

/// ЄРПН registration state of a tax invoice / adjustment, if any: what
/// mod-vat puts into `extra.erpn` of the document.
extension DocumentErpn on Document {
  ErpnInfo? get erpn => switch (serverExtra['erpn']) {
    final Map<String, Object?> m => ErpnInfo.fromJson(m),
    _ => null,
  };
}

/// `extra.erpn` of a tax invoice or adjustment: registration status and
/// deadline as computed by mod-vat.
class ErpnInfo {
  const ErpnInfo({
    required this.status,
    required this.statusLabel,
    this.reason,
    this.regNumber,
    this.registeredAt,
    this.deadline,
    this.daysLeft,
    this.daysLate = 0,
    this.penalty,
    this.penaltyByScale,
    this.buyerRegisters = false,
  });

  factory ErpnInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final status = r.optString('status');
    return ErpnInfo(
      status: erpnStatusOf(status),
      statusLabel: r.stringOr('statusLabel', status ?? ''),
      reason: r.optString('reason'),
      regNumber: r.optString('regNumber'),
      registeredAt: r.optString('registeredAt'),
      deadline: r.optString('deadline'),
      daysLeft: r.optInt('daysLeft'),
      daysLate: r.intOr('daysLate', 0),
      penalty: r.optDecimal('penalty'),
      penaltyByScale: r.optDecimal('penaltyByScale'),
      buyerRegisters: r.boolOr('buyerRegisters', false),
    );
  }

  /// `null` for a status from a newer server ([erpnStatusOf]).
  final VatErpnStatus? status;
  final String statusLabel;
  final String? reason;
  final String? regNumber;
  final String? registeredAt;
  final String? deadline;
  final int? daysLeft;
  final int daysLate;
  final String? penalty;

  /// The penalty by the general scale from the VAT, which the tax authority may
  /// apply instead of [penalty] (the consolidated invoice on the excess of the
  /// tax base, п. 120-1.1 ПКУ); `null` for the other documents.
  final String? penaltyByScale;

  /// A decreasing adjustment that the buyer registers (п. 192.1.2 ПКУ): its
  /// deadline runs from when the buyer receives it. For one not sent yet, it is
  /// the deadline if sent today.
  final bool buyerRegisters;

  bool get isRegistered => status == VatErpnStatus.registered;
  bool get isNotSubmitted => status == VatErpnStatus.notSubmitted;
}

/// The ЄРПН state for the API code [wire] (generated [VatErpnStatus]): no code
/// yet means not submitted; `null` means a status from a newer server, shown as
/// the server sent it.
VatErpnStatus? erpnStatusOf(String? wire) => switch (wire?.trim()) {
  null || '' => VatErpnStatus.notSubmitted,
  final w => VatErpnStatus.parse(w),
};

/// How a state of ЄРПН reads and what it allows.
extension ErpnStatusView on VatErpnStatus {
  String get label => switch (this) {
    VatErpnStatus.notSubmitted => 'Не подано',
    VatErpnStatus.registered => 'Зареєстровано',
    VatErpnStatus.suspended => 'Зупинено',
    VatErpnStatus.rejected => 'Відмовлено',
    VatErpnStatus.awaitingBuyer => 'Очікує реєстрації покупцем',
  };

  /// The invoice can (still) be sent to ЄРПН from this client.
  bool get canSubmit => switch (this) {
    VatErpnStatus.notSubmitted || VatErpnStatus.rejected => true,
    VatErpnStatus.registered ||
    VatErpnStatus.suspended ||
    VatErpnStatus.awaitingBuyer => false,
  };

  /// The tax liability is not registered yet, so the deadline is running.
  bool get isOpen => switch (this) {
    VatErpnStatus.registered || VatErpnStatus.awaitingBuyer => false,
    VatErpnStatus.notSubmitted ||
    VatErpnStatus.suspended ||
    VatErpnStatus.rejected => true,
  };
}

/// What a status from a newer server ([erpnStatusOf] returns `null`) allows:
/// this client can send nothing, and the deadline keeps running until the
/// server says the liability is registered.
extension ErpnStatusOrNewer on VatErpnStatus? {
  bool get canSubmit => this?.canSubmit ?? false;
  bool get isOpen => this?.isOpen ?? true;

  /// [ErpnStatusView.label], or [raw] as the server sent it.
  String labelOr(String raw) => this?.label ?? raw;
}

/// One tax invoice row of `vat.erpnStatus.list`.
class TaxInvoiceEntry {
  const TaxInvoiceEntry({
    required this.docId,
    required this.number,
    required this.date,
    required this.counterparty,
    required this.status,
    required this.rawStatus,
    this.deadline,
    this.penalty,
    this.reason,
    this.posted = true,
    this.docType = '',
    this.kind,
    this.typeLabel = '',
    this.total,
    this.vat,
    this.signedTotal,
    this.signedVat,
    this.regNumber,
    this.registeredAt,
    this.external = false,
  });

  factory TaxInvoiceEntry.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final raw = r.optString('status');
    return TaxInvoiceEntry(
      docId: r.requireString('docId'),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      counterparty: r.optString(r'counterparty$') ?? '',
      status: erpnStatusOf(raw),
      rawStatus: raw ?? '',
      deadline: r.optString('deadline'),
      penalty: r.optDecimal('penalty'),
      reason: r.optString('reason'),
      posted: r.boolOr('posted', true),
      docType: r.stringOr('type', ''),
      kind: VatAdjustmentKind.parse(r.optString('kind')),
      typeLabel: r.stringOr('typeLabel', ''),
      total: r.optDecimal('total'),
      vat: r.optDecimal('vat'),
      signedTotal: r.optDecimal('signedTotal'),
      signedVat: r.optDecimal('signedVat'),
      regNumber: r.optString('regNumber'),
      registeredAt: r.optString('registeredAt'),
      external: r.boolOr('external', false),
    );
  }

  final String docId;
  final String number;
  final String date;
  final String counterparty;

  /// `null` for a status from a newer server ([erpnStatusOf]).
  final VatErpnStatus? status;

  /// The date of the registration recorded from the receipt of M.E.Doc,
  /// `YYYY-MM-DD` (the dialog shows what is recorded).
  final String? registeredAt;
  final String rawStatus;

  /// Last day for registration, `YYYY-MM-DD`.
  final String? deadline;

  /// Penalty for late registration (decimal string), if any.
  final String? penalty;

  /// Reason of suspension or refusal, when the server provides it.
  final String? reason;

  /// Drafts (e.g. generated by «Сформувати ПН») must be posted before
  /// they can be sent to ЄРПН.
  final bool posted;

  /// `vat.tax_invoice` / `vat.tax_adjustment`.
  final String docType;

  /// Kind of an adjustment; `null` for a ПН.
  final VatAdjustmentKind? kind;

  /// `Податкова накладна` / `Розрахунок коригування`.
  final String typeLabel;

  /// Amount with VAT and the VAT of the document.
  final String? total;
  final String? vat;

  /// [total] and [vat] carry the sign of the change in liabilities, as the
  /// server computes them (`signedTotal`, `signedVat` of `VatErpnStatusLine`,
  /// the same rule as the list totals, ПКУ п. 192.1): «+» for a ПН and an
  /// increasing РК, «−» for a decreasing РК, the sign of its rows for a change
  /// of nomenclature, and 0 for a correction that does not change the amount.
  final String? signedTotal;
  final String? signedVat;

  /// Registration number in ЄРПН, once registered.
  final String? regNumber;

  /// The column «Рег. № / квитанція» of the registry: the registration number
  /// in ЄРПН for a registered document (to check against M.E.Doc),
  /// otherwise the reason of the receipt (suspension,
  /// refusal).
  String get receiptText {
    final n = regNumber?.trim() ?? '';
    return n.isNotEmpty ? n : (reason ?? '');
  }

  /// Registered in ЄРПН through M.E.Doc (the policy `vat.erpnExternal =
  /// true`): the number and date are entered from the receipt
  /// (`vat.erpn.record`), the simulator commands are not offered.
  final bool external;

  bool get hasPenalty {
    final p = penalty == null ? null : Decimal.tryParse(penalty!);
    return p != null && !p.isZero;
  }

  /// A розрахунок коригування rather than a податкова накладна.
  bool get isAdjustment => docType == 'vat.tax_adjustment' || kind != null;

  /// Short document kind for the registry: `ПН`, `РК (зменш.)`,
  /// `РК (збільш.)`, `РК (без зміни суми)`, `РК (номенклатура)`; an
  /// adjustment without a kind decreases (the default of the server).
  String get kindLabel => !isAdjustment
      ? 'ПН'
      : switch (kind) {
          VatAdjustmentKind.decrease || null => 'РК (зменш.)',
          VatAdjustmentKind.increase => 'РК (збільш.)',
          VatAdjustmentKind.noChange => 'РК (без зміни суми)',
          VatAdjustmentKind.nomenclature => 'РК (номенклатура)',
        };

  /// What the document is called in messages: `ПН` or `РК`.
  String get shortType => isAdjustment ? 'РК' : 'ПН';
}

/// The server's totals for a registry or deadlines period
/// (`vat.erpnStatusTotals.get`, `vat.deadlineTotals.get`, schema
/// `VatErpnTotals`): ПН and increasing РК with «+», decreasing РК with «−» (ПКУ
/// п. 192.1), and the penalties of the rows (the client adds up no amounts).
class VatErpnTotals {
  const VatErpnTotals({
    this.count = 0,
    this.total = '0',
    this.vat = '0',
    this.penalties = '0',
  });

  factory VatErpnTotals.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatErpnTotals(
      count: r.intOr('count', 0),
      total: r.stringOr('total', '0'),
      vat: r.stringOr('vat', '0'),
      penalties: r.stringOr('penalties', '0'),
    );
  }

  final int count;

  /// Amount with VAT and VAT of the period.
  final String total;
  final String vat;
  final String penalties;

  /// Whether there is a penalty to show.
  bool get hasPenalties => Decimal.tryParse(penalties)?.isZero == false;
}

/// How many documents of the registry are in each status of ЄРПН.
/// A state of a newer server is counted under `null`.
Map<VatErpnStatus?, int> countByStatus(List<TaxInvoiceEntry> entries) {
  final m = <VatErpnStatus?, int>{};
  for (final e in entries) {
    m[e.status] = (m[e.status] ?? 0) + 1;
  }
  return m;
}

/// Result of `vat.erpn.submit`.
class ErpnSubmitResult {
  const ErpnSubmitResult({
    required this.status,
    required this.rawStatus,
    this.reason,
    this.deadline,
    this.daysLate = 0,
    this.penalty,
    this.penaltyByScale,
    this.seaShortage,
    this.registeredAt,
    this.warnings = const [],
  });

  factory ErpnSubmitResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final raw = r.optString('status');
    return ErpnSubmitResult(
      status: erpnStatusOf(raw),
      rawStatus: raw ?? '',
      reason: r.optString('reason'),
      deadline: r.optString('deadline'),
      daysLate: r.intOr('daysLate', 0),
      penalty: r.optDecimal('penalty'),
      penaltyByScale: r.optDecimal('penaltyByScale'),
      seaShortage: r.optDecimal('seaShortage'),
      registeredAt: r.optString('registeredAt'),
      warnings: r.notices('warnings'),
    );
  }

  /// `null` for a status from a newer server ([erpnStatusOf]).
  final VatErpnStatus? status;
  final String rawStatus;
  final String? reason;
  final String? deadline;
  final int daysLate;
  final String? penalty;

  /// The penalty by the general scale from the VAT ([ErpnInfo.penaltyByScale]).
  final String? penaltyByScale;

  /// Missing registration limit of СЕА ПДВ when the document was not
  /// accepted for it.
  final String? seaShortage;

  /// Registration date, `YYYY-MM-DD`.
  final String? registeredAt;

  /// The warnings of the call (`warnings` of `vat.erpn.*`): a late
  /// registration with its penalty, the tax invoice of an adjustment not
  /// registered, the limit of СЕА ПДВ below zero.
  final List<ServerNotice> warnings;
}

/// One receipt of `vat.erpnReceipt.list`.
class ErpnReceipt {
  const ErpnReceipt({
    required this.date,
    required this.action,
    required this.status,
    required this.statusLabel,
    this.reason = '',
  });

  factory ErpnReceipt.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final raw = r.optString('status');
    final status = erpnStatusOf(raw);
    return ErpnReceipt(
      date: r.stringOr('date', ''),
      action: r.stringOr('action', ''),
      status: status,
      statusLabel: r.optString('statusLabel') ?? status.labelOr(raw ?? ''),
      reason: r.stringOr('reason', ''),
    );
  }

  final String date;
  final String action;

  /// `null` for a status from a newer server ([erpnStatusOf]).
  final VatErpnStatus? status;
  final String statusLabel;
  final String reason;

  /// The action in Ukrainian.
  String get actionLabel => switch (VatErpnReceiptAction.parse(action)) {
    VatErpnReceiptAction.submit => 'Подання на реєстрацію',
    VatErpnReceiptAction.explain => 'Розгляд пояснення',
    VatErpnReceiptAction.buyerRegister => 'Реєстрація покупцем',
    VatErpnReceiptAction.record => 'Дані з M.E.Doc',
    null => action,
  };
}

/// Result of `vat.taxInvoice.generate`.
class GenerateResult {
  const GenerateResult({
    required this.created,
    required this.skipped,
    this.warnings = const [],
  });

  factory GenerateResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return GenerateResult(
      created: [for (final d in r.mapList('created')) GeneratedDoc.fromJson(d)],
      skipped: [for (final s in r.list('skipped')) SkippedItem.fromJson(s)],
      warnings: r.notices('warnings'),
    );
  }

  final List<GeneratedDoc> created;
  final List<SkippedItem> skipped;

  /// The notices of the run, each with its code from the catalogues: a tax
  /// invoice without goods, goods guessed from the sale, a continuous supply…
  final List<ServerNotice> warnings;
}

/// A document that `vat.taxInvoice.generate` saved, with amounts signed by the
/// server (`signedTotal`, `signedVat`: «−» for a decreasing adjustment, by the
/// same rule as the registry; the client adds no sign itself).
class GeneratedDoc {
  const GeneratedDoc(this.doc, {this.signedTotal, this.signedVat});

  factory GeneratedDoc.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return GeneratedDoc(
      Document.fromJson(json),
      signedTotal: r.optDecimal('signedTotal'),
      signedVat: r.optDecimal('signedVat'),
    );
  }

  final Document doc;
  final String? signedTotal;
  final String? signedVat;
}

/// Something the server did not create, with a human-readable reason.
class SkippedItem {
  const SkippedItem({required this.reason, this.subject = ''});

  /// Accepts `{reason, counterparty$?, contract$?, …}` or a bare string.
  factory SkippedItem.fromJson(Object? json) {
    if (json is Map) {
      final r = JsonReader(asJsonMap(json));
      final subject = [
        for (final k in const [
          r'counterparty$',
          r'contract$',
          r'document$',
          'number',
          'line',
        ])
          if (r.optString(k)?.isNotEmpty ?? false) r.optString(k)!,
      ].join(', ');
      return SkippedItem(
        reason: r.optString('reason') ?? r.optString('message') ?? '',
        subject: subject,
      );
    }
    return SkippedItem(reason: json?.toString() ?? '');
  }

  final String reason;
  final String subject;
}

/// `vat.registrationLimit.get`: ΣНакл and its components as the server returns
/// them (п. 200¹.3 ПКУ: ΣНакл = ΣНаклОтр + ΣМитн + ΣПопРах + ΣОвердрафт −
/// ΣНаклВид − ΣВідшкод − ΣПеревищ, starting from the opening ΣНакл entered in
/// the wizard). The client adds nothing up: the balance comes from the server.
class SeaBalance {
  const SeaBalance({
    required this.balance,
    required this.incoming,
    required this.customs,
    required this.topups,
    required this.outgoing,
    this.opening = '0',
    this.overdraft = '0',
    this.refund = '0',
    this.excess = '0',
  });

  factory SeaBalance.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final c = JsonReader(r.mapOr('components'));
    // Validated here so that a malformed value fails loading, not painting.
    String amount(JsonReader from, String key) {
      final v = from.optDecimal(key) ?? '0';
      Decimal.parse(v);
      return v;
    }

    return SeaBalance(
      balance: amount(r, 'balance'),
      incoming: amount(c, 'incoming'),
      customs: amount(c, 'customs'),
      topups: amount(c, 'topups'),
      outgoing: amount(c, 'outgoing'),
      opening: amount(c, 'opening'),
      overdraft: amount(c, 'overdraft'),
      refund: amount(c, 'refund'),
      excess: amount(c, 'excess'),
    );
  }

  final String balance;
  final String incoming;
  final String customs;
  final String topups;
  final String outgoing;

  /// ΣНакл on the opening balance date (entered in the «Нове підприємство»
  /// wizard from the value in the electronic cabinet).
  final String opening;

  /// ΣОвердрафт.
  final String overdraft;

  /// ΣВідшкод: the refund declared in the filed returns.
  final String refund;

  /// ΣПеревищ: the declared liabilities over the registered documents.
  final String excess;
}

class DeclarationLine {
  const DeclarationLine({
    required this.code,
    required this.label,
    this.base,
    this.vat,
  });

  factory DeclarationLine.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DeclarationLine(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      base: r.optDecimal('base'),
      vat: r.optDecimal('vat'),
    );
  }

  final String code;
  final String label;
  final String? base;
  final String? vat;
}

/// `vat.declaration.get` (main lines of J0200126; the file for the DPS is made
/// by `regforms`).
class VatDeclaration {
  const VatDeclaration({
    required this.lines,
    required this.payable,
    required this.refundable,
    required this.refundAvailable,
    required this.xml,
    this.notes = const [],
    this.filed,
    this.routedCorrections = const [],
    this.settings = const VatReturnSettings(),
    this.dpsForm,
    required this.periodLabel,
    required this.reportPeriod,
    required this.filingDeadline,
    required this.paymentDeadline,
  });

  factory VatDeclaration.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final dps = r.optMap('dps');
    final files = dps == null
        ? const <JsonMap>[]
        : JsonReader(dps).mapList('files');
    return VatDeclaration(
      lines: [for (final l in r.mapList('lines')) DeclarationLine.fromJson(l)],
      payable: r.optDecimal('payable') ?? '0',
      refundable: r.optDecimal('refundable') ?? '0',
      refundAvailable: r.optDecimal('refundAvailable') ?? '0',
      xml: r.stringOr('xml', ''),
      notes: r.notices('notes'),
      filed: switch (r.optMap('filed')) {
        final JsonMap m => VatFiledInfo.fromJson(m),
        null => null,
      },
      routedCorrections: [
        for (final c in r.mapList('routedCorrections'))
          VatRoutedCorrection.fromJson(c),
      ],
      settings: switch (r.optMap('settings')) {
        final JsonMap m => VatReturnSettings.fromJson(m),
        null => const VatReturnSettings(),
      },
      dpsForm: files.isEmpty ? null : JsonReader(files.first).optString('form'),
      periodLabel: r.requireString('periodLabel'),
      reportPeriod: r.requireString('reportPeriod'),
      filingDeadline: r.requireString('filingDeadline'),
      paymentDeadline: r.requireString('paymentDeadline'),
    );
  }

  /// The reporting period in words, from the server: «березень 2027 року», «II
  /// квартал 2027 року» (a ФОП with a quarterly period, п. 202.3 ПКУ). Always
  /// present; never the client's working month.
  final String periodLabel;

  /// The period of the file in «Регламентована звітність»: `2027-03` or
  /// `2027-Q2`, from the server (always present), never the client's working
  /// month.
  final String reportPeriod;

  /// The last day to file and pay (ISO), from the server (always present).
  final String filingDeadline;
  final String paymentDeadline;

  final List<DeclarationLine> lines;
  final String payable;
  final String refundable;

  /// The amount available for a budget refund: line 20 − line 20.1, computed by
  /// the server (`refundAvailable`, п. 200.4 ПКУ); the screen does not
  /// subtract.
  final String refundAvailable;
  final String xml;

  /// Explanations of the server (a negative value carried forward…).
  final List<ServerNotice> notes;

  /// The filed revision of the period and how the books differ from it; `null`
  /// if the period was not filed.
  final VatFiledInfo? filed;

  /// Clarifying calculations whose line 21 difference goes to line 16.2 of this
  /// return.
  final List<VatRoutedCorrection> routedCorrections;

  /// The payer's choice for the negative value of the period.
  final VatReturnSettings settings;

  /// The main form of the DPS package: J0200126, F0200126 for an
  /// individual; `null` when the server sent no preview.
  final String? dpsForm;

  /// Column «ПДВ» of line [code] (`19`, `20.1`), zero when absent.
  Decimal vatOf(String code) {
    for (final l in lines) {
      if (l.code == code) return Decimal.tryParse(l.vat ?? '') ?? Decimal.zero;
    }
    return Decimal.zero;
  }
}

/// A line of the return that differs from the filed revision.
class VatLineDiff {
  const VatLineDiff({
    required this.code,
    this.baseBefore = '0',
    this.baseAfter = '0',
    this.vatBefore = '0',
    this.vatAfter = '0',
    this.delta = '0',
  });

  factory VatLineDiff.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatLineDiff(
      code: r.stringOr('code', ''),
      baseBefore: r.optDecimal('baseBefore') ?? '0',
      baseAfter: r.optDecimal('baseAfter') ?? '0',
      vatBefore: r.optDecimal('vatBefore') ?? '0',
      vatAfter: r.optDecimal('vatAfter') ?? '0',
      delta: r.optDecimal('delta') ?? '0',
    );
  }

  final String code;
  final String baseBefore;
  final String baseAfter;
  final String vatBefore;
  final String vatAfter;

  /// The change of the line as computed by the server (`delta`): in the «ПДВ»
  /// column if that changed, otherwise in the tax base column.
  final String delta;

  /// [delta] as a number, for its sign.
  Decimal get change => Decimal.tryParse(delta) ?? Decimal.zero;
}

/// `filed` of `vat.declaration.get`: the revision in the journal of
/// submissions (a return or a clarifying calculation).
class VatFiledInfo {
  const VatFiledInfo({
    required this.source,
    required this.fileName,
    required this.state,
    this.document,
    this.filedAt,
    this.differs = false,
    this.diff = const [],
  });

  factory VatFiledInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatFiledInfo(
      source:
          VatFiledSource.parse(r.optString('source')) ??
          VatFiledSource.declaration,
      fileName: r.stringOr('fileName', ''),
      state: ReturnState.parse(r.optString('state')) ?? ReturnState.original,
      document: r.optString('document'),
      filedAt: r.optString('filedAt'),
      differs: r.boolOr('differs', false),
      diff: [for (final d in r.mapList('diff')) VatLineDiff.fromJson(d)],
    );
  }

  final VatFiledSource source;
  final String fileName;
  final ReturnState state;

  /// The clarifying calculation, when [source] is `correction`.
  final String? document;
  final String? filedAt;
  final bool differs;
  final List<VatLineDiff> diff;
}

/// A clarifying calculation routed to line 16.2 of a return.
class VatRoutedCorrection {
  const VatRoutedCorrection({
    required this.document,
    required this.number,
    required this.date,
    required this.period,
    required this.amount,
    this.dpsRegNumber,
  });

  factory VatRoutedCorrection.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatRoutedCorrection(
      document: r.stringOr('document', ''),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      period: r.stringOr('period', ''),
      amount: r.optDecimal('amount') ?? '0',
      dpsRegNumber: r.optInt('dpsRegNumber'),
    );
  }

  final String document;
  final String number;
  final String date;
  final String period;
  final String amount;
  final int? dpsRegNumber;
}

/// A budget refund in payment of another tax (line 20.2.2).
class VatRefundPayment {
  const VatRefundPayment({
    required this.tax,
    required this.treasuryAccount,
    required this.amount,
    this.taxName,
  });

  factory VatRefundPayment.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatRefundPayment(
      tax: r.stringOr('tax', ''),
      treasuryAccount: r.stringOr('treasuryAccount', ''),
      amount: r.optDecimal('amount') ?? '0',
    );
  }

  /// Item of the catalog «Податки».
  final String tax;

  /// Its name, resolved by the client.
  final String? taxName;

  /// Account of the Treasury (IBAN).
  final String treasuryAccount;
  final String amount;

  VatRefundPayment withTaxName(String? name) => VatRefundPayment(
    tax: tax,
    treasuryAccount: treasuryAccount,
    amount: amount,
    taxName: name,
  );

  JsonMap toJson() => {
    'tax': tax,
    'treasuryAccount': treasuryAccount,
    'amount': amount,
  };
}

/// `vat.returnSettings`: the payer's choice for the negative value of a
/// month.
class VatReturnSettings {
  const VatReturnSettings({
    this.seaAmount,
    this.taxDebt = '0',
    this.refundToAccount = '0',
    this.refundBankAccount,
    this.refundPayments = const [],
  });

  factory VatReturnSettings.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatReturnSettings(
      seaAmount: r.optDecimal('seaAmount'),
      taxDebt: r.optDecimal('taxDebt') ?? '0',
      refundToAccount: r.optDecimal('refundToAccount') ?? '0',
      refundBankAccount: r.optString('refundBankAccount'),
      refundPayments: [
        for (final p in r.mapList('refundPayments'))
          VatRefundPayment.fromJson(p),
      ],
    );
  }

  /// The п. 200¹.3 ПКУ amount at filing; `null` means the simulator's.
  final String? seaAmount;

  /// Line 20.1 is the lesser of it and line 20.
  final String taxDebt;

  /// Line 20.2.1.
  final String refundToAccount;
  final String? refundBankAccount;

  /// Line 20.2.2.
  final List<VatRefundPayment> refundPayments;

  static bool _zero(String? v) =>
      v == null || (Decimal.tryParse(v)?.isZero ?? v.trim().isEmpty);

  bool get isEmpty =>
      seaAmount == null &&
      _zero(taxDebt) &&
      _zero(refundToAccount) &&
      refundBankAccount == null &&
      refundPayments.isEmpty;

  /// Params of `vat.declarationSettings.set` (without `org` and `period`).
  JsonMap toJson() => {
    'seaAmount': ?seaAmount,
    if (!_zero(taxDebt)) 'taxDebt': taxDebt,
    if (!_zero(refundToAccount)) 'refundToAccount': refundToAccount,
    'refundBankAccount': ?refundBankAccount,
    'refundPayments': [for (final p in refundPayments) p.toJson()],
  };
}

/// `vat.correctionPlan.get`: how the payer corrects a filed return.
class VatCorrectionPlan {
  const VatCorrectionPlan({
    required this.action,
    this.carryMode = VatCarryMode.none,
    this.affectedPeriods = const [],
    this.notes = const [],
  });

  factory VatCorrectionPlan.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatCorrectionPlan(
      action:
          VatCorrectionAction.parse(r.optString('action')) ??
          VatCorrectionAction.none,
      carryMode:
          VatCarryMode.parse(r.optString('carryMode')) ?? VatCarryMode.none,
      affectedPeriods: [for (final p in r.list('affectedPeriods')) '$p'],
      notes: r.notices('notes'),
    );
  }

  /// A clarifying calculation, a «звітна нова» return before the deadline,
  /// or nothing to file.
  final VatCorrectionAction action;
  final VatCarryMode carryMode;
  final List<String> affectedPeriods;
  final List<ServerNotice> notes;
}

/// `vat.deadline.list` row.
class VatDeadline {
  const VatDeadline({
    required this.docId,
    required this.number,
    required this.deadline,
    required this.status,
    required this.rawStatus,
    this.penalty,
  });

  factory VatDeadline.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final raw = r.optString('status');
    return VatDeadline(
      docId: r.requireString('docId'),
      number: r.stringOr('number', ''),
      deadline: r.stringOr('deadline', ''),
      status: erpnStatusOf(raw),
      rawStatus: raw ?? '',
      penalty: r.optString('penalty'),
    );
  }

  final String docId;
  final String number;
  final String deadline;

  /// `null` for a status from a newer server ([erpnStatusOf]).
  final VatErpnStatus? status;
  final String rawStatus;

  /// The penalty for late registration (ПКУ п. 120-1.1), either accrued or
  /// forecast as of today; `null` if none.
  final String? penalty;
}

/// Urgency of a registration deadline relative to the business date.
/// Declared from the most to the least urgent: lists sort by [index].
enum DeadlineState {
  overdue,
  dueToday,
  dueSoon,
  pending,
  done;

  String get label => switch (this) {
    done => 'Виконано',
    overdue => 'Прострочено',
    dueToday => 'Сьогодні останній день',
    dueSoon => 'Скоро строк',
    pending => 'У строк',
  };
}

/// Classifies [deadline] (`YYYY-MM-DD`) on [today]. "Soon" means within
/// [soonDays] calendar days.
({DeadlineState state, int days}) classifyDeadline({
  required String deadline,
  required VatErpnStatus? status,
  required DateTime today,
  int soonDays = 3,
}) {
  final d = DateTime.tryParse(deadline);
  if (d == null) return (state: DeadlineState.pending, days: 0);
  final t = DateTime(today.year, today.month, today.day);
  final days = DateTime.utc(
    d.year,
    d.month,
    d.day,
  ).difference(DateTime.utc(t.year, t.month, t.day)).inDays;
  if (!status.isOpen) return (state: DeadlineState.done, days: days);
  if (days < 0) return (state: DeadlineState.overdue, days: -days);
  if (days == 0) return (state: DeadlineState.dueToday, days: 0);
  if (days <= soonDays) return (state: DeadlineState.dueSoon, days: days);
  return (state: DeadlineState.pending, days: days);
}

/// The display texts for the code kinds of the VAT payer's data table.
extension DataCodeKindTexts on DataCodeKind {
  String get label => switch (this) {
    DataCodeKind.uktzed => 'УКТЗЕД / ДКПП',
    DataCodeKind.kved => 'КВЕД',
  };

  String get hint => switch (this) {
    DataCodeKind.uktzed => 'Товари та послуги, які постачає платник',
    DataCodeKind.kved => 'Види діяльності платника',
  };
}

/// One code of the data table.
class DataCode {
  const DataCode({required this.kind, required this.code});

  factory DataCode.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DataCode(kind: r.stringOr('kind', ''), code: r.stringOr('code', ''));
  }

  /// The wire code of [DataCodeKind].
  final String kind;
  final String code;

  String get kindLabel => DataCodeKind.parse(kind)?.label ?? kind;

  JsonMap toJson() => {'kind': kind, 'code': code};

  @override
  bool operator ==(Object other) =>
      other is DataCode && other.kind == kind && other.code == code;

  @override
  int get hashCode => Object.hash(kind, code);
}

/// «Таблиця даних платника ПДВ» (`vat.dataTable.get` / `set`): codes that
/// lift the volume-based risk criterion of ЄРПН registration.
class VatDataTable {
  const VatDataTable({required this.codes, this.updatedAt});

  factory VatDataTable.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatDataTable(
      codes: [for (final c in r.mapList('codes')) DataCode.fromJson(c)],
      updatedAt: r.optString('updatedAt'),
    );
  }

  final List<DataCode> codes;
  final String? updatedAt;
}

/// One document of `regforms.documents.export` (the ZIP for M.E.Doc).
class MedocExportRow {
  const MedocExportRow({
    required this.docId,
    required this.typeLabel,
    required this.number,
    required this.date,
    required this.outcome,
    required this.outcomeLabel,
    this.fileName,
    this.message,
  });

  factory MedocExportRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return MedocExportRow(
      docId: r.stringOr('docId', ''),
      typeLabel: r.stringOr('typeLabel', ''),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      outcome: RegformBatchOutcome.parse(r.optString('outcome')),
      outcomeLabel: r.stringOr('outcomeLabel', ''),
      fileName: r.optString('fileName'),
      message: r.optString('message'),
    );
  }

  final String docId;
  final String typeLabel;
  final String number;
  final String date;

  /// `null` for an outcome from a newer server.
  final RegformBatchOutcome? outcome;
  final String outcomeLabel;
  final String? fileName;
  final String? message;

  bool get isError => outcome == RegformBatchOutcome.error;
}

/// The answer of `regforms.documents.export`.
class MedocExportResult {
  const MedocExportResult({
    required this.rows,
    required this.message,
    this.fileName,
    this.contentType,
    this.base64,
  });

  factory MedocExportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final d = r.optMap('download');
    final dr = d == null ? null : JsonReader(d);
    return MedocExportResult(
      rows: [for (final row in r.mapList('rows')) MedocExportRow.fromJson(row)],
      message: r.stringOr('message', ''),
      fileName: dr?.optString('fileName'),
      contentType: dr?.optString('contentType'),
      base64: dr?.optString('base64'),
    );
  }

  final List<MedocExportRow> rows;
  final String message;

  /// The ZIP; `null` when no file went into it.
  final String? fileName;
  final String? contentType;
  final String? base64;
}

/// Suppliers' files and the options for checking and importing them
/// (`vat.incomingInvoice.check`, `vat.incomingInvoice.import`: the same
/// params).
class IncomingImportRequest {
  const IncomingImportRequest({
    required this.files,
    this.registrationDate,
    this.createCounterparties = false,
    this.post = true,
  });

  /// The XML or ZIP files, their content in Base64.
  final List<({String name, String base64})> files;
  final String? registrationDate;
  final bool createCounterparties;
  final bool post;

  JsonMap toJson(String org) => {
    'org': org,
    'files': [
      for (final f in files) {'fileName': f.name, 'base64': f.base64},
    ],
    'registrationDate': ?registrationDate,
    'createCounterparties': createCounterparties,
    'post': post,
  };
}

/// One document from the files of `vat.incomingInvoice.check`: what the import
/// will do with it.
class IncomingImportRow {
  const IncomingImportRow({
    required this.file,
    required this.outcome,
    required this.outcomeLabel,
    this.number,
    this.date,
    this.seller,
    this.sellerIpn,
    this.total,
    this.vat,
    this.docId,
    this.docNumber,
    this.counterparty,
    this.purchase,
    this.candidates = 0,
    this.message,
    this.warnings = const [],
  });

  factory IncomingImportRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return IncomingImportRow(
      file: r.stringOr('file', ''),
      outcome: VatImportOutcome.parse(r.optString('outcome')),
      outcomeLabel: r.stringOr('outcomeLabel', ''),
      number: r.optString('number'),
      date: r.optString('date'),
      seller: r.optString('seller'),
      sellerIpn: r.optString('sellerIpn'),
      total: r.optDecimal('total'),
      vat: r.optDecimal('vat'),
      docId: r.optString('docId'),
      docNumber: r.optString('docNumber'),
      counterparty: r.optString(r'counterparty$'),
      purchase: r.optString(r'purchase$'),
      candidates: r.mapList('purchaseCandidates').length,
      message: r.optString('message'),
      warnings: r.notices('warnings'),
    );
  }

  final String file;

  /// `null` for an outcome from a newer server.
  final VatImportOutcome? outcome;
  final String outcomeLabel;
  final String? number;
  final String? date;
  final String? seller;
  final String? sellerIpn;
  final String? total;
  final String? vat;

  /// The document registered before (`EXISTS`).
  final String? docId;
  final String? docNumber;

  /// The counterparty found by the ІПН of the seller (its representation).
  final String? counterparty;

  /// The purchase linked as the basis (its representation).
  final String? purchase;

  /// Purchases offered when none was linked.
  final int candidates;
  final String? message;
  final List<ServerNotice> warnings;

  /// The text of the last column: what happens in addition to the outcome.
  String get note => noteWithNotices([
    ?message,
    if (purchase != null) 'Підстава: $purchase',
    if (purchase == null && candidates > 0)
      'Можливих надходжень: $candidates — оберіть у документі',
  ], warnings);
}

/// The response of `vat.incomingInvoice.check`: one row per document in the
/// files; nothing is written.
class IncomingCheckResult {
  const IncomingCheckResult({
    required this.rows,
    required this.ready,
    required this.message,
  });

  factory IncomingCheckResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return IncomingCheckResult(
      rows: [
        for (final row in r.mapList('rows')) IncomingImportRow.fromJson(row),
      ],
      ready: r.intOr('ready', 0),
      message: r.stringOr('message', ''),
    );
  }

  final List<IncomingImportRow> rows;

  /// The documents the import creates.
  final int ready;
  final String message;
}

/// A document `vat.incomingInvoice.import` created.
class IncomingImportedDocument {
  const IncomingImportedDocument({
    required this.id,
    required this.kind,
    required this.number,
    required this.posted,
    this.supplierNumber,
    this.supplierDate,
    this.counterparty,
    this.total,
    this.state,
    this.warnings = const [],
  });

  factory IncomingImportedDocument.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final state = r.optMap('state');
    return IncomingImportedDocument(
      id: r.stringOr('id', ''),
      kind: VatInvoiceKind.parse(r.optString('kind')),
      number: r.stringOr('number', ''),
      posted: r.boolOr('posted', false),
      supplierNumber: r.optString('supplierNumber'),
      supplierDate: r.optString('supplierDate'),
      counterparty: r.optString(r'counterparty$'),
      total: r.optDecimal('total'),
      state: state == null ? null : JsonReader(state).optString('label'),
      warnings: r.notices('warnings'),
    );
  }

  final String id;

  /// `INVOICE` or `ADJUSTMENT`; `null` for a kind from a newer server.
  final VatInvoiceKind? kind;

  /// The number under which it is registered in the program.
  final String number;
  final bool posted;
  final String? supplierNumber;
  final String? supplierDate;
  final String? counterparty;
  final String? total;

  /// «Не підтверджена обліковими даними» / «Підтверджена …».
  final String? state;
  final List<ServerNotice> warnings;

  /// «ПН» / «РК» of the supplier.
  String get shortKind => switch (kind) {
    VatInvoiceKind.adjustment => 'РК',
    VatInvoiceKind.invoice || null => 'ПН',
  };

  /// The text of the last column.
  String get note =>
      noteWithNotices([if (!posted) 'Чернетка', ?state], warnings);
}

/// The answer of `vat.incomingInvoice.import`: what it created.
class IncomingImportResult {
  const IncomingImportResult({
    required this.documents,
    required this.counterparties,
    required this.message,
    this.problems = const [],
  });

  factory IncomingImportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return IncomingImportResult(
      documents: [
        for (final d in r.mapList('documents'))
          IncomingImportedDocument.fromJson(d),
      ],
      counterparties: [
        for (final c in r.mapList('counterparties'))
          JsonReader(c).stringOr('name', ''),
      ],
      message: r.stringOr('message', ''),
      problems: r.notices('problems'),
    );
  }

  final List<IncomingImportedDocument> documents;

  /// The names of the counterparties created from the file data.
  final List<String> counterparties;
  final String message;

  /// Errors for the files from which the import could not create documents.
  final List<ServerNotice> problems;
}
