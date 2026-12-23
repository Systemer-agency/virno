// The options of the wizard step «Система оподаткування», as the server gives
// them (`setup.taxOption.list`).

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';

/// A group 3 rate of the single tax that the wizard offers
/// (`setup.taxOption.list`): the draft code (`WITH_VAT`, `WITHOUT_VAT`), the
/// label with the norm's percentage and whether a payer at this rate is a VAT
/// payer (п. 293.3 ПКУ; the server's rule).
class SetupTaxRate {
  const SetupTaxRate(this.code, this.label, {required this.vatPayer});

  factory SetupTaxRate.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SetupTaxRate(
      r.stringOr('code', ''),
      r.stringOr('label', ''),
      vatPayer: r.boolOr('vatPayer', false),
    );
  }

  final String code;
  final String label;
  final bool vatPayer;
}

/// A tax system a kind of person may choose (`setup.taxOption.list`).
class SetupTaxSystem {
  const SetupTaxSystem(
    this.code,
    this.label, {
    this.rates = const [],
    this.ratesRefusal,
    this.vatChoice = false,
    this.employeesRefusal,
    this.diiaCity = false,
  });

  factory SetupTaxSystem.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SetupTaxSystem(
      r.stringOr('code', ''),
      r.stringOr('label', ''),
      rates: [for (final x in r.mapList('rates')) SetupTaxRate.fromJson(x)],
      ratesRefusal: r.optString('ratesRefusal'),
      vatChoice: r.boolOr('vatChoice', false),
      employeesRefusal: r.optString('employeesRefusal'),
      diiaCity: r.boolOr('diiaCity', false),
    );
  }

  /// The code of `organization.taxSystem`.
  final String code;
  final String label;

  /// The rates to choose from (group 3); empty means no rate.
  final List<SetupTaxRate> rates;

  /// Why a rate of the system is not offered (the server's rule,
  /// `ProfileRules`: the 3 % rate from the state registration, пп. 298.1.2
  /// ПКУ); `null` if every rate is offered.
  final String? ratesRefusal;

  /// The VAT status is chosen separately (the general system); otherwise
  /// it follows the rate or is impossible.
  final bool vatChoice;

  /// Why the system excludes employees; `null` if they are allowed.
  final String? employeesRefusal;

  /// Whether the system offers the «Резидент Дія Сіті» flag: the server's rule
  /// (`ProfileRules`: a legal entity; on the single tax, with a warning when
  /// the draft is checked).
  final bool diiaCity;

  SetupTaxRate? rate(String code) =>
      rates.where((r) => r.code == code).firstOrNull;
}

/// The options of the step «Система оподаткування» for a kind of person
/// (`setup.taxOption.list`).
class SetupTaxOptions {
  const SetupTaxOptions(
    this.kind,
    this.systems, {
    this.diiaCityRefusal,
    this.date,
    this.registrationDate,
  });

  factory SetupTaxOptions.fromJson(
    OrgKind kind,
    JsonMap json, {
    String? date,
    String? registrationDate,
  }) {
    final r = JsonReader(json);
    return SetupTaxOptions(
      kind,
      [for (final x in r.mapList('systems')) SetupTaxSystem.fromJson(x)],
      diiaCityRefusal: r.optString('diiaCityRefusal'),
      date: date,
      registrationDate: registrationDate,
    );
  }

  /// The kind the options are for.
  final OrgKind kind;

  /// The accounting start that the rate labels are for.
  final String? date;

  /// The date of the state registration the rates are for (a registration
  /// within the accounting leaves the rates the server allows from it).
  final String? registrationDate;
  final List<SetupTaxSystem> systems;

  /// Why the kind cannot be a Дія Сіті resident; `null` if it can.
  final String? diiaCityRefusal;

  SetupTaxSystem? system(String code) =>
      systems.where((s) => s.code == code).firstOrNull;
}

/// The typical values of a new organization with the draft's profile
/// (`setup.profileDefault.get`): the policy options in the shape of the policy
/// record ([policyValue]), the profile flags by the kind of person and the
/// flags that switch something on for the profile ([switchingFlags]), all from
/// the server's single declaration.
class SetupDefaults {
  const SetupDefaults(
    this.request,
    this.policy,
    this.profile,
    this.switchingFlags,
  );

  factory SetupDefaults.fromJson(String request, JsonMap json) {
    final r = JsonReader(json);
    return SetupDefaults(request, r.optMap('policy') ?? const {}, {
      for (final MapEntry(:key, :value)
          in (r.optMap('profile') ?? const <String, Object?>{}).entries)
        if (value is bool) key: value,
    }, r.stringList('switchingFlags').toSet());
  }

  /// The request the values are for: the kind, the system, the rate, the flags
  /// and the date ([setupDefaultsParams]).
  final String request;

  /// The options in the shape of the policy record
  /// (`{"inventoryMethod": …, "costs": {"scheme": …}}`).
  final JsonMap policy;
  final Map<String, bool> profile;

  /// The codes of the profile flags (`hasProduction`) that switch something on
  /// for the draft's profile, by the rule that the organization card shows its
  /// flags by (`App::card_flags_switching`): a ФОП also has «Є власне
  /// виробництво» and «Є основні засоби і НМА»; a group 1 ФОП has no «Є наймані
  /// працівники».
  final Set<String> switchingFlags;

  /// The typical value of the option with the dotted [key] (`costs.scheme`);
  /// `null` if there is none.
  Object? policyValue(String key) {
    Object? at = policy;
    for (final part in key.split('.')) {
      if (at is! Map) return null;
      at = at[part];
    }
    return at;
  }
}
