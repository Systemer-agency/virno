import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/rpc/rpc_exception.dart';
import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../analytics_api.dart';

/// The names of the dialog values other than the accounts.
abstract final class AnalyticsRuleFields {
  static const validFrom = 'validFrom';
  static const enabled = 'enabled';
  static const defaultValue = 'defaultValue';
  static const derivedFromCostObject = 'derivedFromCostObject';

  /// The name of the dialog value for the presence of the type on [account].
  static String account(String account) => 'account:$account';
}

/// The group of the accounts a rule names beyond the ceiling's list (their
/// sub-accounts).
const otherAccountsGroup = 'Інші рахунки правила';

/// The account groups by the program's ceiling.
String ceilingGroup(Ceiling c) => switch (c) {
  Ceiling.costObject => 'Об\'єкт витрат і види аналітики',
  Ceiling.dimensions => 'Види аналітики без об\'єкта витрат',
  Ceiling.derivedOnly => 'Лише похідна аналітика',
  Ceiling.transit || Ceiling.none => 'Поза аналітикою',
};

/// «Правило виду з дати»: the rule of one analytics type of an organization
/// from a date. It holds whether the type is on, its presence on every account
/// the program's ceiling allows it on («обов'язковий», «дозволений»,
/// «заборонений», or not at all), the default value and «Похідний від об'єкта
/// витрат». The accounts are grouped by their ceiling. A balance account (the
/// ceiling «лише похідна») takes the type only when its rule derives it from
/// the analytics of the account; otherwise the field is read-only and its hint
/// states the norm.
///
/// Saving writes a new edition of the organization's rules from the date: the
/// rules in force then with this one replaced (`analytics.rule.set`). A server
/// rejection (the ceiling, eight types, the entries after the date, a closed
/// period) stays in the dialog. Returns the rules from the date.
Future<AnalyticsRules?> showAnalyticsRuleDialog(
  BuildContext context, {
  required String org,
  required String today,
  required CatalogItem type,
  required AnalyticsRules rules,
  bool switchOff = false,
}) => showAppDialog<AnalyticsRules>(
  context,
  builder: (_) => AnalyticsRuleDialog(
    org: org,
    today: today,
    type: type,
    rules: rules,
    switchOff: switchOff,
  ),
);

/// The content of [showAnalyticsRuleDialog]: the [FormDialog] of the rule.
class AnalyticsRuleDialog extends StatelessWidget {
  const AnalyticsRuleDialog({
    super.key,
    required this.org,
    required this.today,
    required this.type,
    required this.rules,
    this.switchOff = false,
  });

  final String org;

  /// The date the dialog proposes (the business date).
  final String today;

  /// The analytics type (its card in «Види аналітики»).
  final CatalogItem type;

  /// The rules on the page date: the values the dialog opens with and the
  /// accounts of the ceiling.
  final AnalyticsRules rules;

  /// «Вимкнути з дати»: the date only.
  final bool switchOff;

  @override
  Widget build(BuildContext context) => FormDialog<AnalyticsRules>(
    id: 'analytics-rule',
    title: switchOff
        ? 'Вимкнути «${type.display}» з дати'
        : 'Правило «${type.display}» з дати',
    size: DialogSize.large,
    fields: analyticsRuleDialogFields(type, rules, switchOff: switchOff),
    initial: analyticsRuleDialogInitial(
      type,
      rules,
      today: today,
      switchOff: switchOff,
    ),
    saveLabel: switchOff ? 'Вимкнути' : 'Записати',
    save: (values) => _save(context, org, type, values),
  );
}

/// The dialog fields: the date, the switch, the default and the derivation,
/// then the accounts by ceiling group, followed by any accounts the rule names
/// that are not in the list. With [switchOff], only the date.
List<FieldMeta> analyticsRuleDialogFields(
  CatalogItem type,
  AnalyticsRules rules, {
  bool switchOff = false,
}) {
  const validFrom = FieldMeta(
    name: AnalyticsRuleFields.validFrom,
    label: 'Діє з',
    kind: FieldKind.date,
    required: true,
    hint:
        'З цієї дати діє нова редакція правил організації; у закритому '
        'періоді її не записати',
  );
  if (switchOff) return const [validFrom];
  final rule = rules.of(type.code);
  final values = valuesOf(type);
  final derived = rule?.derivedFromSubconto != null;
  final listed = {for (final c in rules.ceiling) c.account};
  // An empty field («—») means the type does not apply to the account.
  final presence = [
    for (final p in Presence.values)
      EnumValue(value: p.wire, label: capitalize(p.label)),
  ];
  return [
    validFrom,
    const FieldMeta(
      name: AnalyticsRuleFields.enabled,
      label: 'Увімкнено',
      kind: FieldKind.bool_,
      hint: 'Вимкнений вид не показується в документах і не ведеться з дати',
    ),
    FieldMeta(
      name: AnalyticsRuleFields.defaultValue,
      label: 'Типове значення',
      kind: FieldKind.ref,
      refType: values.catalog,
      subtype: values.subtype,
      hint: 'Підставляється в документ, коли значення в ньому не вказано',
    ),
    if (type.data[AnalyticTypeFields.mayBeCostObject] != true)
      const FieldMeta(
        name: AnalyticsRuleFields.derivedFromCostObject,
        label: 'Похідний від об\'єкта витрат',
        kind: FieldKind.bool_,
        hint:
            'Значення береться з картки об\'єкта витрат сторони проводки на '
            'дату проводки',
      ),
    for (final c in rules.ceiling)
      FieldMeta(
        name: AnalyticsRuleFields.account(c.account),
        label: c.name.isEmpty ? c.account : '${c.account} ${c.name}',
        kind: FieldKind.enum_,
        enumValues: presence,
        facet: ceilingGroup(c.ceiling),
        readOnly: c.ceiling == Ceiling.derivedOnly && !derived,
        hint: c.ceiling == Ceiling.derivedOnly && !derived
            ? '${c.norm}. Цей вид не має правила похідної аналітики рахунку'
            : c.norm,
      ),
    for (final a in rule?.accounts ?? const <RuleAccount>[])
      if (!listed.contains(a.mask))
        FieldMeta(
          name: AnalyticsRuleFields.account(a.mask),
          label: a.mask,
          kind: FieldKind.enum_,
          enumValues: presence,
          facet: otherAccountsGroup,
        ),
  ];
}

/// The values the dialog opens with: [today] as the date, and the rule in force
/// (on the date of the page) for the rest. A type without a rule starts
/// switched on, with no accounts yet.
Map<String, Object?> analyticsRuleDialogInitial(
  CatalogItem type,
  AnalyticsRules rules, {
  required String today,
  bool switchOff = false,
}) {
  final rule = rules.of(type.code);
  return {
    AnalyticsRuleFields.validFrom: today,
    if (!switchOff) ...{
      AnalyticsRuleFields.enabled: rule?.enabled ?? true,
      AnalyticsRuleFields.defaultValue: rule?.defaultValue,
      AnalyticsRuleFields.derivedFromCostObject:
          rule?.derivedFromCostObject ?? false,
      for (final c in rules.ceiling)
        AnalyticsRuleFields.account(c.account): rule
            ?.presenceOn(c.account)
            ?.wire,
      for (final a in rule?.accounts ?? const <RuleAccount>[])
        AnalyticsRuleFields.account(a.mask): a.presence.wire,
    },
  };
}

/// The rule of [type] that the dialog [values] give over [base] (the rule in
/// force on the date of the edition): accounts in field order, those left empty
/// dropped. With [switchOff], the same rule switched off.
AnalyticsRule analyticsRuleOf(
  CatalogItem type,
  AnalyticsRule? base,
  Map<String, Object?> values, {
  bool switchOff = false,
}) {
  final rule =
      base ??
      AnalyticsRule(
        type: type.code,
        name: type.display,
        validFrom: '',
        enabled: true,
      );
  if (switchOff) return rule.copyWith(enabled: false);
  const prefix = 'account:';
  final accounts = <RuleAccount>[
    for (final e in values.entries)
      if (e.key.startsWith(prefix))
        if (Presence.parse(e.value) case final p?)
          (mask: e.key.substring(prefix.length), presence: p),
  ];
  final dv = values[AnalyticsRuleFields.defaultValue];
  return rule.copyWith(
    enabled: values[AnalyticsRuleFields.enabled] != false,
    accounts: accounts,
    defaultValue: () => dv is String && dv.isNotEmpty ? dv : null,
    derivedFromCostObject:
        values[AnalyticsRuleFields.derivedFromCostObject] == true,
  );
}

Future<AnalyticsRules> _save(
  BuildContext context,
  String org,
  CatalogItem type,
  Map<String, Object?> values,
) async {
  final api = ProviderScope.containerOf(
    context,
    listen: false,
  ).read(analyticsApiProvider);
  final from = values[AnalyticsRuleFields.validFrom]! as String;
  // The edition replaces the rules in force on its own date, so the others stay
  // as they are then.
  final inForce = await api.rules(org, from);
  final switchOff = !values.containsKey(AnalyticsRuleFields.enabled);
  final rule = analyticsRuleOf(
    type,
    inForce.of(type.code),
    values,
    switchOff: switchOff,
  );
  try {
    return await api.set(
      org,
      validFrom: from,
      rules: [
        for (final r in inForce.rules)
          if (r.type != type.code && r.enabled) r,
        rule,
      ],
    );
  } on RpcException catch (e) {
    if (e.code != RpcErrorCode.periodLocked) rethrow;
    // A closed period rejects the date of the edition, so the message appears
    // under «Діє з» with the cursor there: the banner at the top of this long
    // dialog is out of view while the cursor is on an account below.
    throw RpcException(
      code: RpcErrorCode.validation,
      message: e.message,
      data: {
        'kind': 'VALIDATION',
        'messages': [
          {'field': AnalyticsRuleFields.validFrom, 'message': e.message},
        ],
      },
    );
  }
}

/// The snack bar text after saving.
String analyticsRuleSavedText(CatalogItem type, String validFrom, bool on) => on
    ? 'Правило «${type.display}» діє з ${Fmt.date(validFrom)}'
    : '«${type.display}» вимкнено з ${Fmt.date(validFrom)}';
