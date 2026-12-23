import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';

/// The «Види аналітики» catalog (`analytic_type`): each row is an analytics
/// type defined by the core, a module or the user.
const analyticTypeCatalog = 'analytic_type';

/// The catalog of the types' own value lists («Об'єкти аналітики»,
/// `analytic_object`): each object belongs to one type (its `subtype`).
const analyticObjectCatalog = 'analytic_object';

/// Method that returns the analytics rules of an organization in force on a
/// date.
const analyticsRuleListMethod = 'analytics.rule.list';

/// Method that saves a new edition of the rules of an organization from a date.
const analyticsRuleSetMethod = 'analytics.rule.set';

/// An account of a rule with the presence of the type on it.
typedef RuleAccount = ({String mask, Presence presence});

/// The rule of one analytics type in force on a date (`analytics.rule.list`):
/// whether the type is on, the accounts it applies to with their presence, and
/// where a document takes its value from when the accountant leaves it empty.
class AnalyticsRule {
  const AnalyticsRule({
    required this.type,
    required this.name,
    required this.validFrom,
    required this.enabled,
    this.accounts = const [],
    this.defaultValue,
    this.defaultField,
    this.derivedFromCostObject = false,
    this.derivedFromSubconto,
  });

  factory AnalyticsRule.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final d = JsonReader(r.mapOr('default'));
    return AnalyticsRule(
      type: r.requireString('analyticType'),
      name: r.stringOr('name', ''),
      validFrom: r.stringOr('validFrom', ''),
      enabled: r.boolOr('enabled', false),
      accounts: [
        for (final a in r.mapList('accounts'))
          (
            mask: JsonReader(a).requireString('mask'),
            presence: Presence.parse(a['presence']) ?? Presence.allowed,
          ),
      ],
      defaultValue: d.optString('value'),
      defaultField: d.optString('field'),
      derivedFromCostObject: r.boolOr('derivedFromCostObject', false),
      derivedFromSubconto: r.optString('derivedFromSubconto'),
    );
  }

  /// The code of the type.
  final String type;

  /// The type name shown to the accountant.
  final String name;

  /// The date the rule acts from (ISO).
  final String validFrom;
  final bool enabled;
  final List<RuleAccount> accounts;

  /// The value the rule gives a document whose field is left empty.
  final String? defaultValue;

  /// The document field from which a module supplies the default.
  final String? defaultField;

  /// The value is derived from the cost object of the side.
  final bool derivedFromCostObject;

  /// The kind of the account's analytics that the value is derived from.
  final String? derivedFromSubconto;

  /// The presence the rule sets for the account [mask]; `null` if the rule does
  /// not name it.
  Presence? presenceOn(String mask) {
    for (final a in accounts) {
      if (a.mask == mask) return a.presence;
    }
    return null;
  }

  /// The accounts with [presence], in the order of the rule.
  List<String> masksWith(Presence presence) => [
    for (final a in accounts)
      if (a.presence == presence) a.mask,
  ];

  /// The input of `analytics.rule.set` for this rule.
  JsonMap toInput() => {
    'analyticType': type,
    'enabled': enabled,
    'accounts': [
      for (final a in accounts) {'mask': a.mask, 'presence': a.presence.wire},
    ],
    'defaultValue': ?defaultValue,
    'defaultField': ?defaultField,
    'derivedFromCostObject': derivedFromCostObject,
    'derivedFromSubconto': ?derivedFromSubconto,
  };

  AnalyticsRule copyWith({
    bool? enabled,
    List<RuleAccount>? accounts,
    String? Function()? defaultValue,
    bool? derivedFromCostObject,
  }) => AnalyticsRule(
    type: type,
    name: name,
    validFrom: validFrom,
    enabled: enabled ?? this.enabled,
    accounts: accounts ?? this.accounts,
    defaultValue: defaultValue != null ? defaultValue() : this.defaultValue,
    defaultField: defaultField,
    derivedFromCostObject: derivedFromCostObject ?? this.derivedFromCostObject,
    derivedFromSubconto: derivedFromSubconto,
  );
}

/// An account that an analytics type may apply to, with the program's ceiling
/// there and its norm; these are the rows of a rule.
class CeilingAccount {
  const CeilingAccount({
    required this.account,
    required this.name,
    required this.ceiling,
    required this.norm,
  });

  factory CeilingAccount.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CeilingAccount(
      account: r.requireString('account'),
      name: r.stringOr(r'account$', ''),
      ceiling: Ceiling.parse(json['ceiling']) ?? Ceiling.dimensions,
      norm: r.stringOr('norm', ''),
    );
  }

  final String account;
  final String name;
  final Ceiling ceiling;

  /// What the ceiling lets a type do on the account, with its norm.
  final String norm;
}

/// The rules of an organization on a date, with the accounts of the ceiling.
class AnalyticsRules {
  const AnalyticsRules({
    required this.date,
    this.rules = const [],
    this.ceiling = const [],
  });

  factory AnalyticsRules.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AnalyticsRules(
      date: r.stringOr('date', ''),
      rules: [for (final m in r.mapList('rules')) AnalyticsRule.fromJson(m)],
      ceiling: [
        for (final m in r.mapList('ceiling')) CeilingAccount.fromJson(m),
      ],
    );
  }

  final String date;

  /// One rule per type that has one, in the order of the codes.
  final List<AnalyticsRule> rules;
  final List<CeilingAccount> ceiling;

  /// The rule of the type [type], or `null` if the type has no rule yet.
  AnalyticsRule? of(String type) {
    for (final r in rules) {
      if (r.type == type) return r;
    }
    return null;
  }
}

/// Typed calls of `analytics.rule.*`.
class AnalyticsApi {
  const AnalyticsApi(this.rpc);

  final Rpc rpc;

  /// The rules of [org] in force on [date].
  Future<AnalyticsRules> rules(String org, String date) async =>
      AnalyticsRules.fromJson(
        asJsonMap(
          await rpc.call(analyticsRuleListMethod, {'org': org, 'date': date}),
          analyticsRuleListMethod,
        ),
      );

  /// Saves a new edition of the rules of [org] from [validFrom] with the rule
  /// of every type in [rules]; a type that is on before the date and is not
  /// named is switched off from it. Rejections: 1001 at `rules.<i>.…` (the
  /// ceiling, eight types, the entries after the date), 1002 for a date in a
  /// closed period.
  Future<AnalyticsRules> set(
    String org, {
    required String validFrom,
    required List<AnalyticsRule> rules,
  }) async => AnalyticsRules.fromJson(
    asJsonMap(
      await rpc.call(analyticsRuleSetMethod, {
        'org': org,
        'validFrom': validFrom,
        'rules': [for (final r in rules) r.toInput()],
      }),
      analyticsRuleSetMethod,
    ),
  );
}

final analyticsApiProvider = Provider<AnalyticsApi>(
  (ref) => AnalyticsApi(ref.watch(rpcProvider)),
);

/// The rules of an organization on a date; read again when they change
/// (`SET_ANALYTICS_RULES` of the organization) or a type is renamed.
final analyticsRulesProvider = FutureProvider.autoDispose
    .family<AnalyticsRules, AnalyticsFieldsKey>((ref, key) {
      reloadOnChanges(
        ref,
        (c) => c.isCatalog || (c.isOrganization && c.id == key.org),
      );
      return ref.watch(analyticsApiProvider).rules(key.org, key.date);
    });

/// All analytics types of the database («Види аналітики»), including closed
/// ones, in server order.
final analyticTypesProvider = FutureProvider.autoDispose<List<CatalogItem>>((
  ref,
) async {
  reloadOnChanges(ref, (c) => c.isCatalog);
  final page = await ref
      .watch(apiProvider)
      .catalogList(type: analyticTypeCatalog, limit: 500);
  return [
    for (final i in page.items)
      if (!i.isGroup) i,
  ];
});

/// The fields of a type's card that the client reads.
abstract final class AnalyticTypeFields {
  /// «Довідник значень»: set for a type whose values are catalog items; empty
  /// for a type with its own list of objects (`analytic_object`).
  static const catalog = 'catalog';

  /// «Може бути об'єктом витрат».
  static const mayBeCostObject = 'mayBeCostObject';

  /// «Назва (множина)»: the title of the value list.
  static const nameMany = 'nameMany';
}

/// The catalog, and the type within it, whose items are the values of the type
/// [type] (its card): for an own list, the objects of the type; otherwise the
/// items of its catalog.
({String catalog, String? subtype}) valuesOf(CatalogItem type) {
  final catalog = type.data[AnalyticTypeFields.catalog];
  return catalog is String && catalog.isNotEmpty
      ? (catalog: catalog, subtype: null)
      : (catalog: analyticObjectCatalog, subtype: type.code);
}

/// [s] with a capital first letter, to use a server label (lower case, because
/// it also goes inside a sentence) as a column title or a list item.
String capitalize(String s) =>
    s.isEmpty ? s : '${s[0].toUpperCase()}${s.substring(1)}';
