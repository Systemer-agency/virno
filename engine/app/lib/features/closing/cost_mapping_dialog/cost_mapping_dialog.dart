import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/condition.dart';
import '../../../core/models/meta.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/providers.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/validation/form_validation.dart';
import '../cost_mapping_api.dart';

/// What [CostMappingDialog] does with a row.
enum CostMappingEdit {
  /// A new row (Ins): the expense item and (or) the division, the cost
  /// address, from a date.
  create,

  /// «Змінити з дати» (F2, Enter): another address for the same row from a
  /// date; the item and the division stay the same.
  change,

  /// «Припинити дію з дати» (Del): the row stops acting from a date (a
  /// record without an account).
  end,
}

/// Opens [CostMappingDialog] with the model's row fields
/// ([costMappingFieldsProvider]) and the analytic types of [org] on [today]
/// ([analyticsFieldsProvider], for the address values). Returns the written
/// record, or `null` if the dialog was cancelled.
Future<CostMappingRow?> showCostMappingDialog(
  BuildContext context, {
  required String org,
  required CostMappingEdit edit,
  required String today,
  CostMappingRow? row,
}) async {
  final container = ProviderScope.containerOf(context, listen: false);
  final fields = await container.read(costMappingFieldsProvider.future);
  final types = await container.read(
    analyticsFieldsProvider((org: org, date: today, docType: null)).future,
  );
  if (!context.mounted) return null;
  return showAppDialog<CostMappingRow>(
    context,
    builder: (_) => CostMappingDialog(
      org: org,
      edit: edit,
      today: today,
      row: row,
      fields: fields,
      types: types,
    ),
  );
}

/// The address's account field and the prefix of its value fields (the paths in
/// the server's errors).
const _addressAccount = '$costMappingAddress.account';
const _addressValues = '$costMappingAddress.analytics.';

/// «Діє з»: the date from which the record takes effect. It is a field of the
/// call, not of the register (like «Діє з» in the status of a Дія Сіті
/// resident).
const _validFrom = FieldMeta(
  name: 'validFrom',
  label: 'Діє з',
  kind: FieldKind.date,
  required: true,
  hint:
      'Місяці до цієї дати лишаються з попередніми рядками; дата в закритому '
      'періоді не приймається',
);

/// The dialog's own wording for what an empty dimension of a row means.
const _anyHints = {
  'expenseItem': 'Стаття або група статей; порожньо — будь-яка стаття',
  'division': 'Порожньо — будь-який підрозділ',
};

/// A row of «Відповідність витрат класу 8» from a date (`costs.mapping.set`,
/// [CostMappingEdit]): a new row, another address for a row, or the end of a
/// row. The address is its account plus one field per analytic type of the
/// organization ([types]), shown for the accounts on which the type's rules
/// allow it (closing puts the values on the account's side). A [FormDialog]:
/// Enter moves to the next field, Ctrl+Enter is «Записати», Esc closes (asking
/// first if something was typed). The row's fields and their choices are those
/// of the register ([fields], `meta.infoRegisters`): the pickers list what the
/// server accepts, namely an expense item or a group of items, and a subaccount
/// under 23 or 91–94 (`register:cost_mapping`). The client immediately checks
/// what the server would reject (no date, neither an item nor a division). The
/// server's field errors (1001) appear under the fields, and a date in a closed
/// period (1002) above them.
class CostMappingDialog extends ConsumerWidget {
  const CostMappingDialog({
    super.key,
    required this.org,
    required this.edit,
    required this.today,
    required this.fields,
    this.types = const [],
    this.row,
  });

  final String org;
  final CostMappingEdit edit;

  /// The working date: «Діє з» of the dialog.
  final String today;

  /// The row to change or to end ([CostMappingEdit.change],
  /// [CostMappingEdit.end]).
  final CostMappingRow? row;

  /// The fields of a row as the model describes them
  /// ([costMappingFieldsProvider]): the dimensions, then the address.
  final List<FieldMeta> fields;

  /// The organization's analytic types on the working date, for the address
  /// values.
  final List<AnalyticsField> types;

  /// The row's key cannot be edited: a different key is a different row.
  bool get _keyFixed => edit != CostMappingEdit.create;

  String get _id =>
      edit == CostMappingEdit.end ? 'cost-mapping-end' : 'cost-mapping';

  String get _title => switch (edit) {
    CostMappingEdit.create => 'Відповідність витрат класу 8: новий рядок',
    CostMappingEdit.change => 'Змінити з дати',
    CostMappingEdit.end => 'Припинити дію з дати',
  };

  String? get _message => switch (edit) {
    CostMappingEdit.create => null,
    CostMappingEdit.change =>
      'З цієї дати рядок списує витрати на іншу адресу; закриті місяці до '
          'неї лишаються з рахунком ${row?.account ?? ''}.',
    CostMappingEdit.end =>
      'З цієї дати закриття місяця не застосовує цей рядок: витрати '
          'списуються за іншими рядками, рахунком витрат підрозділу або '
          'статті. Місяці до дати лишаються з ним.',
  };

  List<FieldMeta> get _fields => [
    _validFrom,
    for (final f in fields)
      if (_anyHints[f.name] case final hint?)
        f.copyWith(hint: hint, readOnly: _keyFixed)
      else if (edit == CostMappingEdit.end)
        ...const <FieldMeta>[]
      else if (f.kind == FieldKind.costAddress)
        ..._addressFields(f)
      else
        f.copyWith(required: true),
  ];

  /// The accounts the rules let the type [t] on.
  static List<String> _accountsOf(AnalyticsField t) => [
    for (final e in t.presenceByAccount.entries)
      if (e.value != Presence.forbidden) e.key,
  ];

  /// «Адреса витрат» as dialog fields: the account (with the choices of the
  /// register part) and one field per type, shown when the rules allow the type
  /// on the chosen account.
  List<FieldMeta> _addressFields(FieldMeta address) {
    final part = address.parts.where((p) => p.name == 'account').firstOrNull;
    return [
      (part ??
              FieldMeta(
                name: _addressAccount,
                label: address.label,
                kind: FieldKind.account,
              ))
          .copyWith(
            name: _addressAccount,
            label: address.label,
            hint: address.hint ?? part?.hint,
            required: true,
          ),
      for (final t in types)
        if (_accountsOf(t) case final accounts when accounts.isNotEmpty)
          t.valueField(
            '$_addressValues${t.type}',
            visibleWhen: Condition.fieldIn(_addressAccount, accounts),
          ),
    ];
  }

  /// The choice of the field [f] of the form `register:cost_mapping` with
  /// the values typed so far (the date of the record is its date).
  ChoiceRequest _choice(FieldMeta f, Map<String, Object?> values) => (
    form: ChoiceForm.register(costMappingRegister),
    // Choices for an address value are requested for the address block (the
    // value's type is the subtype of the list), and choices for the account for
    // its part.
    field: f.name.startsWith(_addressValues) ? costMappingAddress : f.name,
    table: null,
    org: org,
    date: switch (values['validFrom']) {
      final String d when d.isNotEmpty => d,
      _ => null,
    },
    values: {
      for (final e in values.entries)
        if (!e.key.endsWith(r'$') && e.key != 'validFrom') e.key: e.value,
    },
    row: null,
  );

  /// The dialog's initial values; [accountName] is the name of the row's
  /// account in the chart of accounts.
  Map<String, Object?> _initial(String? accountName) {
    final r = row;
    return {
      'validFrom': today,
      if (r != null && _keyFixed) ...{
        'expenseItem': r.expenseItem,
        'expenseItem\$': r.expenseItem == null
            ? null
            : r.expenseItemName ?? r.expenseItem,
        'division': r.division,
        'division\$': r.division == null ? null : r.divisionName ?? r.division,
      },
      if (r != null && edit == CostMappingEdit.change) ...{
        _addressAccount: r.account,
        '$_addressAccount\$': ?accountName,
        for (final e in r.analytics.entries) ...{
          '$_addressValues${e.key}': e.value,
          '$_addressValues${e.key}\$': r.analyticsNames[e.value] ?? e.value,
        },
      },
    };
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    Future<CostMappingRow> save(Map<String, Object?> values) async {
      String? text(String name) => switch (values[name]) {
        final Object v when '$v'.trim().isNotEmpty => '$v'.trim(),
        _ => null,
      };
      final item = text('expenseItem');
      final division = text('division');
      if (item == null && division == null) {
        throw clientValidationError(const [
          FieldMessage(
            field: 'expenseItem',
            message: 'Укажіть статтю витрат, підрозділ або обидва',
          ),
        ]);
      }
      final account = edit == CostMappingEdit.end
          ? null
          : text(_addressAccount);
      return ref
          .read(costMappingApiProvider)
          .set(
            org,
            validFrom: text('validFrom')!,
            expenseItem: item,
            division: division,
            account: account,
            // Only the types shown for the account: a value typed for another
            // account is not of this address.
            analytics: {
              for (final t in types)
                if (account != null && _accountsOf(t).contains(account))
                  t.type: ?text('$_addressValues${t.type}'),
            },
          );
    }

    return FormDialog<CostMappingRow>(
      id: _id,
      title: _title,
      message: _message,
      fields: _fields,
      initial: _initial(
        ref.read(accountsProvider).value?[row?.account ?? '']?.name,
      ),
      org: org,
      choice: _choice,
      saveLabel: edit == CostMappingEdit.end ? 'Припинити дію' : 'Записати',
      save: save,
    );
  }
}

/// The snackbar text after [edit] has written [saved].
String costMappingSavedText(CostMappingEdit edit, CostMappingRow saved) =>
    switch (edit) {
      CostMappingEdit.end => 'Рядок не діє з ${Fmt.date(saved.validFrom)}',
      _ =>
        'Рядок записано: рахунок ${saved.account ?? ''} з '
            '${Fmt.date(saved.validFrom)}',
    };
