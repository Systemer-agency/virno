import '../../../core/ui/tab_order.dart';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/meta.dart';
import '../../../core/server_permits.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/validation/validation_errors.dart';
import '../profit_tax_api.dart';
import '../profit_tax_models.dart';

/// Normalizes an amount typed by the accountant (`1 250 000,50` →
/// `1250000.50`); `null` when it is not an amount ≥ 0 with up to two
/// decimals.
String? parseAmountInput(String input) {
  final v = input.replaceAll(RegExp(r'[\s  ]'), '').replaceAll(',', '.');
  if (!RegExp(r'^\d+(\.\d{1,2})?$').hasMatch(v)) return null;
  final parts = v.split('.');
  return '${parts[0]}.${parts.length > 1 ? parts[1].padRight(2, '0') : '00'}';
}

/// «Податок на прибуток: режим року» (ПКУ пп. 134.1.1, п. 137.4, 137.5,
/// п. 140.4.4): the previous year's income, which decides the reporting period
/// and whether tax differences are mandatory (limit 40 млн грн), and the
/// negative taxable object of previous years as of 1 January. An enterprise
/// whose previous year is not kept in the program can enter both.
Future<void> showProfitTaxRegimeDialog(
  BuildContext context, {
  required String org,
  required int year,
}) => showAppDialog<void>(
  context,
  builder: (context) => AppDialog(
    key: const Key('profit-tax-regime-dialog'),
    title: 'Податок на прибуток: режим $year року',
    closeButton: true,
    dismiss: DialogDismiss.close,
    dividers: true,
    scrollable: false,
    padded: false,
    child: _RegimeBody(org: org, year: year),
  ),
);

/// `profitTax.regime.get` and `profitTax.taxLoss.get` of a year.
final _regimeProvider = FutureProvider.autoDispose
    .family<(ProfitTaxRegime, TaxLossState), ({String org, int year})>((
      ref,
      key,
    ) async {
      final api = ref.watch(profitTaxApiProvider);
      final regime = await api.profitTaxRegime(key.org, key.year);
      final loss = await api.taxLoss(key.org, key.year);
      return (regime, loss);
    });

class _RegimeBody extends ConsumerStatefulWidget {
  const _RegimeBody({required this.org, required this.year});

  final String org;
  final int year;

  @override
  ConsumerState<_RegimeBody> createState() => _RegimeBodyState();
}

class _RegimeBodyState extends ConsumerState<_RegimeBody> {
  late final _key = (org: widget.org, year: widget.year);
  late final FieldMeta _incomeField = FieldMeta(
    name: 'income',
    label: 'Дохід ${widget.year - 1} року, грн',
    kind: FieldKind.amount,
    hint: 'Для підприємства без даних ${widget.year - 1} року в програмі',
  );
  late final FieldMeta _lossField = FieldMeta(
    name: 'loss',
    label: 'Від\'ємне значення на 01.01.${widget.year}, грн',
    kind: FieldKind.amount,
    hint:
        'Не перенесене в декларації за ${widget.year - 1} рік, позитивним '
        'числом',
  );
  late final _income = FormModel(fields: [_incomeField]);
  late final _loss = FormModel(fields: [_lossField]);

  @override
  void initState() {
    super.initState();
    // Every server response puts the entered values into the fields.
    ref.listenManual(_regimeProvider(_key), (_, next) {
      if (next case AsyncData(value: (final regime, final loss))) {
        _income.set('income', regime.entered);
        _loss.set('loss', loss.entered);
      }
    }, fireImmediately: true);
  }

  @override
  void dispose() {
    _income.dispose();
    _loss.dispose();
    super.dispose();
  }

  /// The amount in [field] of [model] in the form the server accepts; `null`,
  /// with a message under the field, if it is not an amount ≥ 0.
  String? _amountOf(FormModel model, String field, String example) {
    final v = parseAmountInput('${model.values[field] ?? ''}');
    if (v == null) {
      model.errors = ValidationErrors([
        ValidationError(
          message: 'Введіть суму в гривнях, наприклад $example',
          path: [field],
        ),
      ]);
    }
    return v;
  }

  Future<String?> _saveIncome({bool remove = false}) async {
    final String? v;
    if (remove) {
      v = null;
    } else {
      v = _amountOf(_income, 'income', '38 500 000,00');
      if (v == null) return null;
    }
    await ref
        .read(profitTaxApiProvider)
        .setPriorYearIncome(widget.org, widget.year, v);
    // The value is written, so the entry now holds what is stored.
    _income.accept();
    // A closed dialog has nothing to refresh.
    if (mounted) ref.invalidate(_regimeProvider(_key));
    return remove
        ? 'Введений дохід ${widget.year - 1} року видалено'
        : 'Дохід ${widget.year - 1} року записано';
  }

  Future<String?> _saveLoss({bool remove = false}) async {
    final v = remove ? '0.00' : _amountOf(_loss, 'loss', '120 000,00');
    if (v == null) return null;
    await ref.read(profitTaxApiProvider).setTaxLoss(widget.org, widget.year, v);
    _loss.accept();
    if (mounted) ref.invalidate(_regimeProvider(_key));
    return remove
        ? 'Введене від\'ємне значення видалено'
        : 'Від\'ємне значення на 01.01.${widget.year} записано';
  }

  @override
  Widget build(BuildContext context) {
    final data = ref.watch(_regimeProvider(_key));
    final value = data.value;
    // Without the right the commands say the reason of the server.
    final income = methodPermit(ref, priorYearIncomeSetMethod);
    final loss = methodPermit(ref, taxLossSetMethod);
    final lossEditable = value?.$2.editable ?? false;
    // Ctrl+S writes what is typed in either entry (a dialog that
    // writes typed data keeps the contract of a form).
    Future<String?> saveTyped() async {
      String? said;
      if (_income.changed) said = await _saveIncome();
      if (!mounted) return said;
      if (lossEditable && _loss.changed) said = await _saveLoss() ?? said;
      return said;
    }

    return UnsavedGuard(
      dirty: () => _income.changed || (lossEditable && _loss.changed),
      changes: Listenable.merge([_income, _loss]),
      save: () async {
        await saveTyped();
        return !_income.changed && !(lossEditable && _loss.changed);
      },
      discard: () {},
      title: 'Закрити режим податку на прибуток?',
      message:
          'Суму введено і не записано. Якщо закрити без запису, її буде '
          'втрачено.',
      child: ActionHost(
        actions: [
          AppAction(
            id: 'saveTyped',
            label: 'Записати введене',
            shortcut: AppCommands.save,
            enabled:
                (income.isAllowed && _income.changed) ||
                (lossEditable && loss.isAllowed && _loss.changed),
            disabledReason: 'Нічого не змінено',
            run: saveTyped,
          ),
          AppAction(
            id: 'saveIncome',
            label: 'Записати',
            primary: true,
            enabled: income.isAllowed,
            disabledReason: income.reason,
            run: _saveIncome,
          ),
          if (value?.$1.entered != null)
            AppAction(
              id: 'incomeFromBooks',
              label: 'Брати з обліку',
              enabled: income.isAllowed,
              disabledReason: income.reason,
              run: () => _saveIncome(remove: true),
            ),
          if (value?.$2.editable ?? false) ...[
            AppAction(
              id: 'saveTaxLoss',
              label: 'Записати',
              primary: true,
              enabled: loss.isAllowed,
              disabledReason: loss.reason,
              run: _saveLoss,
            ),
            if (value?.$2.entered != null)
              AppAction(
                id: 'removeTaxLoss',
                label: 'Видалити',
                destructive: true,
                // Irreversible: the entered amount is deleted.
                confirm:
                    'Введене від\'ємне значення на 01.01.${widget.year} буде '
                    'видалено.',
                enabled: loss.isAllowed,
                disabledReason: loss.reason,
                run: () => _saveLoss(remove: true),
              ),
          ],
        ],
        child: TabOrder.fieldsFirst(
          Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Flexible(
                child: AsyncView<(ProfitTaxRegime, TaxLossState)>(
                  value: data,
                  onRetry: () => ref.invalidate(_regimeProvider(_key)),
                  data: (d) => _content(context, d.$1, d.$2),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// One field of [model] with the buttons of [actions] beside it.
  Widget _entry(FormModel model, FieldMeta field, List<String> actions) => Wrap(
    spacing: DsSpace.md,
    runSpacing: DsSpace.md,
    crossAxisAlignment: WrapCrossAlignment.center,
    children: [
      SizedBox(
        width: 300,
        child: ListenableBuilder(
          listenable: model,
          builder: (context, _) => FormBuilder(
            fields: [field],
            values: model.values,
            errors: model.errors,
            onChanged: model.set,
          ),
        ),
      ),
      ActionButtons(only: actions),
      // The entry's «⋮» menu holds the actions that have no separate button
      // (none at present).
      const ActionMoreButton(),
    ],
  );

  Widget _content(
    BuildContext context,
    ProfitTaxRegime regime,
    TaxLossState loss,
  ) {
    final theme = Theme.of(context);
    final prev = widget.year - 1;
    return SingleChildScrollView(
      padding: const EdgeInsets.symmetric(horizontal: DsDialog.padding),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Звітний період і обов\'язковість податкових різниць '
            'залежать від річного доходу $prev року за правилами '
            'бухгалтерського обліку без непрямих податків (рядок '
            '2280 ф. 2): понад ${Fmt.amount(regime.limit)} грн — '
            'квартальні декларації і обов\'язкові різниці (ПКУ '
            'пп. 134.1.1, п. 137.4, 137.5).',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: DsSpace.md),
          Text(
            'Дохід $prev року: '
            '${regime.priorYearIncome == null ? '—' : '${Fmt.amount(regime.priorYearIncome)} грн'}'
            ' (${regime.incomeSourceLabel})',
            key: const Key('regime-income'),
          ),
          Text(
            'Звітний період ${widget.year}: '
            '${profitTaxPeriodLabel(regime.period)}'
            '${regime.period != regime.policyPeriod ? ' (в обліковій політиці — ${profitTaxPeriodLabel(regime.policyPeriod)})' : ''}',
            key: const Key('regime-period'),
          ),
          Text(
            'Податкові різниці: '
            '${regime.applyDifferences ? 'застосовуються' : 'не застосовуються'}'
            '${regime.overLimit ? ' (обов\'язково: дохід перевищує ліміт)' : ''}',
            key: const Key('regime-differences'),
          ),
          for (final o in regime.overrides)
            Text('• $o', style: TextStyle(color: theme.colorScheme.tertiary)),
          const SizedBox(height: DsSpace.md),
          _entry(_income, _incomeField, const [
            'saveIncome',
            'incomeFromBooks',
          ]),
          const Divider(height: 28),
          Text(
            'Від\'ємне значення об\'єкта оподаткування минулих '
            'років на 01.01.${widget.year} зменшує об\'єкт '
            'оподаткування року (ПКУ п. 140.4.4'
            '${loss.largeTaxpayer ? '; великий платник — на 50 %' : ''}).',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: DsSpace.sm),
          Text(
            'На 01.01.${widget.year}: ${Fmt.amount(loss.opening)} '
            'грн (${loss.sourceLabel}); зараховано в році: '
            '${Fmt.amount(loss.deducted)} грн'
            '${loss.carriedForward == null ? '' : '; переноситься на ${widget.year + 1}: ${Fmt.amount(loss.carriedForward)} грн'}',
            key: const Key('tax-loss-state'),
          ),
          const SizedBox(height: DsSpace.md),
          if (!loss.editable)
            Text(
              'Грудень $prev року закрито в програмі: значення '
              'розраховано з декларації за $prev рік і вручну не '
              'вводиться.',
              style: TextStyle(color: theme.colorScheme.onSurfaceVariant),
            )
          else
            _entry(_loss, _lossField, const ['saveTaxLoss', 'removeTaxLoss']),
        ],
      ),
    );
  }
}
