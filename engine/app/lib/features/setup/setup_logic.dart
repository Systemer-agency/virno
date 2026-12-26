import 'dart:convert';

import '../../core/format/currency.dart';
import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/format/requisites.dart';
import '../../core/json.dart';
import '../../core/models/meta.dart';
import '../../core/models/org_profile.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/wire_enum.dart';
import '../../core/validation/iban.dart';
import '../../core/validation/livr_messages.dart';
import 'setup_slots.dart';
import 'setup_tax_options.dart';

/// The wire version of the wizard draft (`setup.draft.*`, `org.create`).
/// Version 2: one table of bank accounts and the kinds of activity on
/// «Реквізити», with money balances referring to the bank accounts. Version 3:
/// the VAT of an advance in a row is only what the accountant typed; the server
/// computes the rest and `setup.preview` shows it ([SetupDraft.migrate]).
const setupDraftVersion = 3;

/// A step of «Нове підприємство»: its name (the keys `setup-step-<name>`,
/// `tab:setup-step-<name>`), label and place among the steps. The core has the
/// steps below; a module adds its own step with its part (`SetupPart.body`, the
/// «ПДВ» step of `vat`). Steps are constants: one step is one object.
final class SetupStep {
  const SetupStep(this.name, this.label, {required this.order});

  final String name;
  final String label;

  /// Steps are ordered by this; core steps are ten apart, so a module step fits
  /// between two of them.
  final int order;

  static const kind = SetupStep('kind', 'Вид суб\'єкта', order: 10);
  static const requisites = SetupStep('requisites', 'Реквізити', order: 20);
  static const tax = SetupStep('tax', 'Система оподаткування', order: 30);
  static const policy = SetupStep('policy', 'Облікова політика', order: 50);
  static const chart = SetupStep('chart', 'План рахунків', order: 60);
  static const start = SetupStep('start', 'Дата початку обліку', order: 70);
  static const balances = SetupStep('balances', 'Залишки', order: 80);
  static const summary = SetupStep('summary', 'Підсумок', order: 90);

  /// The steps of the core, in their order.
  static const core = [
    kind,
    requisites,
    tax,
    policy,
    chart,
    start,
    balances,
    summary,
  ];

  @override
  String toString() => 'SetupStep($name)';
}

/// The steps of draft [d]: those of the core and of the module parts
/// ([SetupParts.steps]) that it asks. A ФОП has no accounting policy or chart
/// of accounts (Закон 996-XIV ст. 2: the law covers legal entities; a ФОП keeps
/// an income book under ПКУ ст. 296). A module step is shown when its part says
/// so (`SetupPart.shown`).
List<SetupStep> setupStepsOf(SetupDraft d) => [
  for (final s in d.parts.steps)
    if (_stepAsked(s, d)) s,
];

bool _stepAsked(SetupStep s, SetupDraft d) {
  if (d.parts.ownStep(s) case final part?) {
    return part.shown?.call(d) ?? true;
  }
  return !d.isFop || (s != SetupStep.policy && s != SetupStep.chart);
}

/// Legal forms of step 1 with their КОПФГ code (ДК 002:2004).
const legalForms = <(String, String, String?)>[
  ('llc', 'Товариство з обмеженою відповідальністю (ТОВ)', '240'),
  ('pe', 'Приватне підприємство (ПП)', '120'),
  ('jsc', 'Акціонерне товариство (АТ)', '230'),
  ('other_legal', 'Інша юридична особа', null),
  ('fop', 'Фізична особа — підприємець (ФОП)', null),
];

/// The profile flags the wizard asks (`profile.<code>`): the large areas of the
/// card. «Є комісія або давальницька сировина» is asked only on the card, so a
/// new organization starts without it.
const setupProfileFlags = {
  'hasInventory',
  'hasProduction',
  'hasRetail',
  'hasEmployees',
  'hasForeignCurrency',
  'hasFixedAssets',
  'hasTransport',
};

/// The wizard draft: a JSON object kept on the server (`setup.draft.set`), so a
/// closed browser loses nothing. `org.create` gets the request built from it
/// ([setupRequest]). Values are addressed by dotted paths
/// (`requisites.fullName`). The draft goes with the [parts] of the modules in
/// the wizard: their fields are a part of it, and they answer what the core
/// asks of them ([vatPayer]).
class SetupDraft {
  SetupDraft(this.parts, [JsonMap? json])
    : data = deepCopyMap(json ?? _defaults(parts)) {
    migrate();
    _productionKved = mainActivityCode(this);
    _foreignSeen = usesForeignCurrency(this);
  }

  final JsonMap data;

  /// The parts of the modules in the wizard (`setupPart`).
  final SetupParts parts;

  /// The main activity code for which the «Виробництво» profile was last
  /// decided ([normalize]): a draft loaded with its КВЕД keeps the accountant's
  /// answer, and a new main manufacturing КВЕД proposes it again.
  String _productionKved = '';

  /// Whether the draft had a currency the last time [normalize] looked.
  bool _foreignSeen = false;

  /// The tax systems and rates the server offers to the draft's kind at its
  /// accounting start (`setup.taxOption.list`); `null` while unknown. Not part
  /// of the draft: the client keeps no list of systems, rates or profile rules.
  SetupTaxOptions? taxOptions;

  /// The typical values of a new organization with the draft's profile
  /// (`setup.profileDefault.get`); `null` while unknown. Not part of the draft.
  SetupDefaults? defaults;

  /// The accounts of «Капітал і інше» and «Податки» (`setup.balanceTables.
  /// get`); `null` while not known. Not a part of the draft.
  SetupBalanceTables? balanceTables;

  /// [defaults] when they are for the profile the draft has now.
  SetupDefaults? get defaultsNow =>
      defaults?.request == jsonEncode(setupDefaultsParams(this))
      ? defaults
      : null;

  /// Whether the wizard asks the profile flag [code] (`hasProduction`): it does
  /// if the flag switches something on for the draft's profile. This is the
  /// server's rule, the same one the organization card shows its flags by
  /// (`setup.profileDefault.get` `switchingFlags`; the client keeps no rule
  /// about which kind of person a flag is for). While the answer for the
  /// current profile is pending, the last one applies; while none is known,
  /// every flag is asked (`org.create` accepts any).
  bool asksFlag(String code) => defaults?.switchingFlags.contains(code) ?? true;

  /// Switches off the profile flags that switch nothing on for the draft's
  /// current profile ([defaultsNow], [asksFlag]): a flag the wizard does not
  /// ask must not stay «так» (a ФОП of group 1 has no «Є наймані працівники»,
  /// пп. 1 п. 291.4 ПКУ). Returns whether anything changed. Part of
  /// [normalize]; run on its own when the typical values arrive.
  bool fitProfileFlags() {
    final known = defaultsNow;
    if (known == null) return false;
    var changed = false;
    for (final f in OrgProfile.profileFlags) {
      if (!known.switchingFlags.contains(f) && flag('profile.$f')) {
        set('profile.$f', false);
        changed = true;
      }
    }
    return changed;
  }

  /// [taxOptions] when they are for the draft kind.
  SetupTaxOptions? get taxOptionsOfKind =>
      taxOptions?.kind == kind ? taxOptions : null;

  /// The chosen system as the server offers it, `null` while not known or
  /// not offered to the kind.
  SetupTaxSystem? get taxSystemOption => taxOptionsOfKind?.system(taxSystem);

  /// The state registration date of a single tax payer (`tax.registrationDate`,
  /// ISO): the first «Податковий статус» starts on it if it falls within the
  /// accounting (the server's `draft.modules.fop.registrationDate`). `null` if
  /// it is not given or the payer is not on the single tax.
  String? get registrationDate {
    if (!paysSingleTax(this)) return null;
    final v = str(registrationDatePath).trim();
    return v.isEmpty ? null : v;
  }

  /// The VAT status the chosen group 3 rate gives (п. 293.3 ПКУ; the server's
  /// rule, `SetupTaxRate.vatPayer`); while the options are unknown, taken from
  /// the rate code (`WITH_VAT`). `null` if there is no rate.
  bool? get rateVatPayer {
    final code = str('tax.singleTaxRate');
    final sys = taxSystemOption;
    if (sys != null) return sys.rates.isEmpty ? null : sys.rate(code)?.vatPayer;
    // Not known yet: the general system has no rate.
    if (code.isEmpty ||
        orgTaxSystem == OrgTaxSystem.general ||
        taxSystem.isEmpty) {
      return null;
    }
    return TaxStatusVatRate.parse(code) == TaxStatusVatRate.withVat;
  }

  /// Whether the chosen system offers the «Резидент Дія Сіті» flag, as the
  /// server says (`setup.taxOption.list` `systems[].diiaCity`; no client rule).
  /// Not offered while the options are unknown.
  bool get diiaCityAllowed => taxSystemOption?.diiaCity ?? false;

  /// A new draft: the initial values of the step fields, step by step, core
  /// first, then the module parts of the step (`SetupPart.defaults`).
  static JsonMap _defaults(SetupParts parts) {
    final out = <String, Object?>{'version': setupDraftVersion};
    for (final step in parts.steps) {
      _coreDefaults[step]?.forEach((k, v) => out[k] = deepCopyJson(v));
      for (final p in parts.at(step)) {
        if (p.defaults case final m?) _merge(out, m);
      }
    }
    return out;
  }

  static final _coreDefaults = <SetupStep, JsonMap>{
    SetupStep.kind: {'legalForm': 'llc'},
    SetupStep.requisites: {'requisites': <String, Object?>{}},
    SetupStep.tax: {
      'tax': {
        'taxSystem': OrgTaxSystem.general.wire,
        // The page fills in `profitTaxPeriod` from the server's typical value
        // of the option (`setup.profileDefault.get`; «рік» for now).
        'applyTaxDifferences': false,
        'singleTaxRate': TaxStatusVatRate.withoutVat.wire,
        'diiaCityResident': false,
        'diiaCityProfitRegime': ProfitRegime.general.wire,
      },
    },
    // The policy options come from the metadata (`meta.policyOptions`,
    // `setup: true`), and the step fills in their defaults. The profile flags
    // are the server's (`setup.profileDefault.get` `profile`): the page fills
    // them in for the draft's kind.
    SetupStep.policy: {'policy': <String, Object?>{}},
    SetupStep.chart: {'subaccounts': <Object?>[]},
    SetupStep.start: {
      'start': {'setLockDate': true},
    },
    SetupStep.balances: {'balances': <String, Object?>{}},
  };

  /// Puts [add] into [into]: a map into a map key by key, any other value
  /// in place.
  static void _merge(JsonMap into, JsonMap add) {
    for (final MapEntry(:key, :value) in add.entries) {
      if (into[key] case final Map<String, Object?> inner
          when value is Map<String, Object?>) {
        _merge(inner, value);
      } else {
        into[key] = deepCopyJson(value);
      }
    }
  }

  Object? get(String path) {
    Object? v = data;
    for (final p in path.split('.')) {
      if (v is! Map) return null;
      v = v[p];
    }
    return v;
  }

  String str(String path) => get(path)?.toString() ?? '';

  bool flag(String path) => get(path) == true;

  void set(String path, Object? value) {
    final parts = path.split('.');
    var m = data;
    for (final p in parts.take(parts.length - 1)) {
      final next = m[p];
      if (next is Map<String, Object?>) {
        m = next;
      } else {
        final created = <String, Object?>{};
        m[p] = created;
        m = created;
      }
    }
    if (value == null || (value is String && value.isEmpty)) {
      m.remove(parts.last);
    } else {
      m[parts.last] = value;
    }
  }

  List<JsonMap> rows(String path) => [
    for (final r in asJsonList(get(path)))
      if (r is Map<String, Object?>) r,
  ];

  /// Stores copies of [rows] (plain `Map<String, Object?>`, so any value
  /// can be written into them later).
  void setRows(String path, List<JsonMap> rows) =>
      set(path, [for (final r in rows) deepCopyMap(r)]);

  String get legalForm => str('legalForm');
  bool get isFop => legalForm == 'fop';

  OrgKind get kind => isFop ? OrgKind.fop : OrgKind.legal;

  /// Whether the organization is a VAT payer (the engine's
  /// `organization.vatPayer`), as the part that asks about it says
  /// ([SetupPart.vatPayer]); not a payer if there is no such part.
  bool get vatPayer => parts.vatPayer(this);

  /// The code of the chosen system as the draft keeps it: empty while none
  /// is chosen, a code of an older client until [migrate].
  String get taxSystem => str('tax.taxSystem');

  /// The chosen system; `null` if none, or a code the server does not offer.
  OrgTaxSystem? get orgTaxSystem => OrgTaxSystem.parse(taxSystem);

  /// The profile flags of the organization the draft will create, as the server
  /// reads them from its draft (`DraftProfile` of `setup.*`). While there is no
  /// organization yet, the metadata conditions over a profile
  /// (`FieldMeta.wordings`, `FieldMeta.applies`) are evaluated against these,
  /// so the wizard words its fields as the organization's card and documents
  /// will.
  Set<ProfileFlag> get profileFacts => {
    if (isFop) ProfileFlag.entrepreneur,
    ?switch (orgTaxSystem) {
      OrgTaxSystem.general => ProfileFlag.generalSystem,
      OrgTaxSystem.single1 => ProfileFlag.singleTax1,
      OrgTaxSystem.single2 => ProfileFlag.singleTax2,
      OrgTaxSystem.single3 => ProfileFlag.singleTax3,
      null => null,
    },
    if (vatPayer) ProfileFlag.vatPayer,
    if (diiaCityAllowed && flag('tax.diiaCityResident'))
      ProfileFlag.diiaCityResident,
    for (final f in OrgProfile.profileFlags)
      if (flag('profile.$f')) ?ProfileFlag.parse(f),
  };

  /// The `organization` catalog type from the metadata (`meta.catalogTypes`);
  /// `null` while unknown. Not part of the draft: its fields provide the labels
  /// and hints of the requisites, worded for the draft's kind ([orgField]).
  CatalogTypeMeta? organizationType;

  /// The `organization` card field [name], worded for the organization the
  /// draft will create (`FieldMeta.wordings` over [profileFacts]): «РНОКПП» for
  /// a ФОП, «Код ЄДРПОУ» for a legal entity. `null` while the metadata is
  /// unknown.
  FieldMeta? orgField(String name) => organizationType?.fields
      .where((f) => f.name == name)
      .firstOrNull
      ?.wordedFor(profileFacts);

  /// The label of the field [name] of the card `organization` for the
  /// draft ([orgField]); [unknown] while the metadata are not known.
  String orgLabel(String name, String unknown) =>
      orgField(name)?.label ?? unknown;

  /// The profit tax regime of a Дія Сіті resident (`tax.diiaCityProfitRegime`);
  /// `null` if not chosen.
  ProfitRegime? get diiaCityProfitRegime =>
      ProfitRegime.parse(str('tax.diiaCityProfitRegime'));

  /// The chosen statements (`policy.reportingFramework`); `null` if none.
  ReportingFramework? get reportingFramework =>
      ReportingFramework.parse(str('policy.reportingFramework'));

  /// First day of the month accounting starts in.
  Period? get startPeriod {
    final s = str('start.date');
    return s.length >= 7 ? Period.tryParse(s.substring(0, 7)) : null;
  }

  /// Balances are entered on the last day of the previous month.
  String? get balancesDate => startPeriod?.previous().toIso;

  /// Migrates a draft saved by an older client (version 1). The IBAN fields of
  /// «Реквізити» and of the parts («ПДВ», [SetupPart.oldBankAccounts]) become
  /// rows of the bank accounts table; an IBAN typed in a money row of the
  /// balances becomes a reference to its row of that table (one value is
  /// entered once); the free-text КВЕД becomes the main row of the kinds of
  /// activity; and the fields the parts no longer have are removed
  /// ([SetupPart.retiredFields]).
  void migrate() {
    final banks = rows('requisites.bankAccounts');
    var next = 0;
    for (final r in banks) {
      final n = int.tryParse('${r['uid'] ?? ''}'.replaceAll('b', '')) ?? 0;
      if (n > next) next = n;
    }
    String uid() => 'b${++next}';
    String norm(Object? v) =>
        (v?.toString() ?? '').replaceAll(RegExp(r'\s'), '').toUpperCase();
    JsonMap bankRow(String iban, {String? kind, String? currency}) {
      for (final r in banks) {
        if (bankIban(r) == iban &&
            bankCurrencyCode(r) == (currency ?? nationalCurrency)) {
          return r;
        }
      }
      final r = <String, Object?>{
        'uid': uid(),
        'iban': iban,
        'kind': kind ?? BankAccountKind.current.wire,
        if (currency != null) ...{'currency': currency, 'currency\$': currency},
      };
      banks.add(r);
      return r;
    }

    final iban = norm(get('requisites.iban'));
    if (iban.isNotEmpty) {
      bankRow(iban)['bankName'] ??= get('requisites.bankName');
    }
    for (final p in parts.all) {
      for (final a
          in p.oldBankAccounts?.call(this) ?? const <SetupBankAccount>[]) {
        final iban = norm(a.iban);
        if (iban.isNotEmpty) bankRow(iban, kind: a.kind);
      }
    }
    final cash = rows('balances.cash');
    var cashChanged = false;
    for (final r in cash) {
      // In a version 1 draft, `BANK_FX` is a bank account in a foreign
      // currency.
      final fx = r['kind'] == 'BANK_FX';
      if (!fx && CashBalanceKind.parse(r['kind']) != CashBalanceKind.bank) {
        continue;
      }
      if (fx) {
        r['kind'] = CashBalanceKind.bank.wire;
        cashChanged = true;
      }
      final typed = norm(r.remove('name'));
      if (typed.isEmpty || r['account'] != null) continue;
      final code = fx
          ? (r['currency']?.toString().trim().toUpperCase() ?? '')
          : '';
      r['account'] = bankRow(
        typed,
        currency: code.isEmpty ? null : code,
      )['uid'];
      cashChanged = true;
    }
    for (final r in banks) {
      r['uid'] ??= uid();
    }
    if (banks.isNotEmpty) setRows('requisites.bankAccounts', banks);
    if (cashChanged) setRows('balances.cash', cash);
    set('requisites.iban', null);
    set('requisites.bankName', null);
    for (final p in parts.all) {
      for (final f in p.retiredFields) {
        set(f, null);
      }
    }
    final kved = str('requisites.kved').trim();
    if (kved.isNotEmpty && rows('requisites.activities').isEmpty) {
      setRows('requisites.activities', [
        {'kved': kved, 'kved\$': kved, 'main': true},
      ]);
    }
    set('requisites.kved', null);
    // The rate of the 3rd group by the code of the server
    // (`setup.taxOption.list`), not by its percent: the percent is a norm on a
    // date.
    final rate = str('tax.singleTaxRate');
    if (rate == '5') set('tax.singleTaxRate', TaxStatusVatRate.withoutVat.wire);
    if (rate == '3') set('tax.singleTaxRate', TaxStatusVatRate.withVat.wire);
    // «Загальна система ФОП» of an older client: the system the server
    // offers is chosen again ([normalize])
    if (taxSystem == 'FOP_GENERAL') set('tax.taxSystem', null);
    // An older draft kept the fields of the step «Облікова політика» at other
    // paths: their values move to the paths of the policy options
    // (`policy.<key>` of `meta.policyOptions`, [setupPolicyPath]).
    for (final (old, path) in const [
      ('policy.assetThreshold', 'policy.assets.assetThreshold'),
      ('policy.mnmaMethod', 'policy.assets.mnmaMethod'),
      ('policy.costAccounts', 'policy.costs.scheme'),
    ]) {
      if (get(old) case final v?) {
        if (get(path) == null) set(path, v);
        set(old, null);
      }
    }
    if (get('policy.revenueAccountGoods') != null) {
      set('policy.revenueAccountGoods', null);
    }
    // Version 3: the «ПДВ з авансу» / «ПК з авансу» field holds only what the
    // accountant typed; the server computes the rest and `setup.preview` shows
    // it. A version 2 draft kept in it the amount the client had computed,
    // marked `advanceVatManual` if typed over; earlier drafts had an amount in
    // «ПК з авансу (644)» typed by hand.
    final version = (data['version'] as num?)?.toInt() ?? 1;
    if (version < 3) {
      for (final table in ['balances.customers', 'balances.suppliers']) {
        final list = rows(table);
        for (final r in list) {
          final typed =
              r['advanceVatManual'] == true ||
              (table == 'balances.suppliers' &&
                  r['vatRegistered'] == true &&
                  !r.containsKey('advanceVatManual') &&
                  draftEntered(r['advanceVat']) != null);
          if (!typed) r.remove('advanceVat');
          r.remove('advanceVatManual');
        }
        if (list.isNotEmpty) setRows(table, list);
      }
      data['version'] = setupDraftVersion;
    }
  }

  /// Keeps the system and rate among those the server offers to the kind
  /// ([taxOptions]): a chosen system the kind may not have becomes the first
  /// one with rates (group 3) or else the first one; a system not chosen yet
  /// stays unchosen; a rate the system does not have becomes its first one.
  /// Returns whether anything changed. Part of [normalize]; run on its own when
  /// the options arrive, as nothing else in the draft changes then.
  bool fitTaxOptions() {
    final before = (taxSystem, str('tax.singleTaxRate'));
    final options = taxOptionsOfKind;
    if (options != null &&
        options.systems.isNotEmpty &&
        taxSystem.isNotEmpty &&
        options.system(taxSystem) == null) {
      final pick = options.systems
          .where((s) => s.rates.isNotEmpty)
          .followedBy(options.systems)
          .first;
      set('tax.taxSystem', pick.code);
    }
    final system = taxSystemOption;
    if (system != null &&
        system.rates.isNotEmpty &&
        system.rate(str('tax.singleTaxRate')) == null) {
      set('tax.singleTaxRate', system.rates.first.code);
    }
    return (taxSystem, str('tax.singleTaxRate')) != before;
  }

  /// Keeps dependent answers consistent after a change: first the system and
  /// rate the server offers ([fitTaxOptions]); then the parts keep theirs
  /// ([SetupPart.normalize]: the VAT status follows from the single tax group
  /// and rate); then the profile flags, keeping those the server says switch
  /// something on ([fitProfileFlags]).
  void normalize() {
    fitTaxOptions();
    for (final p in parts.all) {
      p.normalize?.call(this);
    }
    final kopfg = legalForms.where((f) => f.$1 == legalForm).firstOrNull?.$3;
    if (kopfg != null && str('requisites.kopfg').isEmpty) {
      set('requisites.kopfg', kopfg);
    }
    // A main КВЕД in section C «Переробна промисловість» (divisions 10–33, КВЕД
    // ДК 009:2010) turns «Є виробництво» on once, for any kind of person; the
    // accountant may switch it off (31.09 «Виробництво інших меблів»;
    // fop3_production: 10.71).
    final kved = mainActivityCode(this);
    if (kved != _productionKved) {
      _productionKved = kved;
      if (isManufacturingKved(kved) && asksFlag('hasProduction')) {
        set('profile.hasProduction', true);
      }
    }
    // A bank account or debt in a foreign currency turns «Є операції в
    // іноземній валюті» on once; the accountant may switch it off (a USD
    // account on «Реквізити» must not leave the profile off).
    final foreign = usesForeignCurrency(this);
    if (foreign != _foreignSeen) {
      _foreignSeen = foreign;
      if (foreign) set('profile.hasForeignCurrency', true);
    }
    if (isFop) set('requisites.kopfg', null);
    fitProfileFlags();
  }

  /// Wire form for `setup.draft.set` and `org.create`.
  JsonMap toJson() => {
    ...deepCopyMap(data),
    'version': setupDraftVersion,
    'kind': kind.wire,
  };
}

// --- bank accounts and kinds of activity ------------------------------------

/// The «Реквізити» table of bank accounts (`requisites.bankAccounts`): each
/// bank account of the organization (IBAN, bank, currency, kind) is entered
/// here once, and the money balances refer to its rows.
const bankAccountsTable = 'bankAccounts';

/// The table of kinds of activity (`requisites.activities`): classes of the
/// КВЕД classifier (ДК 009:2010), one of which is the main one.
const activitiesTable = 'activities';

List<JsonMap> bankRows(SetupDraft d) => d.rows('requisites.$bankAccountsTable');

List<JsonMap> activityRows(SetupDraft d) =>
    d.rows('requisites.$activitiesTable');

/// The IBAN of a bank row without spaces, in upper case.
String bankIban(JsonMap r) =>
    (r['iban']?.toString() ?? '').replaceAll(RegExp(r'\s'), '').toUpperCase();

final _currencyCode = RegExp(r'^[A-Za-z]{3}$');

/// The currency code of a bank row (hryvnia if none is chosen): the value is a
/// reference to the «Валюти» catalog shown as «USD Долар США», or a code from a
/// previously saved draft.
String bankCurrencyCode(JsonMap r) {
  final v = r['currency']?.toString().trim() ?? '';
  if (v.isEmpty) return nationalCurrency;
  if (_currencyCode.hasMatch(v)) return v.toUpperCase();
  final shown = (r['currency\$']?.toString() ?? '').trim().split(' ').first;
  return _currencyCode.hasMatch(shown) ? shown.toUpperCase() : nationalCurrency;
}

bool bankForeign(JsonMap r) => !isNationalCurrency(bankCurrencyCode(r));

/// «UA21 3223 1300 … 6600 1, USD»: a bank row as a choice.
String bankRowLabel(JsonMap r) {
  final iban = bankIban(r);
  final shown = iban.isEmpty ? 'IBAN не вказано' : groupIban(iban);
  return '$shown, ${bankCurrencyCode(r)}';
}

/// The bank row a money balance refers to (`account` is its `uid`).
JsonMap? bankRowOf(SetupDraft d, Object? uid) {
  if (uid == null) return null;
  for (final r in bankRows(d)) {
    if ('${r['uid']}' == '$uid') return r;
  }
  return null;
}

final _kvedClassCode = RegExp(r'^\d{2}\.\d{2}$');

/// Whether [code] is the code of a class of КВЕД ДК 009:2010 (`31.09`).
bool isKvedClassCode(String code) => _kvedClassCode.hasMatch(code);

/// The code of a kind of activity (`62.01`): the value is a reference to the
/// classifier shown as «62.01 Комп'ютерне програмування», or a code. A row
/// chosen in the table holds only the id and name («Виробництво інших меблів»)
/// until the wizard asks the classifier for its code
/// (`_SetupWizardPageState._resolveActivityCodes`); until then, the id is
/// returned.
String activityCode(JsonMap r) {
  final v = r['kved']?.toString().trim() ?? '';
  if (isKvedClassCode(v)) return v;
  final shown = (r['kved\$']?.toString() ?? '').trim().split(' ').first;
  return isKvedClassCode(shown) ? shown : v;
}

/// The code of the main kind of activity of the draft (`31.09`), `''` when
/// none is chosen.
String mainActivityCode(SetupDraft d) {
  final main = activitiesMainFirst(d);
  return main.isEmpty ? '' : activityCode(main.first);
}

/// Whether a КВЕД belongs to section C «Переробна промисловість» — divisions
/// 10–33 of КВЕД ДК 009:2010.
bool isManufacturingKved(String code) {
  final division = int.tryParse(code.split('.').first);
  return division != null && division >= 10 && division <= 33;
}

/// The kinds of activity of the draft, the main one first: the only row is
/// the main one.
List<JsonMap> activitiesMainFirst(SetupDraft d) {
  final rows = activityRows(d);
  final main = rows.length == 1
      ? rows
      : [
          for (final r in rows)
            if (r['main'] == true) r,
        ];
  return [
    ...main,
    for (final r in rows)
      if (!main.contains(r)) r,
  ];
}

/// The columns of the «Реквізити» tables ([bankAccountsTable],
/// [activitiesTable]): the fields of the server's model, namely `iban`,
/// `bankName`, `currency`, `kind` of the catalog `bank_account` and the table
/// `activities` of `organization` (`meta.catalogTypes`), or the same fields
/// described here when an older server publishes none. The tables are held as
/// an `organization` form, so their cell pickers use the choice of the
/// organization card.
CatalogTypeMeta requisitesTablesMeta(List<CatalogTypeMeta> types) {
  CatalogTypeMeta? of(String code) =>
      types.where((t) => t.code == code).firstOrNull;
  final bank = of('bank_account');
  const names = ['iban', 'bankName', 'currency', 'kind'];
  final fields = [
    for (final n in names) ?bank?.fields.where((f) => f.name == n).firstOrNull,
  ];
  return CatalogTypeMeta(
    code: 'organization',
    label: 'Організація',
    labelPlural: 'Організації',
    tables: [
      TableMeta(
        name: bankAccountsTable,
        label: 'Банківські рахунки',
        fields: fields.length == names.length ? fields : _bankFields,
      ),
      of('organization')?.table(activitiesTable) ??
          const TableMeta(
            name: activitiesTable,
            label: 'Види діяльності (КВЕД)',
            fields: _activityFields,
          ),
    ],
  );
}

final _bankFields = [
  FieldMeta(
    name: 'iban',
    label: 'IBAN',
    kind: FieldKind.string,
    required: true,
  ),
  FieldMeta(name: 'bankName', label: 'Банк', kind: FieldKind.string),
  FieldMeta(
    name: 'currency',
    label: 'Валюта',
    kind: FieldKind.ref,
    refType: 'currency',
  ),
  FieldMeta(
    name: 'kind',
    label: 'Вид рахунку',
    kind: FieldKind.enum_,
    required: true,
    defaultValue: BankAccountKind.current.wire,
    enumValues: [
      for (final k in BankAccountKind.values)
        EnumValue(value: k.wire, label: k.label),
    ],
  ),
];

const _activityFields = [
  FieldMeta(
    name: 'kved',
    label: 'Вид діяльності (КВЕД)',
    kind: FieldKind.ref,
    refType: 'kved',
    required: true,
  ),
  FieldMeta(
    name: 'main',
    label: 'Основний',
    kind: FieldKind.bool_,
    defaultValue: false,
    exclusive: true,
  ),
];

// --- error attribution --------------------------------------------------------

/// Where the field of an `org.create` error path is entered: the step and the
/// field's key on it (a 1001 error is shown under the field that owns the
/// value, not at the bottom of some default step).
typedef SetupFieldRef = ({SetupStep step, String? field});

/// The wizard field for each `draft.organization` key.
const _organizationFields = {
  'name': 'requisites.shortName',
  'fullName': 'requisites.fullName',
  'edrpou': 'requisites.code',
  'kopfg': 'requisites.kopfg',
  'taxOffice': 'requisites.taxOffice',
  'address': 'requisites.address',
  'phone': 'requisites.phone',
  'email': 'requisites.email',
  'director': 'requisites.directorName',
  'directorName': 'requisites.directorName',
  'accountant': 'requisites.accountantName',
  'accountantName': 'requisites.accountantName',
  'directorRnokpp': 'requisites.directorRnokpp',
  'accountantRnokpp': 'requisites.accountantRnokpp',
  'zip': 'requisites.zip',
  'nameEn': 'requisites.nameEn',
  'addressEn': 'requisites.addressEn',
  'katottg': 'requisites.katottg',
  'koatuu': 'requisites.koatuu',
  'taxSystem': 'tax.taxSystem',
  'reportingFramework': 'policy.reportingFramework',
  'enterpriseCategory': 'policy.reportingFramework',
  'accountingStartDate': 'start.date',
};

/// The fields of the balance rows by the keys of `org.create`.
const _balanceFields = {
  'bankAccount': 'account',
  'cashDesk': 'kind',
  'curAmount': 'amountCur',
};

/// A name of an `org.create` error path with its index: `kveds[0]` →
/// (`kveds`, 0), `organization` → (`organization`, `null`).
typedef SetupPathPart = ({String name, int? index});

/// The names of the error path [path] after `draft.`
/// (`draft.modules.fop.kveds[0]` → `modules`, `fop`, `kveds[0]`).
List<SetupPathPart> setupPathParts(String path) {
  final rest = path.length > 6 ? path.substring(6) : '';
  return [
    for (final s in rest.split('.'))
      (
        name: s.split('[').first,
        index: int.tryParse(RegExp(r'\[(\d+)\]').firstMatch(s)?.group(1) ?? ''),
      ),
  ];
}

/// The cell [f] of the row [i] of the table [table] of «Реквізити»
/// (`activities[0].kved`); the table itself without a row.
String setupTableCell(String table, int? i, String f) =>
    i == null ? table : '$table[$i].$f';

/// The step and field for the `org.create` error [path] in draft [d] (`null` if
/// it is not a path of the draft); the part handles a path of its module
/// ([SetupPart.fieldOfPath]):
/// * `draft.organization.edrpou` → «Реквізити», `requisites.code`;
/// * `draft.bankAccounts[1].iban` → «Реквізити», the cell
///   `bankAccounts[1].iban` of the table of bank accounts (the request sends
///   its rows in order);
/// * `draft.organization.activities[0].kved` → the cell `activities[0].kved`;
/// * `draft.balances.cash[0].bankAccount` → «Залишки», the field `account` of
///   that row (`balances.cash.<uid>.account`);
/// * `draft.diiaCity.statusDate` → «Система оподаткування», the date.
SetupFieldRef? setupFieldOfPath(String? path, SetupDraft d) {
  if (path == null || !path.startsWith('draft')) return null;
  final segments = setupPathParts(path);
  for (final p in d.parts.all) {
    if (p.fieldOfPath?.call(segments, d) case final ref?) return ref;
  }
  final rest = path.length > 6 ? path.substring(6) : '';
  final parts = rest.split('.');
  final head = parts.first;
  final name = head.split('[').first;
  final index = int.tryParse(
    RegExp(r'\[(\d+)\]').firstMatch(head)?.group(1) ?? '',
  );
  final field = parts.length > 1 ? parts[1] : '';
  final fieldName = field.split('[').first;
  final fieldIndex = int.tryParse(
    RegExp(r'\[(\d+)\]').firstMatch(field)?.group(1) ?? '',
  );
  SetupFieldRef at(SetupStep step, [String? f]) => (step: step, field: f);
  switch (name) {
    case 'kind':
      return at(SetupStep.kind);
    case 'organization':
      if (fieldName == 'activities' || fieldName == 'kved') {
        return at(
          SetupStep.requisites,
          setupTableCell(activitiesTable, fieldIndex, 'kved'),
        );
      }
      final key = _organizationFields[fieldName];
      final step = switch (key?.split('.').first) {
        'tax' => SetupStep.tax,
        'policy' => SetupStep.policy,
        'start' => SetupStep.start,
        _ => SetupStep.requisites,
      };
      return at(step, key);
    case 'profile':
      return at(SetupStep.policy);
    case 'policy':
      // An option of the step: its field is named by its path
      // ([setupPolicyPath]); a row of a table option is the option.
      final field = rest.split('[').first;
      return at(SetupStep.policy, parts.length > 1 ? field : null);
    case 'accountingStartDate' || 'lockOpening':
      return at(SetupStep.start, 'start.date');
    case 'bankAccounts':
      return at(
        SetupStep.requisites,
        index == null
            ? null
            : setupTableCell(bankAccountsTable, index, fieldName),
      );
    case 'subaccounts':
      return at(SetupStep.chart);
    case 'balances' when fieldName == 'accounts':
      // A row of «Інші залишки» is a row of «Податки» or «Капітал і інше»
      // ([setupAccountRows]); its sum is the field «Сума».
      final sources = setupAccountRows(d);
      final source = fieldIndex != null && fieldIndex < sources.length
          ? sources[fieldIndex]
          : null;
      final field = switch (parts.length > 2 ? parts[2] : '') {
        'dr' || 'cr' || 'curAmount' || 'qty' => 'amount',
        'account' || 'sub1' when source?.table == 'taxes' => 'tax',
        final f => f,
      };
      return at(
        SetupStep.balances,
        source == null || field.isEmpty
            ? null
            : 'balances.${source.table}.${source.row['uid']}.$field',
      );
    case 'balances':
      final table = fieldName;
      final preStart = table == BalanceTab.preStart.name;
      final rows = preStart ? preStartRows(d) : d.rows('balances.$table');
      // A requisite of the new card (`….counterparty.ipn`) maps to the row's
      // field; its name maps to the field «Покупець» / «Постачальник».
      final rowField = switch (parts.length > 3 ? parts[2] : '') {
        'counterparty' when parts[3] == 'name' => 'counterparty',
        'counterparty' => parts[3],
        // The card of an item or of an employee: its name is the field of the
        // row, its other requisites are fields of their own.
        'item' || 'employee' when parts[3] == 'name' => parts[2],
        'item' || 'employee' => parts[3],
        _ when parts.length <= 2 => '',
        _ when preStart && (parts[2] == 'dr' || parts[2] == 'cr') => 'amount',
        _ => parts.length > 2 ? parts[2] : '',
      };
      final uid = fieldIndex != null && fieldIndex < rows.length
          ? rows[fieldIndex]['uid']
          : null;
      return at(
        SetupStep.balances,
        uid == null || rowField.isEmpty
            ? null
            : 'balances.$table.$uid.${_balanceFields[rowField] ?? rowField}',
      );
    case 'cashDesk' when fieldName == 'limit':
      return at(SetupStep.balances, cashDeskLimitPath);
    case 'cashDesk' || 'warehouse':
      return at(SetupStep.balances);
    case 'diiaCity':
      return at(SetupStep.tax, switch (fieldName) {
        'statusDate' => 'tax.diiaCityStatusDate',
        'specialFrom' => 'tax.diiaCitySpecialFrom',
        'startup' => 'tax.diiaCityStartup',
        'defenceCity' => 'tax.diiaCityDefenceCity',
        _ => null,
      });
    // A path of a module part that no part claims: its values are on the
    // balances.
    case 'modules':
      return at(SetupStep.balances);
  }
  return at(SetupStep.summary);
}

/// The step where the field of an `org.create` error path is entered
/// ([setupFieldOfPath]); `null` for paths outside the draft.
SetupStep? setupStepOfPath(String? path, SetupDraft d) =>
    setupFieldOfPath(path, d)?.step;

// --- validation -------------------------------------------------------------

/// Blocking problems and warnings of a step.
class StepCheck {
  const StepCheck({this.errors = const [], this.warnings = const []});

  final List<String> errors;
  final List<String> warnings;

  bool get ok => errors.isEmpty;
}

final _zip = RegExp(r'^\d{5}$');
final _katottg = RegExp(r'^UA\d{17}$');
final _koatuu = RegExp(r'^\d{10}$');
final _email = RegExp(r'^[^@\s]+@[^@\s]+\.[^@\s]+$');

/// Hint under the signatory fields: the name as in ЄДР or as in the signature,
/// since the forms build the signature themselves.
const signatoryNameHelper =
    'Як у ЄДР або у форматі підпису «Власне ім\'я ПРІЗВИЩЕ»: підпис у '
    'друкованих формах програма складе сама';

/// Whether a signatory name follows the «Власне ім'я ПРІЗВИЩЕ» format (ДСТУ
/// 4163:2020, п. 5.23; Закон № 996-XIV ст. 9 — підписи первинних документів):
/// at least two words, the last one in capitals. The server applies the same
/// rule (`accounting/catalogs/names.rs`, `official_name_ok`).
bool signatoryNameOk(String name) {
  final words = name.trim().split(RegExp(r'\s+'));
  if (words.length < 2) return false;
  final letters = words.last.split('').where(_isLetter).toList();
  return letters.isNotEmpty && letters.every((c) => c == c.toUpperCase());
}

bool _isLetter(String c) => c.toLowerCase() != c.toUpperCase();

/// «Ім'я ПРІЗВИЩЕ» suggested for a name typed «Прізвище Ім'я По батькові»;
/// `null` for a single word.
String? suggestSignatoryName(String full) {
  final words = full.trim().split(RegExp(r'\s+'));
  if (words.length < 2) return null;
  return '${words[1]} ${words[0].toUpperCase()}';
}

/// The warning for a signatory field [label] whose value is not written as a
/// signature (as in ЄДР, «Кейсенко Ірина Сергіївна»): it says what the
/// signature in the forms will be. Not an error (the full name may be entered
/// as in ЄДР, and the program builds the signature form of it); the server's
/// card says the same (`engine.org_signatory_name_as_edr`).
String? signatoryNameWarning(String label, String value) {
  final v = value.trim();
  if (v.isEmpty || signatoryNameOk(v)) return null;
  final signature = suggestSignatoryName(v);
  if (signature == null) return null;
  return '«$label» записано не у форматі підпису: у підписах друкованих '
      'форм буде «$signature»';
}

/// A line of a failed `org.create` or `setup.preview`: its text and the draft
/// path of the field it is about (`null` for the message of the whole draft).
typedef SetupErrorLine = ({String text, String? path});

/// The texts of [setupErrorEntries].
List<String> setupErrorLines(
  String message,
  List<({String? field, String message})> fields,
  SetupDraft draft,
) => [for (final line in setupErrorEntries(message, fields, draft)) line.text];

/// The row a server message starts with («Гроші, рядок 1: …»): the line names
/// the row itself, with the name of its party or item.
final _rowOfMessage = RegExp(r'^[^:]*, рядок \d+: ');

/// Lines shown after a failed `org.create`: the server message once, then
/// each field message with the step it belongs to. A field message the
/// header already repeats is not shown twice.
List<SetupErrorLine> setupErrorEntries(
  String message,
  List<({String? field, String message})> fields,
  SetupDraft draft,
) {
  final out = <SetupErrorLine>[];
  void add(String text, [String? path]) {
    if (text.trim().isEmpty || out.any((l) => l.text == text)) return;
    out.add((text: text, path: path));
  }

  final texts = {for (final f in fields) f.message.trim()};
  if (!texts.contains(message.trim())) add(message);
  for (final f in fields) {
    final row = setupBalanceRowLabel(f.field, draft);
    final text = row == null
        ? f.message
        : f.message.replaceFirst(_rowOfMessage, '');
    add(
      '${setupStepOfPath(f.field, draft)?.label ?? 'Підсумок'}'
      '${row == null ? '' : ', $row'}: $text',
      f.field,
    );
  }
  return out;
}

/// The «Залишки» row an `org.create` error path names, in words: «Покупці,
/// рядок 1 «Northwind Software Inc.»» for
/// `draft.balances.customers[0].counterparty.country` (otherwise «Залишки:
/// Вкажіть код країни…» would name neither the party nor the row); `null` if it
/// is not a balance row of [d].
String? setupBalanceRowLabel(String? path, SetupDraft d) {
  final m = RegExp(r'^draft\.balances\.(\w+)\[(\d+)\]').firstMatch(path ?? '');
  if (m == null) return null;
  var table = m[1]!;
  var i = int.parse(m[2]!);
  // A row of «Інші залишки» is a row of «Податки» or «Капітал і інше»
  // ([setupAccountRows]): «Капітал і інше, рядок 1 «471 Забезпечення…»».
  if (table == 'accounts') {
    final sources = setupAccountRows(d);
    if (i >= sources.length) return null;
    final source = sources[i];
    table = source.table;
    i = d
        .rows('balances.$table')
        .indexWhere((r) => r['uid'] == source.row['uid']);
    if (i < 0) return null;
  }
  final tab = allBalanceTabs(d).where((t) => t.name == table).firstOrNull;
  final rows = table == BalanceTab.preStart.name
      ? preStartRows(d)
      : d.rows('balances.$table');
  if (tab == null || i >= rows.length) return null;
  final row = rows[i];
  final name = switch (tab) {
    BalanceTab.customers || BalanceTab.suppliers => row['counterparty'],
    BalanceTab.stock => row['item'],
    BalanceTab.taxes => wizardTaxOf(d, row['tax']?.toString())?.name,
    BalanceTab.equity =>
      d.balanceTables?.equityAccount(row['account'])?.label ?? row['account'],
    _ => d.parts.tab(tab)?.rowName?.call(row),
  }?.toString().trim();
  return '${tab.label}, рядок ${i + 1}'
      '${name == null || name.isEmpty ? '' : ' «$name»'}';
}

/// The «Залишки» tab whose row holds the draft field [key]
/// (`balances.customers.<uid>.country`, [setupFieldOfPath]); `null` if it is
/// not a field of a balance row.
BalanceTab? balanceTabOfField(String key, SetupDraft d) {
  final parts = key.split('.');
  if (parts.length < 3 || parts.first != 'balances') return null;
  return allBalanceTabs(d).where((t) => t.name == parts[1]).firstOrNull;
}

/// The problems of the bank accounts table rows, keyed by cell
/// (`bankAccounts[1].iban`) for the grid and listed under the step. Each row
/// needs an IBAN, checked by the IBAN rules of the server's schema
/// ([ibanRules], the single IBAN policy). An account is the pair (IBAN,
/// currency), so the same pair twice is an error.
Map<String, String> bankAccountProblems(SetupDraft d, {Object? ibanRules}) {
  final out = <String, String>{};
  final seen = <String, int>{};
  final rows = bankRows(d);
  for (var i = 0; i < rows.length; i++) {
    final r = rows[i];
    final key = '$bankAccountsTable[$i].iban';
    String row(String m) => 'Банківські рахунки, рядок ${i + 1}: $m';
    final iban = r['iban']?.toString() ?? '';
    if (iban.trim().isEmpty) {
      out[key] = row('вкажіть IBAN або видаліть рядок');
      continue;
    }
    if (ibanError(iban, rules: ibanRules) case final e?) {
      out[key] = row(e);
      continue;
    }
    final pair = '${bankIban(r)}/${bankCurrencyCode(r)}';
    if (seen[pair] case final first?) {
      out[key] = row(
        'рахунок ${groupIban(bankIban(r))} у валюті ${bankCurrencyCode(r)} уже '
        'вказано в рядку ${first + 1}',
      );
    } else {
      seen[pair] = i;
    }
    if (BankAccountKind.parse(r['kind']) == BankAccountKind.vat &&
        bankForeign(r)) {
      out['$bankAccountsTable[$i].currency'] = row(
        'електронний рахунок у СЕА ПДВ ведеться лише в гривні',
      );
    }
  }
  return out;
}

/// The problems of the kinds of activity, keyed by cell (`activities[0].kved`)
/// or by the table: every row names a class and one row is the main one; a
/// single tax payer names at least one (the income from an activity outside the
/// register is taxed at 15 %, п. 293.4 ПКУ).
Map<String, String> activityProblems(SetupDraft d) {
  final out = <String, String>{};
  final rows = activityRows(d);
  for (var i = 0; i < rows.length; i++) {
    if ((rows[i]['kved']?.toString().trim() ?? '').isEmpty) {
      out['$activitiesTable[$i].kved'] =
          'Види діяльності, рядок ${i + 1}: виберіть клас КВЕД';
    }
  }
  final mains = rows.where((r) => r['main'] == true).length;
  if (rows.length > 1 && mains != 1) {
    out[activitiesTable] = mains == 0
        ? 'Види діяльності: позначте основний вид діяльності'
        : 'Види діяльності: основний вид діяльності — лише один';
  }
  if (rows.isEmpty && d.isFop && paysSingleTax(d)) {
    out[activitiesTable] =
        'Вкажіть основний вид діяльності (КВЕД): дохід від діяльності, не '
        'зазначеної в реєстрі платників єдиного податку, оподатковується за '
        'ставкою 15 % (п. 293.4 ПКУ)';
  }
  return out;
}

StepCheck checkStep(SetupStep step, SetupDraft d) {
  final errors = <String>[];
  final warnings = <String>[];
  switch (step) {
    case SetupStep.kind:
      if (!legalForms.any((f) => f.$1 == d.legalForm)) {
        errors.add('Виберіть вид суб\'єкта');
      }
    case SetupStep.requisites:
      final full = d.str('requisites.fullName').trim();
      if (full.length < 3 || full.length > 500) {
        errors.add('Повне найменування — від 3 до 500 символів');
      }
      final short = d.str('requisites.shortName').trim();
      if (short.isEmpty) errors.add('Вкажіть скорочене найменування');
      if (short.length > 150) {
        errors.add('Скорочене найменування — до 150 символів');
      }
      final code = d.str('requisites.code').trim();
      // The code of the kind: the РНОКПП of a ФОП (10 digits), the ЄДРПОУ of a
      // legal entity (8); its name is the label of the card.
      final codeLabel = d.orgLabel('edrpou', 'Код');
      final (digits, warning) = d.isFop
          ? (10, rnokppWarning(code))
          : (8, edrpouWarning(code));
      if (!RegExp('^\\d{$digits}\$').hasMatch(code)) {
        errors.add('$codeLabel має містити $digits цифр');
      } else if (warning case final w?) {
        warnings.add('$codeLabel: $w');
      }
      errors.addAll(activityProblems(d).values);
      if (d.str('requisites.address').trim().isEmpty) {
        errors.add('Не заповнено поле «${d.orgLabel('address', 'Адреса')}»');
      }
      if (!d.isFop) {
        // Signatures of primary documents: Закон 996-XIV ст. 9.
        if (d.str('requisites.directorName').trim().isEmpty) {
          errors.add('Вкажіть керівника (для підписів документів)');
        }
        if (d.str('requisites.accountantName').trim().isEmpty) {
          errors.add('Вкажіть головного бухгалтера (для підписів документів)');
        }
      }
      // A name as in ЄДР is accepted, since the forms build the signature
      // themselves; it is only a warning, as on the server's card.
      for (final (path, label) in [
        ('requisites.directorName', d.orgLabel('directorName', 'Підписант')),
        if (!d.isFop) ('requisites.accountantName', 'Головний бухгалтер'),
      ]) {
        if (signatoryNameWarning(label, d.str(path)) case final w?) {
          warnings.add(w);
        }
      }
      // A ФОП is not asked for these РНОКПП: their own РНОКПП is the code.
      for (final (path, label) in [
        if (!d.isFop) ...const [
          ('requisites.directorRnokpp', 'РНОКПП керівника'),
          ('requisites.accountantRnokpp', 'РНОКПП головного бухгалтера'),
        ],
      ]) {
        final v = d.str(path).trim();
        if (v.isEmpty) continue;
        if (!RegExp(r'^\d{10}$').hasMatch(v)) {
          errors.add('$label має містити 10 цифр');
        } else if (rnokppWarning(v) case final w?) {
          warnings.add('$label: $w');
        }
      }
      final zip = d.str('requisites.zip').trim();
      if (zip.isNotEmpty && !_zip.hasMatch(zip)) {
        errors.add('Поштовий індекс — 5 цифр');
      }
      // Кодифікатор адміністративно-територіальних одиниць (наказ Мінрегіону
      // від 26.11.2020 № 290): «UA» і 17 цифр.
      final katottg = d.str('requisites.katottg').trim().toUpperCase();
      if (katottg.isNotEmpty && !_katottg.hasMatch(katottg)) {
        errors.add('Код КАТОТТГ має формат UA і 17 цифр');
      }
      final koatuu = d.str('requisites.koatuu').trim();
      if (koatuu.isNotEmpty && !_koatuu.hasMatch(koatuu)) {
        errors.add('Код КОАТУУ — 10 цифр');
      }
      errors.addAll(bankAccountProblems(d).values);
      final email = d.str('requisites.email').trim();
      if (email.isNotEmpty && !_email.hasMatch(email)) {
        errors.add('Електронна пошта має вигляд name@example.com');
      }
    case SetupStep.tax:
      // The rules of the profile are the server's (`setup.taxOption.list`): a
      // system it does not offer to the kind, or one that excludes employees.
      // `org.create` checks the rest by the same rule.
      final options = d.taxOptionsOfKind;
      final system = d.taxSystemOption;
      if (d.taxSystem.isEmpty || (options != null && system == null)) {
        errors.add('Виберіть систему оподаткування');
      }
      if (system?.employeesRefusal case final refusal?
          when d.flag('profile.hasEmployees')) {
        errors.add(
          '$refusal: зніміть «Є наймані працівники» або виберіть іншу систему',
        );
      }
      if (diiaCityResident(d)) {
        if (d.str('tax.diiaCityStatusDate').isEmpty) {
          errors.add('Вкажіть дату внесення до реєстру резидентів Дія Сіті');
        }
        if (diiaCitySpecialFromError(d) case final m?) {
          errors.add('Особливі умови з: $m');
        }
      }
    case SetupStep.policy:
      errors.addAll(setupVacationReserveProblems(d));
    case SetupStep.chart:
      final seen = <String>{};
      for (final r in d.rows('subaccounts')) {
        final code = r['code']?.toString().trim() ?? '';
        final parent = r['parent']?.toString().trim() ?? '';
        if (code.isEmpty || (r['name']?.toString().trim() ?? '').isEmpty) {
          errors.add('Субрахунок: заповніть код і назву');
          continue;
        }
        if (parent.isEmpty || !code.startsWith(parent) || code == parent) {
          errors.add(
            'Субрахунок $code має починатися з коду рахунку вищого рівня',
          );
        }
        if (!seen.add(code)) errors.add('Субрахунок $code введено двічі');
        if (asJsonList(r['subconto']).length > 3) {
          errors.add('Субрахунок $code: не більше 3 видів аналітики');
        }
      }
    case SetupStep.start:
      if (d.startPeriod == null) errors.add('Вкажіть місяць початку обліку');
    case SetupStep.balances:
      // The balance of 00 and the checks of the core rows come from
      // `setup.preview`, which the step shows.
      final c = balanceRowChecks(d);
      warnings.addAll(c.warnings);
      errors.addAll(c.errors);
    case SetupStep.summary:
      for (final s in setupStepsOf(d)) {
        if (s == SetupStep.summary) continue;
        final r = checkStep(s, d);
        errors.addAll(r.errors.map((e) => _withStep(s, e)));
        warnings.addAll(r.warnings.map((e) => _withStep(s, e)));
      }
    case _:
      // A module step: its part checks it below.
      break;
  }
  // What the parts of the step check, after the core.
  for (final p in d.parts.at(step)) {
    if (p.check?.call(d) case final r?) {
      errors.addAll(r.errors);
      warnings.addAll(r.warnings);
    }
  }
  return StepCheck(errors: errors, warnings: warnings);
}

/// A message of [step] on the summary step, prefixed with the step name unless
/// the message already begins with it («Залишки не збалансовані…» stays as is
/// rather than «Залишки: Залишки не збалансовані…»).
String _withStep(SetupStep step, String message) {
  final label = step.label;
  final named =
      message == label ||
      message.startsWith('$label ') ||
      message.startsWith('$label:');
  return named ? message : '$label: $message';
}

// --- enterprise category ----------------------------------------------------

/// The enterprise category under Закон 996-XIV ч. 2 ст. 2: a category applies
/// when at least two of its three criteria are met (balance sheet assets and
/// net revenue in euros, average number of employees). Thresholds (unverified):
/// micro 350 000 / 700 000 / 10; small 4 000 000 / 8 000 000 / 50; medium
/// 20 000 000 / 40 000 000 / 250.
StatementsCategory? enterpriseCategory({
  required Decimal? assetsEur,
  required Decimal? revenueEur,
  required int? employees,
}) {
  if (assetsEur == null || revenueEur == null || employees == null) {
    return null;
  }
  bool fits(int assets, int revenue, int staff) {
    var n = 0;
    if (assetsEur <= Decimal.fromInt(assets)) n++;
    if (revenueEur <= Decimal.fromInt(revenue)) n++;
    if (employees <= staff) n++;
    return n >= 2;
  }

  if (fits(350000, 700000, 10)) return StatementsCategory.micro;
  if (fits(4000000, 8000000, 50)) return StatementsCategory.small;
  if (fits(20000000, 40000000, 250)) return StatementsCategory.medium;
  return StatementsCategory.large;
}

/// Statements set of a category (НП(С)БО 25 for micro and small, НП(С)БО 1
/// for the rest).
ReportingFramework frameworkForCategory(StatementsCategory? category) =>
    switch (category) {
      StatementsCategory.micro => ReportingFramework.micro,
      StatementsCategory.small || null => ReportingFramework.small,
      StatementsCategory.medium ||
      StatementsCategory.large => ReportingFramework.full,
    };

/// The category in the note of the step «Облікова політика» («Категорія:
/// мале підприємство.»).
extension StatementsCategorySetupLabel on StatementsCategory {
  String get setupLabel => switch (this) {
    StatementsCategory.micro => 'мікропідприємство',
    StatementsCategory.small => 'мале підприємство',
    StatementsCategory.medium => 'середнє підприємство',
    StatementsCategory.large => 'велике підприємство',
  };
}

/// The statements in the wizard: [setupLabel] is the choice on the «Облікова
/// політика» step with its norm, [forms] the forms shown in the note and the
/// summary.
extension ReportingFrameworkSetupLabel on ReportingFramework {
  String get setupLabel => switch (this) {
    ReportingFramework.micro => 'Мікро: ф. № 1-мс і № 2-мс (НП(С)БО 25)',
    ReportingFramework.small => 'Мале: ф. № 1-м і № 2-м (НП(С)БО 25)',
    ReportingFramework.full => 'Повна: ф. № 1–5 (НП(С)БО 1)',
  };

  String get forms => switch (this) {
    ReportingFramework.micro => 'ф. № 1-мс/2-мс',
    ReportingFramework.small => 'ф. № 1-м/2-м',
    ReportingFramework.full => 'ф. № 1–5',
  };
}

// --- opening balances -------------------------------------------------------

// The side of a row of «Капітал і інше» and of «Обороти до початку обліку»
// (`balances.equity[].side`, `balances.preStart[].side` of the draft) is the
// server's `SetupBalanceSide` (`setup.balanceTables.get`): `org.create` gets
// the amount as `dr` or `cr`.

/// The state of a row of «Податки» (`balances.taxes[].side` of the draft): a
/// debt to the budget (credit of 64x) or an overpayment (debit). These codes
/// are the client's own, unlike those of the server's [SetupBalanceSide].
enum DraftTaxSide {
  debt,
  overpaid;

  static DraftTaxSide? parse(Object? wire) => parseWire(values, wire);
}

/// The limit of the cash desk on «Залишки → Гроші» (`cashDesk.limit` of
/// `org.create`).
const cashDeskLimitPath = 'cashDesk.limit';

/// A tab of the balances step: its name (`setup-balances-<name>`, the rows
/// `balances.<name>`), its label and its place among the tabs. The core has
/// the tabs below; a module adds its own with its part
/// ([SetupBalanceTab]). The tabs are constants: one tab is one object.
final class BalanceTab {
  const BalanceTab(
    this.name,
    this.label, {
    required this.order,
    this.notInAccounts = false,
  });

  final String name;
  final String label;

  /// The tabs go by it, and so do their entries, checks and rows of
  /// `org.create`; those of the core are ten apart.
  final int order;

  /// The tab holds what the account balances do not (the income of the year),
  /// so a transfer of balances from another program does not bring it.
  final bool notInAccounts;

  static const cash = BalanceTab('cash', 'Гроші', order: 10);
  static const customers = BalanceTab('customers', 'Покупці', order: 20);
  static const suppliers = BalanceTab('suppliers', 'Постачальники', order: 30);
  static const stock = BalanceTab('stock', 'Запаси', order: 40);
  static const taxes = BalanceTab('taxes', 'Податки', order: 60);
  static const equity = BalanceTab('equity', 'Капітал і інше', order: 70);

  /// «Обороти з 1 січня»: the turnovers of the income and expense accounts
  /// (classes 7–9) from 1 January to the day before the start, for an
  /// organization that starts after 1 January (the document «Обороти до початку
  /// обліку», [asksPreStart]). The account balances do not hold them.
  static const preStart = BalanceTab(
    'preStart',
    'Обороти з 1 січня',
    order: 76,
    notInAccounts: true,
  );
  static const assets = BalanceTab('assets', 'ОЗ і НМА', order: 80);

  /// The tabs of the core, in their order.
  static const core = [
    cash,
    customers,
    suppliers,
    stock,
    taxes,
    equity,
    preStart,
    assets,
  ];

  @override
  String toString() => 'BalanceTab($name)';
}

/// Every «Залишки» tab of draft [d], shown or not: those of the core and of the
/// parts, in order.
List<BalanceTab> allBalanceTabs(SetupDraft d) => byOrder([
  for (final t in BalanceTab.core) (t.order, t),
  for (final t in d.parts.tabs) (t.tab.order, t.tab),
]);

/// Whether the wizard sets the period lock on the balances date: asked on
/// «Початок обліку», unless a part defers it ([SetupPart.lockDeferred]: the
/// balances come from BAS / 1С, and the lock would reject the migration on that
/// date).
bool setsLockDate(SetupDraft d) =>
    d.flag('start.setLockDate') && lockDeferredOf(d) == null;

/// Why the lock on the balances date waits, as the first part that defers it
/// says; `null` if it does not wait.
String? lockDeferredOf(SetupDraft d) {
  for (final p in d.parts.all) {
    if (p.lockDeferred?.call(d) case final why?) return why;
  }
  return null;
}

/// An amount of the draft (`"1500.00"`, typed `1 500`), zero when there is
/// none.
Decimal draftAmount(Object? v) =>
    Decimal.tryParse(v?.toString().replaceAll(' ', '') ?? '') ?? Decimal.zero;

/// The foreign currency of a customer or supplier row (`USD`); `null` for
/// hryvnias.
String? settlementCurrency(JsonMap r) {
  final code = r['currency']?.toString().trim().toUpperCase() ?? '';
  return foreignCurrency(code);
}

/// The upper-case country of registration of the party of a customer or
/// supplier row (`US`); `null` if not given.
String? settlementCountry(JsonMap r) {
  final code = r['country']?.toString().trim().toUpperCase() ?? '';
  return code.isEmpty ? null : code;
}

/// The warning under the wizard's «Код КАТОТТГ» for the code of Київ or
/// Севастополь as a whole city, without its district, while Держстат and the
/// report on ЄСВ and ПДФО want the district. The same warning as on the
/// organization card (server `organization_warnings`, Кодифікатор, наказ
/// Мінрегіону від 26.11.2020 № 290, unverified).
String? katottgWarning(String code) {
  final m = RegExp(r'^UA(\d{17})$').firstMatch(code.trim());
  if (m == null) return null;
  final digits = m.group(1)!;
  final name = switch (digits.substring(0, 2)) {
    '80' => 'Києва',
    '85' => 'Севастополя',
    _ => null,
  };
  if (name == null || digits.substring(10, 12) != '00') return null;
  return 'Код за КАТОТТГ — це код міста $name в цілому: для звітності до '
      'Держстату (1-ПВ, 3-борг, 9-ЗЕЗ) і звіту з ЄСВ та ПДФО потрібен код '
      'району міста, у якому організація розташована, наприклад '
      'UA80000000000719633 — Подільський район м. Києва';
}

/// The warning under «Код КОАТУУ (для фінансової звітності)» of a legal entity
/// without it: HKOATUU is required in the XSD of the financial statements to
/// ДПС (J0900108, J0901107, J0901205, J0901301). The same warning as on the
/// organization card. What a company registered after КОАТУУ was cancelled puts
/// there is an open question, so the warning only names the field.
const koatuuMissingWarning =
    'Не заповнено код за КОАТУУ: без нього фінансова звітність до ДПС '
    '(форми № 1, 2, 1-м, 2-м, 1-мс, 2-мс) не пройде перевірку — поле '
    'HKOATUU у ній обов\'язкове. Його можна внести й пізніше в картці '
    'організації';

/// The currency of the money balance [r] on a bank account in a currency
/// (`USD`), `null` for the cash desk and an account in hryvnias.
String? cashRowCurrency(SetupDraft d, JsonMap r) {
  if (CashBalanceKind.parse(r['kind']) != CashBalanceKind.bank) return null;
  final bank = bankRowOf(d, r['account']);
  return bank != null && bankForeign(bank) ? bankCurrencyCode(bank) : null;
}

/// A tax of the seeded «Податки» catalog offered on the «Податки» tab. The
/// opening balance of a tax account (64, 65) is kept by tax (наказ Мінфіну
/// № 291: аналітичний облік рахунку 64 — за видами податків), so the row is
/// posted with the tax as the first subconto, on the account of the tax card
/// ([SetupBalanceTables.taxAccount]). The engine seeds [coreWizardTaxes]; a
/// module that seeds its own taxes offers them through its part
/// ([SetupPart.taxes]).
class WizardTax {
  const WizardTax(this.code, this.name, {this.kinds = _both, this.applies});

  final String code;
  final String name;

  /// Entity kinds the tax applies to.
  final Set<OrgKind> kinds;

  /// Whether the draft pays the tax beyond its [kinds] (the tax system, the VAT
  /// payer); `null` means every draft of those kinds.
  final bool Function(SetupDraft d)? applies;

  static const _both = {OrgKind.legal, OrgKind.fop};

  /// Offered to the entity of [d].
  bool offeredTo(SetupDraft d) =>
      kinds.contains(d.kind) && (applies?.call(d) ?? true);
}

/// Codes and accounts of the catalog `tax` seeded by the engine
/// (`Tax::PDFO`… in `accounting/catalogs/seed.rs`): the profit tax only on
/// the general system (ПКУ розд. III), ПДВ only for a VAT payer.
const coreWizardTaxes = <WizardTax>[
  WizardTax('pdfo', 'ПДФО'),
  WizardTax('military_levy', 'Військовий збір'),
  WizardTax('esv', 'ЄСВ'),
  WizardTax('vat', 'ПДВ', applies: _vatPayer),
  WizardTax(
    'profit_tax',
    'Податок на прибуток',
    kinds: {OrgKind.legal},
    applies: onGeneralSystem,
  ),
];

bool _vatPayer(SetupDraft d) => d.vatPayer;

/// The draft is on the general system of taxation.
bool onGeneralSystem(SetupDraft d) => d.orgTaxSystem == OrgTaxSystem.general;

/// The draft pays the single tax (any group; ПКУ гл. 1 розд. XIV).
bool paysSingleTax(SetupDraft d) => d.orgTaxSystem?.isSingleTax ?? false;

/// The catalog taxes the wizard knows: the engine's, then those of the module
/// parts, in order.
List<WizardTax> wizardTaxesOf(SetupDraft d) => [
  ...coreWizardTaxes,
  for (final p in d.parts.all) ...p.taxes,
];

WizardTax? wizardTaxOf(SetupDraft d, String? code) =>
    wizardTaxesOf(d).where((t) => t.code == code).firstOrNull;

/// Taxes offered to the entity of the draft, by its kind, tax system and
/// VAT status.
List<WizardTax> wizardTaxOptions(SetupDraft d) => [
  for (final t in wizardTaxesOf(d))
    if (t.offeredTo(d)) t,
];

/// Whether the draft has balance rows with an amount entered on any tab, of the
/// core or of a part (a transfer from BAS / 1С would double them).
bool hasBalanceRows(SetupDraft d) => allBalanceTabs(d).any(
  (t) =>
      !t.notInAccounts &&
      d
          .rows('balances.${t.name}')
          .any(
            (r) => const [
              'amount',
              'amountCur',
              'debt',
              'advance',
              'qty',
            ].any((k) => draftEntered(r[k]) != null),
          ),
);

/// The row checks the server cannot make: a tax of «Податки» chosen from the
/// list (an older draft may have a free-text one), then those of the module
/// parts' tabs ([SetupBalanceTab.control]: the employee and the РНОКПП of a
/// salary debt), in tab order. The balance of 00, the VAT, the hryvnias and the
/// other row checks are the server's: `setup.preview`.
StepCheck balanceRowChecks(SetupDraft d) {
  final warnings = <String>[];
  final errors = <String>[];
  void add(StepCheck c) {
    warnings.addAll(c.warnings);
    errors.addAll(c.errors);
  }

  StepCheck taxes(SetupDraft d) {
    final options = {for (final t in wizardTaxOptions(d)) t.code};
    return StepCheck(
      errors: [
        if (d
            .rows('balances.taxes')
            .any(
              (r) =>
                  draftEntered(r['amount']) != null &&
                  !options.contains(r['tax']?.toString()),
            ))
          'Податки: виберіть податок зі списку в кожному рядку',
      ],
    );
  }

  for (final control in byOrder([
    (BalanceTab.taxes.order, taxes),
    for (final t in d.parts.tabs)
      if (t.control case final control?) (t.tab.order, control),
  ])) {
    add(control(d));
  }
  return StepCheck(errors: errors, warnings: warnings);
}

/// The document that the opening balances of fixed and intangible assets are
/// entered with after creation (the wizard has no table for them), as named in
/// the «ОЗ і НМА» menu.
const assetOpeningDocument = 'Введення залишків необоротних активів';

// --- org.setup request ------------------------------------------------------

/// An account offered on «Капітал і інше» (`setup.balanceTables.get`
/// `equity.accounts[]`): a leaf account of class 4 of the chart of наказ
/// Мінфіну № 291 (balances are posted only to leaf accounts), or the account a
/// module enters in parts (471 with «у т. ч. ЄСВ», when the vacation reserve is
/// on).
class SetupOpeningAccount {
  const SetupOpeningAccount({
    required this.account,
    required this.name,
    required this.side,
    this.fields = const [],
    this.policyOption,
  });

  factory SetupOpeningAccount.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SetupOpeningAccount(
      account: r.stringOr('account', ''),
      name: r.stringOr(r'account$', ''),
      side:
          SetupBalanceSide.parse(r.optString('side')) ??
          SetupBalanceSide.credit,
      fields: [
        for (final f in r.mapList('fields'))
          (
            key: JsonReader(f).stringOr('key', ''),
            label: JsonReader(f).stringOr('label', ''),
          ),
      ],
      policyOption: r.optString('policyOption'),
    );
  }

  final String account;
  final String name;

  /// The side of its usual balance, which is the side of a new row on it.
  final SetupBalanceSide side;

  /// The fields its row asks for besides the balance (`esv` «у т. ч. ЄСВ» of
  /// 471, НП(С)БО 11 п. 13), sent with the row as entered.
  final List<({String key, String label})> fields;

  /// The accounting policy option the account is offered with
  /// (`payroll.vacationReserve`); `null` means always.
  final String? policyOption;

  /// «401 Статутний капітал».
  String get label => '$account $name';
}

/// A tax of the catalog «Податки» with the account of its card
/// (`setup.balanceTables.get` `taxes.taxes[]`).
typedef SetupTaxAccount = ({String tax, String name, String account});

/// The accounts of the «Капітал і інше» and «Податки» tables of «Залишки», from
/// the server (`setup.balanceTables.get`; the client names no account): the
/// offered accounts, the account and side of a new row, and the tax accounts.
class SetupBalanceTables {
  const SetupBalanceTables({
    this.equity = const [],
    required this.newEquityRow,
    this.taxes = const [],
    required this.newTaxRow,
  });

  factory SetupBalanceTables.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final equity = JsonReader(r.optMap('equity') ?? const {});
    final taxes = JsonReader(r.optMap('taxes') ?? const {});
    SetupOpeningAccount row(JsonReader of) =>
        SetupOpeningAccount.fromJson(of.optMap('newRow') ?? const {});
    return SetupBalanceTables(
      equity: [
        for (final a in equity.mapList('accounts'))
          SetupOpeningAccount.fromJson(a),
      ],
      newEquityRow: row(equity),
      taxes: [
        for (final t in taxes.mapList('taxes'))
          (
            tax: JsonReader(t).stringOr('tax', ''),
            name: JsonReader(t).stringOr('name', ''),
            account: JsonReader(t).stringOr('account', ''),
          ),
      ],
      newTaxRow: row(taxes),
    );
  }

  final List<SetupOpeningAccount> equity;
  final SetupOpeningAccount newEquityRow;
  final List<SetupTaxAccount> taxes;

  /// The account of a «Податки» row without a catalog tax.
  final SetupOpeningAccount newTaxRow;

  /// The accounts of «Капітал і інше» offered to [d]: those of a policy
  /// option only while it is on.
  List<SetupOpeningAccount> equityOffered(SetupDraft d) => [
    for (final a in equity)
      if (a.policyOption == null || setupPolicyOptionOn(d, a.policyOption!)) a,
  ];

  SetupOpeningAccount? equityAccount(Object? account) =>
      equity.where((a) => a.account == account).firstOrNull;

  /// The account of the card of the tax [code].
  String? taxAccount(String? code) =>
      taxes.where((t) => t.tax == code).firstOrNull?.account;
}

/// Whether the wizard asks for the turnovers from 1 January
/// ([BalanceTab.preStart]): a legal entity whose accounting starts after 1
/// January (the income statement and the profit tax of the year are cumulative
/// from 1 January, ч. 1 ст. 13 Закону № 996-XIV). An entrepreneur enters the
/// year's income on the single tax tab.
bool asksPreStart(SetupDraft d) => !d.isFop && (d.startPeriod?.month ?? 1) != 1;

/// The rows of `balances.preStart` of `org.create`: the account, the
/// turnover Дт or Кт as entered (`draft.balances.preStart[i]`, the server
/// creates «Обороти до початку обліку» of them).
List<JsonMap> preStartRequest(SetupDraft d) => [
  for (final r in preStartRows(d))
    {
      'account': r['account']?.toString().trim(),
      SetupBalanceSide.parse(r['side']) == SetupBalanceSide.debit ? 'dr' : 'cr':
          draftEntered(r['amount']),
    },
];

/// The «Обороти з 1 січня» rows with an amount, in request order: the row of a
/// `draft.balances.preStart[i]` error is the i-th of them.
List<JsonMap> preStartRows(SetupDraft d) => [
  for (final r in d.rows('balances.${BalanceTab.preStart.name}'))
    if (draftEntered(r['amount']) != null) r,
];

/// Units of the core catalog `unit` by code.
const stockUnits = <(String, String)>[('pcs', 'шт'), ('kg', 'кг'), ('l', 'л')];

/// An amount of the draft as `org.create` takes it: `"1500.00"`.
String draftWire(Object? v) => draftAmount(v).toStringAsFixed(2);

/// Whether the draft amount is non-zero. For module parts that send a block
/// only when it holds an amount; core rows send what is entered
/// ([draftEntered]).
bool draftNonZero(Object? v) => draftAmount(v) != Decimal.zero;

/// A draft amount field as `org.create` takes it, **as entered**: a typed 0 is
/// `"0.00"` and an empty field is `null`, since «не введено» is not 0
/// (otherwise a typed 0 of «ПДВ з авансу (643)» would not be sent, and the
/// server would take the VAT of the advance itself). Text that is not a number
/// is sent as typed, so the server names the field.
String? draftEntered(Object? v, {int scale = 2}) {
  final text = v?.toString().replaceAll(RegExp(r'\s'), '') ?? '';
  if (text.isEmpty) return null;
  return Decimal.tryParse(text)?.toStringAsFixed(scale) ?? text;
}

/// The `draft` of `org.create` in the engine's format (`engine/src/setup.rs`):
/// the organization with its profile, policy, start date, bank accounts,
/// sub-accounts, balances and module parts. The wizard keeps its own, more
/// detailed draft ([SetupDraft]) in `setup.draft.*`, and this one is created
/// from it. The path of policy option [o] in the draft is `policy.<key>`, its
/// path in the policy record itself (`policy.inventoryMethod`,
/// `policy.assets.assetThreshold`, `policy.closing.doubtfulDebts.method`), so
/// the draft's `policy` holds the options as the record does, and an
/// `org.create` error `draft.policy.<key>` names the field.
String setupPolicyPath(PolicyOptionMeta o) => 'policy.${o.key}';

/// The policy section of the salary options, asked when the profile has
/// employees.
const _payrollSection = 'payroll';

/// The names of the vacation reserve options in the salary section
/// ([_payrollSection]). A micro-enterprise is allowed not to create the reserve
/// (НП(С)БО 25 розд. I п. 7), so the wizard does not ask them of one.
const setupVacationReserveOptions = {
  'vacationReserve',
  'vacationReservePercent',
};

/// Whether the draft is of a micro-enterprise or a non-entrepreneurial society:
/// by the category computed on the step or by micro-enterprise statements
/// (НП(С)БО 25 розд. I п. 7), as the server reads the draft
/// (`DraftProfile::micro`). An unknown category is not «мікро».
bool setupMicro(SetupDraft d) =>
    _category(d) == StatementsCategory.micro ||
    d.reportingFramework == ReportingFramework.micro;

/// Whether the vacation reserve is mandatory for the draft: a legal entity with
/// employees that is not a micro-enterprise (НП(С)БО 25 розд. I п. 7). The
/// wizard switches it on (the server's typical value,
/// `setup.profileDefault.get`) and does not finish without its percentage
/// ([checkStep]); a micro-enterprise is not asked about it.
bool setupVacationReserveRequired(SetupDraft d) =>
    !d.isFop && d.flag('profile.hasEmployees') && !setupMicro(d);

/// Whether the wizard asks option [o] (`setup: true`) for draft [d], and sends
/// it: never for an entrepreneur (no accounting policy); the salary options
/// only with employees in the profile, and not the vacation reserve for a
/// micro-enterprise ([setupMicro], НП(С)БО 25 розд. I п. 7); the «Необоротні
/// активи» options only with fixed assets in the profile.
bool setupAsksPolicyOption(PolicyOptionMeta o, SetupDraft d) {
  if (!o.setup || d.isFop) return false;
  return switch (o.module) {
    _payrollSection =>
      d.flag('profile.hasEmployees') &&
          !(o.group == null &&
              setupVacationReserveOptions.contains(o.field.name) &&
              setupMicro(d)),
    'assets' => d.flag('profile.hasFixedAssets'),
    _ => true,
  };
}

/// The «Інші залишки» rows of `org.create` (`balances.accounts`) in request
/// order: the taxes and the «Капітал і інше» rows with an amount, each with its
/// draft table. This is the only place that defines the order, for both the
/// request ([setupRequest]) and the field of a `draft.balances.accounts[i]`
/// error ([setupFieldOfPath]).
List<({String table, JsonMap row})> setupAccountRows(SetupDraft d) => [
  for (final table in const ['taxes', 'equity'])
    for (final r in d.rows('balances.$table'))
      if (draftEntered(r['amount']) != null) (table: table, row: r),
];

/// Whether the vacation reserve is on in the «Облікова політика» step and the
/// wizard asks it of the draft ([setupAsksPolicyOption]): then «Залишки» offer
/// the balance of 471 «Забезпечення виплат відпусток».
bool setupVacationReserveOn(SetupDraft d) =>
    setupVacationReserveRequired(d) && d.flag('policy.payroll.vacationReserve');

/// Whether accounting policy option [option] (`payroll.vacationReserve`) is on
/// in the draft and asked of it: a vacation reserve option only where the
/// reserve is required ([setupVacationReserveOn]).
bool setupPolicyOptionOn(SetupDraft d, String option) =>
    d.flag('policy.$option') &&
    (!setupVacationReserveOptions.any((n) => option.endsWith('.$n')) ||
        setupVacationReserveRequired(d));

/// The vacation reserve errors of the «Облікова політика» step for a draft that
/// must keep it ([setupVacationReserveRequired]): it is off, or on without its
/// percentage (НП(С)БО 11 п. 13: the planned vacation pay for the year over the
/// planned wage fund with the ЄСВ). Only once the step has asked it (its value
/// is in the draft: the server declares the option); `org.create` rejects the
/// same by the server's rule.
List<String> setupVacationReserveProblems(SetupDraft d) {
  if (!setupVacationReserveRequired(d) ||
      d.get('policy.payroll.vacationReserve') == null) {
    return const [];
  }
  if (!d.flag('policy.payroll.vacationReserve')) {
    return const [
      'Забезпечення виплат відпусток (471) обов\'язкове: не створювати його '
          'можуть лише мікропідприємства й непідприємницькі товариства '
          '(НП(С)БО 25 розд. I п. 7). Увімкніть його або вкажіть категорію '
          '«Мікропідприємство»',
    ];
  }
  final percent = Decimal.tryParse(
    d.str('policy.payroll.vacationReservePercent').trim().replaceAll(',', '.'),
  );
  if (percent == null || percent <= Decimal.zero) {
    return const [
      'Вкажіть відсоток забезпечення виплат відпусток від фонду оплати праці '
          'з ЄСВ: плановий річний фонд відпусток до планового фонду оплати '
          'праці за планом відпусток (НП(С)БО 11 п. 13)',
    ];
  }
  return const [];
}

/// `draft.policy` of `org.create`, built from the metadata options
/// ([policyOptions]) that the wizard asks ([setupAsksPolicyOption]) and that
/// have a value in the draft: a flat option is a top-level key, an option of a
/// section `policy.<module>.<name>`, of a group
/// `policy.<module>.<group>.<name>`. Then come what the parts add
/// ([SetupPart.policy]) and the profit tax period with the tax differences from
/// «Система оподаткування».
JsonMap setupPolicy(SetupDraft d, List<PolicyOptionMeta> policyOptions) {
  var policy = <String, Object?>{};
  for (final o in policyOptions) {
    if (!setupAsksPolicyOption(o, d)) continue;
    final v = d.get(setupPolicyPath(o));
    if (v == null) continue;
    policy = o.withValue(policy, deepCopyJson(v));
  }
  // What the parts add: the VAT section of `vat`.
  for (final p in d.parts.all) {
    if (p.policy?.call(d) case final add?) SetupDraft._merge(policy, add);
  }
  // The tax step also asks options of the «Закриття періоду» section (the
  // server's `policy.closing.*`, `mod-closing`).
  if (onGeneralSystem(d)) {
    SetupDraft._merge(policy, {
      'closing': {
        // If it is not chosen, the server takes the typical value of the
        // option.
        if (d.str('tax.profitTaxPeriod').isNotEmpty)
          'profitTaxPeriod': d.str('tax.profitTaxPeriod'),
        'applyTaxDifferences': d.flag('tax.applyTaxDifferences'),
      },
    });
  }
  return policy;
}

/// [policyOptions] is `meta.policyOptions`: the options of the «Облікова
/// політика» step go to `draft.policy` ([setupPolicy]).
JsonMap setupRequest(
  SetupDraft d, {
  SetupBalanceTables? tables,
  Map<String, String> taxIds = const {},
  List<PolicyOptionMeta> policyOptions = const [],
}) {
  tables ??= d.balanceTables;
  String? opt(String path) {
    final v = d.str(path).trim();
    return v.isEmpty ? null : v;
  }

  final fop = d.isFop;
  final organization = <String, Object?>{
    'name': opt('requisites.shortName'),
    'fullName': opt('requisites.fullName'),
    'edrpou': opt('requisites.code'),
    'kopfg': opt('requisites.kopfg'),
    // Classes of the classifier (an id, or a code in an older draft, which the
    // server resolves); a single row is the main one.
    if (activityRows(d).isNotEmpty)
      'activities': [
        for (final r in activityRows(d))
          {
            'kved': r['kved'],
            'main': activityRows(d).length == 1 || r['main'] == true,
          },
      ],
    'taxOffice': opt('requisites.taxOffice'),
    'address': opt('requisites.address'),
    'phone': opt('requisites.phone'),
    'email': opt('requisites.email'),
    'directorName': opt('requisites.directorName'),
    // Fills the card's «Керівник (ПІБ)», «Головний бухгалтер (ПІБ)» and
    // «Середня кількість працівників» too, so they are not left empty although
    // the wizard asks for them: the wizard has one name field, the signature
    // one.
    'director': opt('requisites.directorName'),
    if (!fop) 'accountant': opt('requisites.accountantName'),
    if (!fop) 'employees': int.tryParse(d.str('policy.categoryEmployees')),
    // A ФОП signs reports with their own РНОКПП, the code above (the wizard
    // asks for it once).
    'directorRnokpp': fop
        ? opt('requisites.code')
        : opt('requisites.directorRnokpp'),
    if (!fop) 'accountantName': opt('requisites.accountantName'),
    if (!fop) 'accountantRnokpp': opt('requisites.accountantRnokpp'),
    'zip': opt('requisites.zip'),
    'nameEn': opt('requisites.nameEn'),
    'addressEn': opt('requisites.addressEn'),
    'katottg': opt('requisites.katottg')?.toUpperCase(),
    if (!fop) 'koatuu': opt('requisites.koatuu'),
    // What the parts add: the VAT status of `vat`.
    for (final p in d.parts.all) ...?p.organization?.call(d),
    'taxSystem': d.taxSystem,
    if (!fop)
      'reportingFramework':
          opt('policy.reportingFramework') ?? ReportingFramework.small.wire,
    if (!fop) 'enterpriseCategory': _category(d)?.wire,
  }..removeWhere((_, v) => v == null);

  // Every row of the table, in order: a `draft.bankAccounts[i]` error is shown
  // in row i ([setupFieldOfPath]).
  final banks = bankRows(d);
  final bankAccounts = <JsonMap>[
    for (final r in banks)
      {
        'iban': bankIban(r),
        'kind': r['kind']?.toString() ?? BankAccountKind.current.wire,
        if ((r['bankName']?.toString().trim() ?? '').isNotEmpty)
          'bankName': r['bankName'].toString().trim(),
        if ((r['currency']?.toString().trim() ?? '').isNotEmpty)
          'currency': r['currency'].toString().trim(),
      },
  ];

  final cash = <JsonMap>[];
  for (final r in d.rows('balances.cash')) {
    final kind = CashBalanceKind.parse(r['kind']) ?? CashBalanceKind.cash;
    if (kind == CashBalanceKind.cash) {
      cash.add({'kind': kind.wire, 'amount': ?draftEntered(r['amount'])});
      continue;
    }
    // The row of the table it refers to, by its number in `bankAccounts`.
    final bank = bankRowOf(d, r['account']);
    final index = bank == null ? -1 : banks.indexOf(bank);
    final foreign = bank != null && bankForeign(bank);
    cash.add({
      'kind': kind.wire,
      if (index >= 0) 'bankAccount': index,
      'amount': ?draftEntered(r['amount']),
      if (foreign) 'currency': bank['currency'].toString().trim(),
      if (foreign) 'curAmount': ?draftEntered(r['amountCur']),
    });
  }

  JsonMap party(JsonMap r) => {
    'counterparty': {
      'name': r['counterparty']?.toString().trim(),
      if ((r['edrpou']?.toString().trim() ?? '').isNotEmpty)
        'edrpou': r['edrpou'].toString().trim(),
      // The card's «Вид»: if blank, the server sets it by the code and the
      // side.
      if ((r['kind']?.toString().trim() ?? '').isNotEmpty)
        'kind': r['kind'].toString().trim(),
      // The VAT status of the card goes in the `counterparty` catalog fields
      // (`ipn`, `vatPayer`), which the server keeps in the card it creates.
      // Without them every party would be a non-payer.
      if ((r['ipn']?.toString().trim() ?? '').isNotEmpty)
        'ipn': r['ipn'].toString().trim(),
      if (r['vatPayer'] == true) 'vatPayer': true,
      // The country of registration: the server makes a party from another
      // country, and a party with a currency but no Ukrainian code, a
      // nonresident, whose debt goes to 362 / 632 even in hryvnias; it keeps
      // the country only of a nonresident.
      'country': ?settlementCountry(r),
    },
    'debt': ?draftEntered(r['debt']),
    'advance': ?draftEntered(r['advance']),
    // The VAT treatment of the row's supplies (`WITH_VAT`, `EXEMPT`,
    // `WITHOUT_VAT`): the server takes the VAT that was not entered from it.
    // Asked only of a VAT payer.
    if (d.vatPayer) 'vatRegime': ?r['vatRegime'],
    if (settlementCurrency(r) case final currency?) ...{
      'currency': currency,
      'curAmount': ?draftEntered(r['amountCur']),
    },
  };

  final customers = [
    for (final r in d.rows('balances.customers'))
      {
        ...party(r),
        if (d.vatPayer) 'advanceVat': ?draftEntered(r['advanceVat']),
      },
  ];
  final suppliers = [
    for (final r in d.rows('balances.suppliers'))
      {
        ...party(r),
        // «ПК з авансу» is allowed only with a registered input tax invoice
        // (ПКУ п. 198.6). The mark goes with every advance of a VAT payer: with
        // it the server computes the credit and posts Дт 00 Кт 644; an amount
        // is sent when typed (0 too), and the server warns if it differs.
        if (d.vatPayer && draftEntered(r['advance']) != null)
          'vatRegistered': r['vatRegistered'] == true,
        if (r['vatRegistered'] == true)
          'advanceVat': ?draftEntered(r['advanceVat']),
      },
  ];
  // A row with no account gets the item's account by the server's rule (its
  // kind: materials 201, products 26, goods 281…); the warehouse is the main
  // one if blank, or a new one by its name.
  String? text(Object? v) {
    final t = v?.toString().trim() ?? '';
    return t.isEmpty ? null : t;
  }

  final stock = [
    for (final r in d.rows('balances.stock'))
      {
        'item': {
          'name': r['item']?.toString().trim(),
          'unit': r['unit']?.toString() ?? 'pcs',
          'kind': ?text(r['kind']),
        },
        'qty': ?draftEntered(r['qty'], scale: 3),
        'amount': ?draftEntered(r['amount']),
        'account': ?text(r['account']),
        'warehouse': ?text(r['warehouse']),
      },
  ];
  final accounts = <JsonMap>[
    for (final (:table, row: r) in setupAccountRows(d))
      if (table == 'taxes')
        {
          'account':
              tables?.taxAccount(r['tax']?.toString()) ??
              r['account']?.toString() ??
              tables?.newTaxRow.account,
          DraftTaxSide.parse(r['side']) == DraftTaxSide.overpaid ? 'dr' : 'cr':
              draftEntered(r['amount']),
          'sub1': ?taxIds[r['tax']?.toString()],
        }
      else
        {
          'account': r['account']?.toString() ?? tables?.newEquityRow.account,
          SetupBalanceSide.parse(r['side']) == SetupBalanceSide.debit
              ? 'dr'
              : 'cr': draftEntered(
            r['amount'],
          ),
          // The fields the account asks for (the part of the ESV of 471) are
          // sent as entered: blank is not 0, so the server asks for it (the
          // wizard does not guess for the accountant).
          for (final f
              in tables?.equityAccount(r['account'])?.fields ??
                  const <({String key, String label})>[])
            f.key: ?draftEntered(r[f.key]),
        },
  ];

  // The module parts (`vat`, `fop`), in module order.
  final modules = <String, Object?>{
    for (final p in d.parts.all) ...?p.modules?.call(d),
  };

  return {
    'kind': d.kind.wire,
    'organization': organization,
    // The flags the draft has, the server's typical ones
    // (`setup.profileDefault.get`) or the accountant's. A flag the draft lacks
    // is the server's to decide (a card without the key keeps the profile of
    // the old cards).
    'profile': {
      if (d.get('profile') case final Map<String, Object?> p)
        for (final MapEntry(:key, :value) in p.entries)
          if (value is bool) key: value,
    },
    if (!fop) 'policy': setupPolicy(d, policyOptions),
    'accountingStartDate': ?opt('start.date'),
    'bankAccounts': bankAccounts,
    // The limit of the cash desk set by the enterprise (п. 14–15 розд. II
    // Положення НБУ № 148); a ФОП sets none
    if (!fop && draftEntered(d.get(cashDeskLimitPath)) != null)
      'cashDesk': {'limit': draftEntered(d.get(cashDeskLimitPath))},
    'subaccounts': [
      for (final r in d.rows('subaccounts'))
        {
          'parent': r['parent']?.toString().trim(),
          'code': r['code']?.toString().trim(),
          'name': r['name']?.toString().trim(),
        },
    ],
    // The tables of the tabs in their order: those of the parts (the salary
    // debts of `payroll`) among those of the core.
    'balances': {
      for (final (key, value) in byOrder([
        (BalanceTab.cash.order, ('cash', cash)),
        (BalanceTab.customers.order, ('customers', customers)),
        (BalanceTab.suppliers.order, ('suppliers', suppliers)),
        (BalanceTab.stock.order, ('stock', stock)),
        for (final t in d.parts.tabs)
          if (t.request case final request?)
            (t.tab.order, (t.tab.name, request(d))),
        (BalanceTab.taxes.order, ('accounts', accounts)),
        if (asksPreStart(d) && preStartRequest(d).isNotEmpty)
          (BalanceTab.preStart.order, ('preStart', preStartRequest(d))),
      ]))
        key: value,
    },
    'lockOpening': setsLockDate(d),
    if (modules.isNotEmpty) 'modules': modules,
    // The status record starts on the date of the register entry (a resident's
    // ЄСВ payer status, J0500111 рядок 085, follows from it).
    if (diiaCityResident(d))
      'diiaCity': {
        'resident': true,
        'statusDate': opt('tax.diiaCityStatusDate'),
        'profitRegime': (d.diiaCityProfitRegime ?? ProfitRegime.general).wire,
        // «Особливі умови з»: if blank, the quarter after the register entry
        // (the server's rule).
        if (d.diiaCityProfitRegime == ProfitRegime.special)
          'specialFrom': ?opt('tax.diiaCitySpecialFrom'),
        'qualifiedIncomeOk': true,
        // The flags that determine the PDFO and ESV rates.
        'startup': d.flag('tax.diiaCityStartup'),
        'defenceCity': d.flag('tax.diiaCityDefenceCity'),
      },
  };
}

/// Whether the organization of the draft is a Дія Сіті resident: its system
/// offers the status (`setup.taxOption.list` `systems[].diiaCity`: a legal
/// entity, ст. 5 Закону № 1667-IX; on the single tax, the draft check warns of
/// the cancellation from the quarter after the status is acquired) and the flag
/// is set.
bool diiaCityResident(SetupDraft d) =>
    d.diiaCityAllowed && d.flag('tax.diiaCityResident');

/// The `setup.profileDefault.get` params for draft [d]: the parts of its
/// profile that a typical value of a new organization depends on (the kind,
/// system, rate, VAT status, profile flags and start).
JsonMap setupDefaultsParams(SetupDraft d) => {
  'kind': d.kind.wire,
  if (d.taxSystem.isNotEmpty) 'taxSystem': d.taxSystem,
  if (d.str('tax.singleTaxRate').isNotEmpty)
    'singleTaxRate': d.str('tax.singleTaxRate'),
  'vatPayer': d.vatPayer,
  // The vacation reserve is typical of an employer that is not a
  // micro-enterprise (`DraftProfile::micro`). The statements are sent as
  // `org.create` gets them (the small ones if not chosen).
  if (!d.isFop)
    'reportingFramework': d.str('policy.reportingFramework').isEmpty
        ? ReportingFramework.small.wire
        : d.str('policy.reportingFramework'),
  if (_category(d) case final c? when !d.isFop) 'enterpriseCategory': c.wire,
  'profile': {
    for (final f in OrgProfile.profileFlags)
      if (d.get('profile.$f') case final bool v) f: v,
  },
  if (d.str('start.date').isNotEmpty) 'date': d.str('start.date'),
};

/// The draft path of «Дата державної реєстрації» of the step «Система
/// оподаткування» (a payer of the single tax).
const registrationDatePath = 'tax.registrationDate';

/// Codes of the taxes with a non-zero balance on the «Податки» tab.
Set<String> taxCodesOf(SetupDraft d) => {
  for (final r in d.rows('balances.taxes'))
    if (draftEntered(r['amount']) != null && r['tax'] != null)
      r['tax'].toString(),
};

StatementsCategory? _category(SetupDraft d) => enterpriseCategory(
  assetsEur: Decimal.tryParse(d.str('policy.categoryAssetsEur')),
  revenueEur: Decimal.tryParse(d.str('policy.categoryRevenueEur')),
  employees: int.tryParse(d.str('policy.categoryEmployees')),
);

/// Whether the draft keeps money in a foreign currency: a bank account of
/// «Реквізити» or a debt of «Залишки» in a currency other than the hryvnia.
bool usesForeignCurrency(SetupDraft d) =>
    bankRows(d).any(bankForeign) ||
    [
      ...d.rows('balances.customers'),
      ...d.rows('balances.suppliers'),
    ].any((r) => settlementCurrency(r) != null);

/// What is wrong with the draft's «Особливі умови з», or `null`. The same rule
/// as the server's (`diia_city::regime_dates`, пп. 141.10.2 ПКУ): the first day
/// of a quarter, not before the quarter after the register entry. Shown under
/// the field and checked by «Далі» on the step, not only when the enterprise is
/// created.
String? diiaCitySpecialFromError(SetupDraft d) {
  if (!diiaCityResident(d) || d.diiaCityProfitRegime != ProfitRegime.special) {
    return null;
  }
  final from = Fmt.parseIso(d.str('tax.diiaCitySpecialFrom'));
  if (from == null) return null;
  final earliest = Fmt.parseIso(
    quarterAfter(d.str('tax.diiaCityStatusDate')) ?? '',
  );
  if (earliest != null && from.isBefore(earliest)) {
    return 'Не раніше ${Fmt.date(Fmt.iso(earliest))}: першого числа '
        'кварталу після внесення до реєстру (пп. 141.10.2 ПКУ)';
  }
  if (from.day != 1 || (from.month - 1) % 3 != 0) {
    return 'Лише з 1 січня, 1 квітня, 1 липня або 1 жовтня '
        '(пп. 141.10.2 ПКУ)';
  }
  return null;
}

/// The first day of the quarter after that of [isoDate] (`2025-03-14` →
/// `2025-04-01`): the special conditions of a Дія Сіті resident start no
/// earlier (пп. 141.10.2 ПКУ; the server's `diia_city::after_quarter_of`).
/// `null` for no date.
String? quarterAfter(String isoDate) {
  final d = Fmt.parseIso(isoDate);
  if (d == null) return null;
  final next = DateTime(d.year, (d.month - 1) ~/ 3 * 3 + 4);
  return Fmt.iso(next);
}
