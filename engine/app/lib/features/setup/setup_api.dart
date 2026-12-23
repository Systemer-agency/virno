import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/decimal.dart';
import '../../core/json.dart';
import '../../core/models/meta.dart';
import '../../core/models/meta_model.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/models/server_notice.dart';
import '../../core/modules/active_modules.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/storage/key_value_store.dart';
import 'setup_logic.dart';
import 'setup_tax_options.dart';
import 'setup_slots.dart';

/// An object created by `org.create` (`created[]`).
class SetupCreated {
  const SetupCreated({
    required this.kind,
    required this.type,
    required this.id,
    required this.name,
  });

  factory SetupCreated.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SetupCreated(
      kind: r.stringOr('kind', ''),
      type: r.stringOr('type', ''),
      id: r.stringOr('id', ''),
      name: r.stringOr('name', ''),
    );
  }

  /// `catalog`, `document` or `account`.
  final String kind;
  final String type;
  final String id;
  final String name;

  static const _types = {
    'organization': 'Організація',
    'bank_account': 'Банківський рахунок',
    'cash_desk': 'Каса',
    'warehouse': 'Склад',
    'counterparty': 'Контрагент',
    'contract': 'Договір',
    'item': 'Номенклатура',
    'employee': 'Працівник',
    'opening_balance': 'Введення залишків (проведено)',
  };

  /// «Каса: Основна каса». A type the list above does not name gets the name
  /// that a module part gives it ([moduleTypes], `SetupPart.created`: «Введення
  /// залишків ОЗ (проведено)»), or else [typeLabel], its document or catalog
  /// type label from the metadata («Податковий статус: ПС-000001»), never its
  /// code («fop_tax_status: ПС-000001»).
  String describe([
    String? typeLabel,
    Map<String, String> moduleTypes = const {},
  ]) {
    final what =
        _types[type] ??
        moduleTypes[type] ??
        (kind == 'account'
            ? 'Субрахунок'
            : typeLabel ?? (kind == 'document' ? 'Документ' : 'Елемент'));
    return name.isEmpty ? what : '$what: $name';
  }
}

/// An entry of a document the wizard creates (`postings[].entries[]` of
/// `org.create` and `setup.preview`): as the server posts it.
class SetupEntry {
  const SetupEntry({
    required this.dr,
    required this.cr,
    required this.amount,
    this.drSub = const [],
    this.crSub = const [],
    this.content = '',
    this.qty,
    this.curAmount,
    this.currency,
  });

  factory SetupEntry.fromJson(JsonMap json) {
    final r = JsonReader(json);
    List<String> names(String key) => [for (final v in r.list(key)) '$v'];
    return SetupEntry(
      dr: r.stringOr('dr', ''),
      cr: r.stringOr('cr', ''),
      amount: '${r['amount'] ?? '0'}',
      drSub: names('drSub'),
      crSub: names('crSub'),
      content: r.stringOr('content', ''),
      qty: r['qty']?.toString(),
      curAmount: r['curAmount']?.toString(),
      currency: r['currency']?.toString(),
    );
  }

  final String dr;
  final String cr;
  final String amount;
  final List<String> drSub;
  final List<String> crSub;
  final String content;
  final String? qty;
  final String? curAmount;
  final String? currency;

  /// «Петренко О. І., Основний договір з покупцем · Введення залишків
  /// розрахунків»: the analytics, then the content.
  String get describe => [
    [...drSub, ...crSub].where((s) => s.isNotEmpty).join(', '),
    content,
  ].where((s) => s.isNotEmpty).join(' · ');
}

/// The entries of one document the wizard creates (`postings[]`).
class SetupPosting {
  const SetupPosting({
    required this.id,
    required this.type,
    required this.title,
    required this.number,
    required this.date,
    this.entries = const [],
  });

  factory SetupPosting.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SetupPosting(
      id: r.stringOr('id', ''),
      type: r.stringOr('type', ''),
      title: r.stringOr('title', ''),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      entries: [for (final e in r.mapList('entries')) SetupEntry.fromJson(e)],
    );
  }

  final String id;
  final String type;
  final String title;
  final String number;
  final String date;
  final List<SetupEntry> entries;
}

/// A value the server computed for a draft field left blank (`derived[]`), such
/// as the hryvnia amount of a currency sum at the NBU rate or the VAT of an
/// advance. It is shown under the field and never computed by the client.
class SetupDerived {
  const SetupDerived(this.field, this.value, this.note);

  final String field;
  final String value;
  final String note;
}

/// Totals of the opening document (`balance` of `org.create`).
class SetupBalance {
  const SetupBalance(this.dr, this.cr, this.difference);

  final String dr;
  final String cr;
  final String difference;

  bool get balanced => Decimal.tryParse(difference)?.isZero ?? true;
}

/// Result of `org.create` and of `setup.preview` (the same structure: the
/// preview is what the creation posts).
class SetupResult {
  const SetupResult({
    required this.org,
    this.documents = const [],
    this.warnings = const [],
    this.created = const [],
    this.balance,
    this.balanceClosedTo,
    this.postings = const [],
    this.derived = const [],
  });

  factory SetupResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final org = r['org'];
    return SetupResult(
      org: org is Map ? JsonReader(asJsonMap(org)).requireString('id') : '$org',
      documents: [
        for (final d in r.list('documents'))
          d is Map ? JsonReader(asJsonMap(d)).stringOr('id', '') : '$d',
      ],
      warnings: r.notices('warnings'),
      postings: [
        for (final p in r.mapList('postings')) SetupPosting.fromJson(p),
      ],
      derived: [
        for (final v in r.mapList('derived'))
          SetupDerived(
            JsonReader(v).stringOr('field', ''),
            '${v['value'] ?? ''}',
            JsonReader(v).stringOr('note', ''),
          ),
      ],
      created: [for (final c in r.mapList('created')) SetupCreated.fromJson(c)],
      balance: switch (r['balance']) {
        final Map<Object?, Object?> b => SetupBalance(
          '${b['dr'] ?? '0'}',
          '${b['cr'] ?? '0'}',
          '${b['difference'] ?? '0'}',
        ),
        _ => null,
      },
      balanceClosedTo: r.optString('balanceClosedTo'),
    );
  }

  final String org;
  final List<String> documents;

  /// The warnings of the server, with the paths of their fields
  /// (`draft.balances…`).
  final List<ServerNotice> warnings;
  final List<SetupCreated> created;
  final SetupBalance? balance;

  /// The account the profile rule closes the difference of the opening balances
  /// to (`401`, an entrepreneur's own funds): 00 cannot stay unbalanced, so the
  /// 00 check does not apply. `null` if a difference stays on 00 (the server's
  /// rule).
  final String? balanceClosedTo;

  /// The entries of the created documents, as posted.
  final List<SetupPosting> postings;
  final List<SetupDerived> derived;

  /// The value the server computed for the blank field [path] of the draft
  /// (`draft.balances.cash[1].amount`).
  SetupDerived? derivedAt(String path) =>
      derived.where((v) => v.field == path).firstOrNull;
}

/// The wizard's methods. The draft is kept in the database, so closing the
/// browser loses nothing, and the last step creates everything in one
/// transaction. If the server has no `setup.draft.*`, the draft is kept in
/// browser storage.
class SetupApi {
  const SetupApi(this.rpc, this.store, this.parts);

  final Rpc rpc;
  final KeyValueStore store;

  /// The module parts that go with the drafts.
  final SetupParts parts;

  static const localKey = 'setup.draft';

  Future<SetupDraft?> loadDraft() async {
    try {
      final r = await rpc.call('setup.draft.get');
      if (r is! Map) return null;
      final json = asJsonMap(r);
      final inner = json.containsKey('draft') ? json['draft'] : json;
      return inner is Map && inner.containsKey('legalForm')
          ? SetupDraft(parts, asJsonMap(inner))
          : null;
    } on RpcException catch (e) {
      if (e.code != RpcErrorCode.methodNotFound) rethrow;
    }
    final local = store.getString(localKey);
    if (local == null) return null;
    try {
      return SetupDraft(parts, asJsonMap(jsonDecode(local)));
    } on FormatException {
      return null;
    }
  }

  Future<void> saveDraft(SetupDraft draft) async {
    final json = draft.toJson();
    await store.setString(localKey, jsonEncode(json));
    try {
      await rpc.call('setup.draft.set', {'draft': json});
    } on RpcException catch (e) {
      if (e.code != RpcErrorCode.methodNotFound) rethrow;
    }
  }

  Future<void> clearDraft() async {
    await store.remove(localKey);
    try {
      await rpc.call('setup.draft.set', {'draft': null});
    } on RpcException catch (e) {
      if (e.code != RpcErrorCode.methodNotFound) rethrow;
    }
  }

  /// The bank name for [iban], looked up by its МФО
  /// (`org.requisites.validate {iban}`): the name a bank account gets on save.
  /// `null` if the server does not know the bank or cannot be asked.
  Future<String?> bankOfIban(String iban) async {
    try {
      final r = JsonReader(
        asJsonMap(
          await rpc.call('org.requisites.validate', {'iban': iban}),
          'org.requisites.validate',
        ),
      );
      return r.optString('bank');
    } on RpcException {
      return null;
    }
  }

  /// `rates.set {currency, date, rate}`: sets the NBU rate of [currency] from
  /// [date] in the rate register that documents use (Налаштування → Курси
  /// валют).
  Future<void> setNbuRate(String currency, String date, String rate) =>
      rpc.call('rates.set', {'currency': currency, 'date': date, 'rate': rate});

  /// `org.create {draft}`: creates the organization, policy, accounts, cash
  /// desk, warehouse, subaccounts, employees of the salary debts, posted
  /// balances and the lock date, all or nothing. Tax balances get the tax from
  /// the «Податки» catalog as their subconto, and salary debts get the employee
  /// that `org.create` creates (наказ № 291: аналітика 661 за працівниками).
  /// [policyOptions] are the model's accounting policy options
  /// (`policyOptionsProvider`): those the «Облікова політика» step asks go to
  /// `draft.policy` ([setupPolicy]); a ФОП sends none.
  Future<SetupResult> create(
    SetupDraft draft, {
    List<PolicyOptionMeta> policyOptions = const [],
  }) => _run('org.create', draft, policyOptions);

  /// `setup.preview {draft}`: what `org.create` would create and post for the
  /// same draft, since the server runs the creation and rolls it back.
  /// «Підсумок» and the 00 check on «Залишки» show it; a draft field error is
  /// an [RpcException], as with `org.create`. It takes the same [policyOptions]
  /// as [create], so the preview matches the creation.
  Future<SetupResult> preview(
    SetupDraft draft, {
    List<PolicyOptionMeta> policyOptions = const [],
  }) => _run('setup.preview', draft, policyOptions);

  Future<SetupResult> _run(
    String method,
    SetupDraft draft,
    List<PolicyOptionMeta> policyOptions,
  ) async {
    final taxIds = await _taxIds(draft);
    final tables = draft.balanceTables ??= await balanceTables();
    if (draft.isFop) policyOptions = const [];
    return SetupResult.fromJson(
      asJsonMap(
        await rpc.call(method, {
          'draft': setupRequest(
            draft,
            tables: tables,
            taxIds: taxIds,
            policyOptions: policyOptions,
          ),
        }),
        method,
      ),
    );
  }

  /// Ids of the taxes named on the «Податки» tab, by code.
  Future<Map<String, String>> _taxIds(SetupDraft draft) async {
    final needed = taxCodesOf(draft);
    if (needed.isEmpty) return const {};
    final list = JsonReader(
      asJsonMap(
        await rpc.call('catalog.list', {'type': 'tax', 'limit': 500}),
        'catalog.list',
      ),
    );
    final ids = <String, String>{
      for (final t in list.mapList('items'))
        if (t['code'] != null && t['id'] != null)
          t['code'].toString(): t['id'].toString(),
    };
    final missing = [
      for (final code in needed)
        if (!ids.containsKey(code)) wizardTaxOf(draft, code)?.name ?? code,
    ];
    if (missing.isNotEmpty) {
      throw RpcException(
        code: RpcErrorCode.validation,
        message:
            'У довіднику «Податки» немає: ${missing.join(', ')}. Залишки '
            'за податками ведуться за видами податків — додайте податок у '
            'довідник або виберіть інший',
      );
    }
    return ids;
  }

  /// The tax systems and the rates the wizard offers to a kind of person
  /// (`setup.taxOption.list {kind, date, registrationDate}`): the profile rules
  /// and the legal rates on the start of the accounting come from the server,
  /// and the client keeps no list of them; a state registration within the
  /// accounting leaves the rates allowed from it.
  Future<SetupTaxOptions> taxOptions(
    OrgKind kind,
    String? date, {
    String? registrationDate,
  }) async => SetupTaxOptions.fromJson(
    kind,
    asJsonMap(
      await rpc.call('setup.taxOption.list', {
        'kind': kind.wire,
        'date': ?date,
        'registrationDate': ?registrationDate,
      }),
      'setup.taxOption.list',
    ),
    date: date,
    registrationDate: registrationDate,
  );

  /// The accounts of the tables «Капітал і інше» and «Податки» of
  /// «Залишки» (`setup.balanceTables.get`).
  Future<SetupBalanceTables> balanceTables() async =>
      SetupBalanceTables.fromJson(
        asJsonMap(
          await rpc.call('setup.balanceTables.get', const <String, Object?>{}),
          'setup.balanceTables.get',
        ),
      );

  /// The typical values of a new organization with the draft's profile
  /// (`setup.profileDefault.get`), requested with [setupDefaultsParams].
  Future<SetupDefaults> setupDefaults(JsonMap params) async =>
      SetupDefaults.fromJson(
        jsonEncode(params),
        asJsonMap(
          await rpc.call('setup.profileDefault.get', params),
          'setup.profileDefault.get',
        ),
      );
}

final setupApiProvider = Provider<SetupApi>(
  (ref) => SetupApi(
    ref.watch(rpcProvider),
    ref.watch(keyValueStoreProvider),
    setupPartsOf(ref.watch(activeModulesProvider)),
  ),
);

/// The fields of the Дія Сіті resident status: the value fields of
/// `diia_city_status` among the model's information registers.
final setupDiiaCityFieldsProvider = FutureProvider.autoDispose<List<FieldMeta>>(
  (ref) async => infoRegisterValues(await metaModelOf(ref), 'diia_city_status'),
);
