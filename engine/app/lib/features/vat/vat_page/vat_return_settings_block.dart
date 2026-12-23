import '../../../core/ui/tab_order.dart';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/api/ledger_api.dart';
import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/form_builder/form_model.dart';
import '../../../core/validation/validation_errors.dart';
import '../vat_api.dart';
import '../vat_models.dart';

/// The kinds of bank account the budget refund can go to: a current account,
/// not the СЕА ПДВ one (Д3, пп. «а»; `vat.declarationSettings.set` checks this
/// too).
final refundBankAccountKinds = [BankAccountKind.current.wire];

/// Whether the declaration needs the block «Від'ємне значення»: line 19 is
/// positive or the period already has settings.
bool showsReturnSettings(VatDeclaration d) =>
    d.vatOf('19') > Decimal.zero || !d.settings.isEmpty;

/// Field paths of `vat.declarationSettings.set` errors (1001) → messages; the
/// paths of the rows are `refundPayments[0].tax`.
Map<String, String> returnSettingsErrors(Object? error) {
  final out = <String, String>{};
  for (final m in ValidationErrors.of(error).all) {
    if (m.isGeneral) continue;
    out.update(m.key, (v) => '$v; ${m.message}', ifAbsent: () => m.message);
  }
  return out;
}

const _rowFields = {
  'tax': 'Податок',
  'treasuryAccount': 'Рахунок у Казначействі',
  'amount': 'Сума',
};

/// Messages of row [index] of «У рахунок інших платежів»: «Податок: …».
List<String> refundPaymentErrors(Map<String, String> errors, int index) => [
  for (final e in _rowFields.entries)
    if (errors['refundPayments[$index].${e.key}'] case final m?)
      '${e.value}: $m',
];

/// The settings of a period with the names of their bank account and taxes
/// (resolved by `catalog.get`).
typedef NamedReturnSettings = ({
  VatReturnSettings settings,
  String? bankAccountName,
});

/// Returns [s] with the names of its bank account and taxes; a name that cannot
/// be read stays empty (the id is shown).
Future<NamedReturnSettings> _named(LedgerApi api, VatReturnSettings s) async {
  Future<String?> name(String type, String id) async {
    try {
      return (await api.catalogGet(type, id)).display;
    } on Object {
      return null;
    }
  }

  final account = s.refundBankAccount;
  final accountName = account == null
      ? null
      : await name('bank_account', account);
  final payments = [
    for (final p in s.refundPayments) p.withTaxName(await name('tax', p.tax)),
  ];
  return (
    settings: VatReturnSettings(
      seaAmount: s.seaAmount,
      taxDebt: s.taxDebt,
      refundToAccount: s.refundToAccount,
      refundBankAccount: account,
      refundPayments: payments,
    ),
    bankAccountName: accountName,
  );
}

/// The settings «Від'ємне значення» of a month as stored
/// (`vat.declarationSettings.get`), with the names.
final vatReturnSettingsProvider = FutureProvider.autoDispose
    .family<NamedReturnSettings, VatPeriodKey>((ref, key) async {
      final s = await ref
          .watch(vatApiProvider)
          .returnSettings(key.org, key.period);
      return _named(ref.read(apiProvider), s);
    });

/// The amount fields and the bank account of the block: the values of its
/// [FormModel].
const _taxDebt = FieldMeta(
  name: 'taxDebt',
  label: 'Податковий борг з ПДВ',
  kind: FieldKind.amount,
  hint: 'Рядок 20.1: з інтегрованої картки платника',
);
const _seaAmount = FieldMeta(
  name: 'seaAmount',
  label: 'Сума за п. 200¹.3 ПКУ',
  kind: FieldKind.amount,
  hint: 'Порожньо — за даними СЕА ПДВ програми',
);
const _refundToAccount = FieldMeta(
  name: 'refundToAccount',
  label: 'На рахунок у банку',
  kind: FieldKind.amount,
  hint: 'Рядок 20.2.1',
);
const _bankAccount = FieldMeta(
  name: 'refundBankAccount',
  label: 'Рахунок у банку',
  kind: FieldKind.ref,
  refType: 'bank_account',
  hint: 'Поточний рахунок організації',
);
const _headerFields = [_taxDebt, _seaAmount, _refundToAccount, _bankAccount];

/// The «У рахунок інших платежів» row fields other than the tax. They use the
/// form editors, so Enter moves on and a key typed right after it is not lost
/// (`keepTypedKey`).
const _paymentTreasury = FieldMeta(
  name: 'paymentTreasuryAccount',
  label: 'Рахунок у Казначействі',
  kind: FieldKind.string,
  hint: 'UA…',
);
const _paymentAmount = FieldMeta(
  name: 'paymentAmount',
  label: 'Сума',
  kind: FieldKind.amount,
);

/// The «Від'ємне значення» of a month's VAT return: the tax debt (line 20.1),
/// the budget refund to a bank account (a current account of the organization,
/// picked with F4) and towards other taxes (a table), and the п. 200¹.3 ПКУ
/// amount at filing. Loaded by `vat.declarationSettings.get`, saved by Ctrl+S
/// (`vat.declarationSettings.set`); [onSaved] reloads the return.
///
/// Keys of the «У рахунок інших платежів» table: Ins goes to the new row
/// fields, Enter / F2 edits the selected row, F9 copies it, Del removes it.
class VatReturnSettingsBlock extends ConsumerStatefulWidget {
  const VatReturnSettingsBlock({
    super.key,
    required this.org,
    required this.period,
    required this.declaration,
    required this.onSaved,
  });

  final String org;

  /// `YYYY-MM`.
  final String period;
  final VatDeclaration declaration;
  final VoidCallback onSaved;

  @override
  ConsumerState<VatReturnSettingsBlock> createState() =>
      _VatReturnSettingsBlockState();
}

class _VatReturnSettingsBlockState
    extends ConsumerState<VatReturnSettingsBlock> {
  /// The amounts and the bank account; `null` until loaded.
  FormModel? _header;

  /// The rows «У рахунок інших платежів» as edited and as stored.
  List<VatRefundPayment> _payments = const [];
  List<VatRefundPayment> _storedPayments = const [];

  /// The row fields «У рахунок інших платежів».
  String? _newTax;
  String? _newTaxName;
  String _treasury = '';

  /// The amount as the field returns it (`"50.00"`); `null` if empty.
  String? _newAmount;

  /// The row being edited in the row fields; `null` for a new row.
  int? _editing;
  final _taxFocus = FocusNode(debugLabel: 'vat-settings-pay-tax');

  /// The selected row of the table.
  int _selectedRow = 0;

  /// Bumped when the values come from the server: the fields take them.
  int _generation = 0;
  Object? _saveError;

  VatPeriodKey get _key => (org: widget.org, period: widget.period);

  @override
  void dispose() {
    _header?.dispose();
    _taxFocus.dispose();
    super.dispose();
  }

  /// Adopts the stored settings [n]: the fields and rows start from them.
  void _take(NamedReturnSettings n) {
    final s = n.settings;
    _header?.dispose();
    _header = FormModel(
      fields: _headerFields,
      initial: {
        _seaAmount.name: s.seaAmount,
        _taxDebt.name: _blankZero(s.taxDebt),
        _refundToAccount.name: _blankZero(s.refundToAccount),
        _bankAccount.name: s.refundBankAccount,
        _bankAccount.reprKey: n.bankAccountName,
      },
    );
    _payments = s.refundPayments;
    _storedPayments = s.refundPayments;
    _generation++;
  }

  static String? _blankZero(String v) =>
      (Decimal.tryParse(v)?.isZero ?? true) ? null : v;

  /// The fields or the rows differ from what is stored.
  bool get _dirty =>
      (_header?.changed ?? false) || !_samePayments(_payments, _storedPayments);

  static bool _samePayments(
    List<VatRefundPayment> a,
    List<VatRefundPayment> b,
  ) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!mapEquals(a[i].toJson(), b[i].toJson())) return false;
    }
    return true;
  }

  String? _value(FieldMeta f) => _header?.values[f.name]?.toString();

  VatReturnSettings get _settings => VatReturnSettings(
    seaAmount: _value(_seaAmount),
    taxDebt: _value(_taxDebt) ?? '0',
    refundToAccount: _value(_refundToAccount) ?? '0',
    refundBankAccount: _value(_bankAccount),
    refundPayments: _payments,
  );

  bool get _rowStarted =>
      _newTax != null || _treasury.trim().isNotEmpty || _newAmount != null;

  /// «Додати» / «Змінити»: the row fields into the table.
  void _putRow() {
    if (!_rowStarted) return;
    final row = VatRefundPayment(
      tax: _newTax ?? '',
      taxName: _newTaxName,
      treasuryAccount: _treasury.trim(),
      amount: _newAmount ?? '0',
    );
    setState(() {
      final rows = [..._payments];
      final i = _editing;
      if (i != null && i < rows.length) {
        rows[i] = row;
      } else {
        rows.add(row);
      }
      _payments = rows;
      _clearRow();
      // Clears the error, because its row paths depend on the row positions.
      _saveError = null;
    });
    _taxFocus.requestFocus();
  }

  void _clearRow() {
    _newTax = null;
    _newTaxName = null;
    _treasury = '';
    _newAmount = null;
    _editing = null;
    _generation++;
  }

  /// The row [i] into the row fields: to edit it ([edit]) or as a copy.
  void _takeRow(int i, {required bool edit}) {
    if (i < 0 || i >= _payments.length) return;
    final p = _payments[i];
    setState(() {
      _newTax = p.tax.isEmpty ? null : p.tax;
      _newTaxName = p.taxName;
      _treasury = p.treasuryAccount;
      _newAmount = p.amount;
      _editing = edit ? i : null;
      _generation++;
    });
    _taxFocus.requestFocus();
  }

  void _removeRow(int i) {
    if (i < 0 || i >= _payments.length) return;
    setState(() {
      _payments = [..._payments]..removeAt(i);
      if (_editing == i) _clearRow();
      _saveError = null;
    });
  }

  /// Ctrl+S: a row typed but not yet added is saved with the settings; a
  /// rejection stays in the banner and at the fields and rows.
  Future<String?> _save() async {
    if (_rowStarted) _putRow();
    if (!_dirty) return null;
    setState(() => _saveError = null);
    // What the save needs is read before the first gap.
    final vat = ref.read(vatApiProvider);
    final api = ref.read(apiProvider);
    try {
      final saved = await vat.saveReturnSettings(
        widget.org,
        widget.period,
        _settings,
      );
      final named = await _named(api, saved);
      if (!mounted) return null;
      setState(() => _take(named));
      widget.onSaved();
      return 'Налаштування декларації записано';
    } on Object catch (e) {
      if (mounted) setState(() => _saveError = e);
      return null;
    }
  }

  /// «Доступно до відшкодування: р. 20 − р. 20.1 = …»: the lines and the
  /// difference are the server's (`refundAvailable`).
  String _available() {
    final d = widget.declaration;
    return 'Доступно до відшкодування: р. 20 − р. 20.1 = '
        '${Fmt.amount(d.vatOf('20').toString())} − '
        '${Fmt.amount(d.vatOf('20.1').toString())} = '
        '${Fmt.amount(d.refundAvailable)} грн';
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(vatReturnSettingsProvider(_key));
    final header = _header;
    if (header == null) {
      return AsyncView<NamedReturnSettings>(
        value: value,
        compact: true,
        onRetry: () => ref.invalidate(vatReturnSettingsProvider(_key)),
        data: (n) {
          // The first answer: the fields start from it (later reloads of the
          // provider do not overwrite what is being typed).
          _take(n);
          return _block(_header!);
        },
      );
    }
    return _block(header);
  }

  /// The block's commands: «Додати» / «Змінити» for the row fields and
  /// «Записати» (Ctrl+S anywhere in the block).
  ///
  /// Every command writes the settings (`vat.declarationSettings.set`), so
  /// without the permission the fields are read-only and the commands are
  /// disabled with the server's reason. Read it in build.
  Permit get _write => methodPermit(ref, VatMethods.returnSettingsSet);

  List<AppAction> get _actions => [
    AppAction(
      id: 'putRow',
      label: _editing == null ? 'Додати' : 'Змінити',
      icon: _editing == null ? Icons.add : Icons.check,
      hint: AppCommands.byInput(
        context,
        keys: 'Рядок — у таблицю (Enter у полі «Сума»)',
        touch: 'Рядок — у таблицю',
      ),
      enabled: _write.isAllowed,
      disabledReason: _write.reason,
      run: () async {
        _putRow();
        return null;
      },
    ),
    AppAction(
      id: 'save',
      label: 'Записати',
      icon: Icons.save_outlined,
      shortcut: AppCommands.save,
      enabled: _write.isAllowed,
      disabledReason: _write.reason,
      run: _save,
    ),
  ];

  /// The keys of the «У рахунок інших платежів» table. They have no buttons;
  /// the empty table names them.
  List<AppAction> get _rowActions {
    final any = _payments.isNotEmpty;
    int selected() => _selectedRow.clamp(0, _payments.length - 1);
    Future<String?> Function() act(void Function() f) => () async {
      f();
      return null;
    };
    return [
      AppAction(
        id: 'newRow',
        label: 'Новий рядок',
        shortcut: AppCommands.create,
        enabled: _write.isAllowed,
        disabledReason: _write.reason,
        run: act(() {
          setState(_clearRow);
          _taxFocus.requestFocus();
        }),
      ),
      AppAction(
        id: 'editRow',
        label: 'Змінити рядок',
        shortcut: AppCommands.open,
        enabled: _write.isAllowed && any,
        disabledReason: _write.reason ?? 'Рядків немає',
        run: act(() => _takeRow(selected(), edit: true)),
      ),
      AppAction(
        id: 'copyRow',
        label: 'Скопіювати рядок',
        shortcut: AppCommands.copy,
        enabled: _write.isAllowed && any,
        disabledReason: _write.reason ?? 'Рядків немає',
        run: act(() => _takeRow(selected(), edit: false)),
      ),
      AppAction(
        id: 'removeRow',
        label: 'Видалити рядок',
        shortcut: AppCommands.markDeletion,
        enabled: _write.isAllowed && any,
        disabledReason: _write.reason ?? 'Рядків немає',
        run: act(() => _removeRow(selected())),
      ),
    ];
  }

  /// A part of the page that writes typed data: Ctrl+S, and the
  /// question before the changes are lost.
  Widget _block(FormModel header) => UnsavedGuard(
    dirty: () => _dirty || _rowStarted,
    changes: header,
    save: () async {
      await _save();
      return !_dirty;
    },
    discard: () {},
    title: 'Закрити налаштування декларації з ПДВ?',
    message:
        'Налаштування декларації змінено і не записано. Якщо закрити без '
        'запису, зміни буде втрачено.',
    child: ActionHost(
      actions: _actions,
      child: TabOrder.fieldsFirst(
        ListenableBuilder(
          listenable: header,
          builder: (context, _) => _form(context, header),
        ),
      ),
    ),
  );

  Widget _amountField(
    FormModel header,
    FieldMeta meta, {
    String? error,
    required bool busy,
  }) => SizedBox(
    width: 200,
    child: FieldEditor(
      key: ValueKey('vat-settings-${meta.name}-$_generation'),
      meta: meta,
      value: header.values[meta.name],
      errorText: error,
      readOnly: busy || !_write.isAllowed,
      onChanged: (v, _, {required commit}) {
        final text = v?.toString();
        header.set(meta.name, text == null || text.isEmpty ? null : text);
      },
    ),
  );

  Widget _form(BuildContext context, FormModel header) {
    final busy = ActionHost.of(context).busy;
    final errors = returnSettingsErrors(_saveError);
    final scheme = Theme.of(context).colorScheme;
    final rowErrors = [
      for (var i = 0; i < _payments.length; i++) refundPaymentErrors(errors, i),
    ];
    final anyRowError = rowErrors.any((e) => e.isNotEmpty);
    return FocusTraversalGroup(
      child: TitledCard(
        key: const Key('vat-settings'),
        title: 'Від\'ємне значення',
        icon: Icons.account_balance_outlined,
        subtitle: 'Рядки 20.1, 20.2 і сума за п. 200¹.3 ПКУ',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              _available(),
              key: const Key('vat-settings-available'),
              style: DsText.caption(context),
            ),
            const SizedBox(height: DsSpace.md),
            Wrap(
              spacing: DsSpace.lg,
              runSpacing: DsSpace.lg,
              children: [
                _amountField(
                  header,
                  _taxDebt,
                  error: errors[_taxDebt.name],
                  busy: busy,
                ),
                _amountField(
                  header,
                  _seaAmount,
                  error: errors[_seaAmount.name],
                  busy: busy,
                ),
                _amountField(
                  header,
                  _refundToAccount,
                  error: errors[_refundToAccount.name],
                  busy: busy,
                ),
                SizedBox(
                  width: 320,
                  child: FieldEditor(
                    key: ValueKey('vat-settings-bankAccount-$_generation'),
                    meta: _bankAccount,
                    value: header.values[_bankAccount.name],
                    repr: header.reprs[_bankAccount.name],
                    org: widget.org,
                    dataIn: {'kind': refundBankAccountKinds},
                    readOnly: busy || !_write.isAllowed,
                    errorText: errors[_bankAccount.name],
                    onChanged: (v, r, {required commit}) =>
                        header.set(_bankAccount.name, v?.toString(), repr: r),
                  ),
                ),
              ],
            ),
            const SizedBox(height: DsSpace.lg),
            SectionTitle.minor('У рахунок інших платежів (рядок 20.2.2)'),
            const SizedBox(height: DsSpace.sm),
            Wrap(
              spacing: DsSpace.lg,
              runSpacing: DsSpace.lg,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                SizedBox(
                  width: 260,
                  child: FieldEditor(
                    key: ValueKey('vat-settings-pay-tax-$_generation'),
                    meta: const FieldMeta(
                      name: 'tax',
                      label: 'Податок',
                      kind: FieldKind.ref,
                      refType: 'tax',
                    ),
                    value: _newTax,
                    repr: _newTaxName,
                    org: widget.org,
                    focusNode: _taxFocus,
                    readOnly: busy || !_write.isAllowed,
                    errorText: errors['refundPayments'],
                    onChanged: (v, r, {required commit}) => setState(() {
                      _newTax = v?.toString();
                      _newTaxName = r;
                    }),
                  ),
                ),
                SizedBox(
                  width: 260,
                  child: FieldEditor(
                    key: ValueKey('vat-settings-pay-account-$_generation'),
                    meta: _paymentTreasury,
                    value: _treasury,
                    readOnly: busy || !_write.isAllowed,
                    onChanged: (v, _, {required commit}) =>
                        setState(() => _treasury = v?.toString() ?? ''),
                  ),
                ),
                SizedBox(
                  width: 160,
                  // Enter adds the row, as «Додати» does, and the focus moves
                  // to the tax of the next one.
                  child: EnterSubmits(
                    onSubmit: _putRow,
                    child: FieldEditor(
                      key: ValueKey('vat-settings-pay-amount-$_generation'),
                      meta: _paymentAmount,
                      value: _newAmount,
                      readOnly: busy || !_write.isAllowed,
                      onChanged: (v, _, {required commit}) =>
                          setState(() => _newAmount = v?.toString()),
                    ),
                  ),
                ),
                const ActionButtons(only: ['putRow']),
              ],
            ),
            const SizedBox(height: DsSpace.sm),
            ActionHost(
              actions: _rowActions,
              // «⋮» of the rows: «Новий рядок» (Ins), «Змінити» (F2),
              // «Скопіювати» (F9), «Видалити» (Del) for a finger
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Align(
                    alignment: Alignment.centerRight,
                    child: ActionMoreButton(),
                  ),
                  DenseTable<VatRefundPayment>(
                    key: const Key('vat-settings-payments'),
                    semanticsId: 'vat.refundPayments',
                    rows: _payments,
                    maxVisibleRows: _payments.length < 2 ? 2 : _payments.length,
                    onSelectionChanged: (i, _) => _selectedRow = i,
                    onActivate: (i, _) => _takeRow(i, edit: true),
                    emptyText: AppCommands.byInput(
                      context,
                      keys:
                          'Немає. ${AppCommands.createKey} — новий рядок; Enter / F2 — змінити, '
                          'F9 — скопіювати, Del — вилучити',
                      touch: 'Немає. «Новий рядок» — у меню «⋮».',
                    ),
                    rowTextStyle: (context, p) =>
                        rowErrors[_payments.indexOf(p)].isEmpty
                        ? null
                        : TextStyle(color: scheme.toneColor(StatusTone.error)),
                    columns: [
                      GridColumn(
                        id: 'tax',
                        label: 'Податок',
                        value: (p) => p.taxName ?? p.tax,
                        flex: 3,
                      ),
                      GridColumn(
                        id: 'treasuryAccount',
                        label: 'Рахунок у Казначействі',
                        value: (p) => p.treasuryAccount,
                        flex: 3,
                      ),
                      GridColumn(
                        id: 'amount',
                        role: ColumnRole.amount,
                        label: 'Сума, грн',
                        value: (p) => Fmt.amount(p.amount),
                      ),
                      if (anyRowError)
                        GridColumn(
                          id: 'error',
                          label: 'Помилка',
                          value: (p) =>
                              rowErrors[_payments.indexOf(p)].join('; '),
                          flex: 4,
                        ),
                      GridColumn(
                        id: 'open',
                        role: ColumnRole.mark,
                        label: '',
                        value: (_) => '',
                        sortable: false,
                        builder: (context, p) => ToolbarIconButton(
                          tooltip: AppCommands.withKey(
                            context,
                            'Вилучити',
                            AppCommands.markDeletion,
                          ),
                          // Del on the row; Tab and Enter pass the button by.
                          inTabOrder: false,
                          dense: true,
                          onPressed: busy
                              ? null
                              : () => _removeRow(_payments.indexOf(p)),
                          icon: Icons.close,
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(height: DsSpace.sm),
            Text(
              'п. 200.4 «б» ПКУ: до відшкодування — лише ПДВ, фактично '
              'сплачений постачальникам.',
              key: const Key('vat-settings-paid-hint'),
              style: DsText.captionMuted(context),
            ),
            if (_saveError case final e?) ...[
              const SizedBox(height: DsSpace.md),
              ErrorBanner(
                error: e,
                onClose: () => setState(() => _saveError = null),
              ),
            ],
            const SizedBox(height: DsSpace.md),
            Wrap(
              spacing: DsSpace.md,
              runSpacing: DsSpace.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                const ActionButtons(only: ['save']),
                if (_dirty)
                  Text(
                    'Є незаписані зміни',
                    key: const Key('vat-settings-dirty'),
                    style: DsText.caption(context),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
