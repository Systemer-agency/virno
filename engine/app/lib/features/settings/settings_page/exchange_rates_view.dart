import '../../../core/ui/tab_order.dart';

import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/file_format.dart';
import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/period_lock.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/session.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../settings_api.dart';

/// Official (НБУ) rate of a currency from a date (`rates.list` row).
class ExchangeRate {
  const ExchangeRate({
    required this.currency,
    required this.date,
    required this.rate,
  });

  factory ExchangeRate.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ExchangeRate(
      currency: r.stringOr('currency', ''),
      date: r.stringOr('date', ''),
      rate: r.optString('rate') ?? '',
    );
  }

  final String currency;

  /// Date from which the rate applies (`YYYY-MM-DD`).
  final String date;

  /// Wire decimal, UAH per one unit of the currency.
  final String rate;
}

/// The rate applying on [date]: the latest one dated on or before it.
ExchangeRate? rateOn(List<ExchangeRate> rates, String date) {
  ExchangeRate? found;
  for (final r in rates) {
    if (r.date.compareTo(date) <= 0 &&
        (found == null || r.date.compareTo(found.date) > 0)) {
      found = r;
    }
  }
  return found;
}

/// Warning when the rate applying on [today] was set before the month of
/// [today]: documents of the month would silently use an outdated rate.
String? staleRateWarning(
  List<ExchangeRate> rates,
  String currency,
  String today,
) {
  final current = rateOn(rates, today);
  final monthStart = '${today.substring(0, 7)}-01';
  if (current == null) {
    return 'Курсу $currency на ${Fmt.date(today)} немає: документи у валюті '
        'не зможуть визначити суму в гривнях. Додайте курс.';
  }
  if (current.date.compareTo(monthStart) < 0) {
    return 'Останній курс $currency встановлено з ${Fmt.date(current.date)}: '
        'документи та переоцінка після цієї дати використовують його. '
        'Додайте актуальний курс НБУ.';
  }
  return null;
}

final exchangeRatesProvider = FutureProvider.autoDispose
    .family<List<ExchangeRate>, String>((ref, currency) async {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.rates);
      final list = asJsonList(
        await ref.watch(rpcProvider).call('rates.list', {'currency': currency}),
        'rates.list',
      );
      return [
        for (final j in list) ExchangeRate.fromJson(asJsonMap(j, 'rates.list')),
      ]..sort((a, b) => b.date.compareTo(a.date));
    });

/// Foreign currencies of the `currency` catalog (codes such as `USD`).
final foreignCurrenciesProvider = FutureProvider.autoDispose<List<CatalogItem>>(
  (ref) async {
    final national = (await metaModelOf(ref)).nationalCurrency;
    final page = await ref
        .watch(apiProvider)
        .catalogList(type: 'currency', limit: 200);
    return [
      for (final c in page.items)
        if (!c.isGroup && !c.deletionMark && c.code != national) c,
    ];
  },
);

/// The file formats of the official НБУ rates (bank.gov.ua) that `rates.import`
/// reads.
const ratesFileFormats = [FileFormat.json, FileFormat.xml, FileFormat.csv];

/// Picks a file of the official rates of the НБУ downloaded from
/// bank.gov.ua ([ratesFileFormats]). Overridden in tests.
typedef RatesFilePicker = Future<({String name, Uint8List bytes})?> Function();

Future<({String name, Uint8List bytes})?> pickRatesFile() async {
  final file = await openFile(
    acceptedTypeGroups: [
      XTypeGroup(
        label: 'Курси НБУ (${ratesFileFormats.map((f) => f.label).join(', ')})',
        // A file name keeps its extension in either case (`RATES.XML`).
        extensions: [
          for (final f in ratesFileFormats) f.extension,
          for (final f in ratesFileFormats) f.extension.toUpperCase(),
        ],
      ),
      const XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Відкрити',
  );
  if (file == null) return null;
  return (name: file.name, bytes: await file.readAsBytes());
}

final ratesFilePickerProvider = Provider<RatesFilePicker>(
  (ref) => pickRatesFile,
);

/// What `rates.import` sets (or, with `dryRun`, would set) for a currency.
class RatesImportCurrency {
  const RatesImportCurrency({
    required this.currency,
    required this.from,
    required this.to,
    required this.added,
    required this.replaced,
  });

  factory RatesImportCurrency.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RatesImportCurrency(
      currency: r.stringOr('currency', ''),
      from: r.stringOr('from', ''),
      to: r.stringOr('to', ''),
      added: r.intOr('added', 0),
      replaced: r.intOr('replaced', 0),
    );
  }

  final String currency;
  final String from;
  final String to;
  final int added;
  final int replaced;
}

/// The result of `rates.import`: the rates by currency, the currencies of
/// the file not in the catalog, the closed periods.
class RatesImport {
  const RatesImport({
    required this.currencies,
    required this.added,
    required this.replaced,
    required this.unchanged,
    required this.skipped,
    required this.warnings,
  });

  factory RatesImport.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RatesImport(
      currencies: [
        for (final c in r.mapList('currencies'))
          RatesImportCurrency.fromJson(c),
      ],
      added: r.intOr('added', 0),
      replaced: r.intOr('replaced', 0),
      unchanged: r.intOr('unchanged', 0),
      skipped: r.stringList('skipped'),
      warnings: r.notices('warnings'),
    );
  }

  final List<RatesImportCurrency> currencies;
  final int added;
  final int replaced;
  final int unchanged;
  final List<String> skipped;
  final List<ServerNotice> warnings;

  /// Rates the import writes.
  int get changes => added + replaced;
}

/// «Курси валют»: the history of official rates by currency and entry of a new
/// rate from a date (`rates.set`). Foreign currency documents and the month-end
/// revaluation take the latest rate dated on or before their date.
///
/// [currency] is the currency shown first (`/settings?tab=rates&currency=EUR`:
/// «Курси валют» of a currency card); `null` means the first foreign one.
class ExchangeRatesView extends ConsumerStatefulWidget {
  const ExchangeRatesView({super.key, this.currency});

  final String? currency;

  @override
  ConsumerState<ExchangeRatesView> createState() => _ExchangeRatesViewState();
}

class _ExchangeRatesViewState extends ConsumerState<ExchangeRatesView> {
  late String? _currency = widget.currency;
  final _model = FormModel(fields: _rateFields(''));

  /// A new form after each rate set: the rate field starts empty again
  /// (an editor keeps its text while it has the focus).
  var _form = GlobalKey<FormBuilderState>();

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  /// «Встановити курс»: `rates.set` of the typed rate from «Діє з».
  Future<String?> _save(String currency, String today) async {
    final date = _model.values['date']?.toString() ?? _defaultDate(today);
    final wire = _model.values['rate']?.toString();
    final value = wire == null ? null : Decimal.tryParse(wire);
    if (wire == null || value == null || value.isZero || value.isNegative) {
      _showErrors(
        ValidationErrors.of(
          clientValidationError(const [
            FieldMessage(
              field: 'rate',
              message: 'Курс має бути більшим за нуль',
            ),
          ]),
        ),
      );
      return null;
    }
    final params = {'currency': currency, 'date': date, 'rate': wire};
    // The rate is written once confirmed, even if the page has gone by then.
    final rpc = ref.read(rpcProvider);
    try {
      // A rate from a date that already has one replaces it, and a date in a
      // closed period means its months must be re-closed. The server reports
      // both before anything is written, and the accountant confirms.
      final check = JsonReader(
        asJsonMap(await rpc.call('rates.check', params), 'rates.check'),
      );
      final before = check.optString('before');
      final warnings = check.notices('warnings');
      final replaces = before != null && Decimal.tryParse(before) != value;
      if (replaces || warnings.isNotEmpty) {
        if (!mounted) return null;
        final ok = await _confirmChange(
          currency,
          date,
          wire,
          replaces ? before : null,
          warnings,
        );
        if (!ok || !mounted) return null;
      }
      await rpc.call('rates.set', params);
    } on Object catch (e) {
      final errors = ValidationErrors.of(e);
      if (errors.isEmpty) rethrow;
      _showErrors(errors);
      return null;
    }
    if (!mounted) return null;
    ref.invalidate(exchangeRatesProvider(currency));
    _model.set('rate', null);
    setState(() => _form = GlobalKey<FormBuilderState>());
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _form.currentState?.focusField('rate'),
    );
    // One message at a time: nine rates entered in a row must not queue nine
    // snack bars that keep showing on other screens. The snack of an action's
    // returned text does not replace the current one, so the action shows it
    // itself.
    showSnack(
      context,
      'Курс $currency з ${Fmt.date(date)}: ${Fmt.rate(wire)} грн',
      replace: true,
    );
    return null;
  }

  /// «Завантажити з файлу НБУ»: imports the bank.gov.ua file (from a file,
  /// without the network). The server first reads it in a dry run (`dryRun` of
  /// the API): what is added, replaced and skipped, and which closed periods
  /// get a new rate. After the accountant confirms, `rates.import` sets the
  /// rates as «Встановити курс» does.
  Future<String?> _import() async {
    final file = await ref.read(ratesFilePickerProvider)();
    if (file == null || !mounted) return null;
    final params = {'fileName': file.name, 'base64': base64Encode(file.bytes)};
    final rpc = ref.read(rpcProvider);
    final preview = RatesImport.fromJson(
      JsonReader(
        asJsonMap(
          await rpc.call('rates.import', {...params, 'dryRun': true}),
          'rates.import',
        ),
      ).mapOr('result'),
    );
    if (preview.changes == 0) {
      return 'Курси з файлу ${file.name} уже є в програмі: змін немає';
    }
    if (!mounted) return null;
    final ok = await _confirmImport(file.name, preview);
    if (!ok || !mounted) return null;
    final done = RatesImport.fromJson(
      asJsonMap(await rpc.call('rates.import', params), 'rates.import'),
    );
    if (!mounted) return null;
    for (final c in done.currencies) {
      ref.invalidate(exchangeRatesProvider(c.currency));
    }
    return 'Курси НБУ з файлу: додано ${done.added}, замінено ${done.replaced}';
  }

  /// «Завантажити курси НБУ?»: the rates by currency the file sets, the
  /// currencies it has but the catalog does not, the closed periods (a
  /// dangerous change, the focus is on «Скасувати»).
  Future<bool> _confirmImport(
    String name,
    RatesImport plan,
  ) => showConfirmDialog(
    context,
    key: const Key('rates-import-confirm'),
    title: 'Завантажити курси НБУ з файлу?',
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Файл $name.'),
        for (final c in plan.currencies)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.sm),
            child: Text(
              '${c.currency}: ${Fmt.date(c.from)} – ${Fmt.date(c.to)}, '
              'нових курсів ${c.added}'
              '${c.replaced > 0 ? ', замінить ${c.replaced}' : ''}',
              key: Key('rates-import-${c.currency}'),
            ),
          ),
        if (plan.unchanged > 0)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.sm),
            child: Text('Уже є і не зміняться: ${plan.unchanged}'),
          ),
        if (plan.skipped.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.sm),
            child: Text(
              'Валют ${plan.skipped.join(', ')} немає в довіднику «Валюти»: '
              'їхні курси не завантажуються',
              key: const Key('rates-import-skipped'),
            ),
          ),
        if (plan.warnings.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.md),
            child: ServerNotices(
              key: const Key('rates-import-warnings'),
              plan.warnings,
              dense: true,
            ),
          ),
      ],
    ),
    confirmLabel: 'Завантажити',
    confirmKey: const Key('rates-import-ok'),
    destructive: plan.warnings.isNotEmpty,
  );

  /// «Замінити курс …?»: the rate recorded from [date] ([before]; `null` for a
  /// new date) and what happens to the closed periods of [warnings]. Enter
  /// confirms replacing a rate in an open period; a rate in a closed period is
  /// a dangerous change, so focus is on «Скасувати».
  Future<bool> _confirmChange(
    String currency,
    String date,
    String wire,
    String? before,
    List<ServerNotice> warnings,
  ) => showConfirmDialog(
    context,
    key: const Key('rates-change-confirm'),
    title: before != null
        ? 'Замінити курс $currency з ${Fmt.date(date)}?'
        : 'Встановити курс $currency у закритому періоді?',
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          before != null
              ? 'Курс $currency з ${Fmt.date(date)} уже є: '
                    '${Fmt.rate(before)} грн. Новий курс: ${Fmt.rate(wire)} '
                    'грн — він замінить наявний.'
              : 'Новий курс $currency з ${Fmt.date(date)}: '
                    '${Fmt.rate(wire)} грн.',
          key: const Key('rates-change-text'),
        ),
        if (warnings.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.md),
            child: ServerNotices(
              key: const Key('rates-change-warnings'),
              warnings,
              dense: true,
            ),
          ),
      ],
    ),
    confirmLabel: before != null ? 'Замінити' : 'Встановити',
    confirmKey: const Key('rates-change-ok'),
    destructive: warnings.isNotEmpty,
  );

  void _showErrors(ValidationErrors errors) {
    _model.errors = errors;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _form.currentState?.focusFirstError(),
    );
  }

  /// The date a new rate applies from by default: the working period's date, as
  /// for a new document (the last day of a past month, today for the current
  /// one), not the server date, which would leave January's rate dated in
  /// November.
  String _defaultDate(String today) =>
      draftDateFor(ref.read(workingPeriodProvider), today, null).date ?? today;

  @override
  Widget build(BuildContext context) {
    final currencies = ref.watch(foreignCurrenciesProvider);
    final today = ref.watch(settingsTodayProvider);
    // A new working period changes the default date of a new rate.
    ref.watch(workingPeriodProvider);
    return Padding(
      padding: const EdgeInsets.all(DsSpace.lg),
      child: AsyncView<List<CatalogItem>>(
        value: currencies,
        onRetry: () => ref.invalidate(foreignCurrenciesProvider),
        data: (list) {
          if (list.isEmpty) {
            return const EmptyState(
              icon: Icons.currency_exchange,
              message: 'У довіднику валют немає іноземних валют.',
            );
          }
          final code = list.any((c) => c.code == _currency)
              ? _currency!
              : list.first.code;
          // This page writes typed data, so it asks before a typed rate that
          // has not been set is lost.
          return UnsavedGuard(
            dirty: () => '${_model.values['rate'] ?? ''}'.trim().isNotEmpty,
            changes: _model,
            save: () async {
              await _save(code, today);
              return '${_model.values['rate'] ?? ''}'.trim().isEmpty;
            },
            discard: () {},
            title: 'Закрити курси валют?',
            message:
                'Курс введено і не встановлено. Якщо закрити без запису, його '
                'буде втрачено.',
            child: ActionHost(
              actions: [
                AppAction(
                  id: 'setRate',
                  label: 'Встановити курс',
                  icon: Icons.add,
                  shortcut: AppCommands.submit,
                  primary: true,
                  run: () => _save(code, today),
                ),
                AppAction(
                  id: 'importRates',
                  label: 'Завантажити з файлу НБУ',
                  icon: Icons.file_upload_outlined,
                  run: _import,
                ),
              ],
              child: TabOrder.fieldsFirst(_body(context, list, code, today)),
            ),
          );
        },
      ),
    );
  }

  Widget _body(
    BuildContext context,
    List<CatalogItem> currencies,
    String currency,
    String today,
  ) {
    final rates = ref.watch(exchangeRatesProvider(currency));
    final loaded = rates.value;
    final current = loaded == null ? null : rateOn(loaded, today);
    final warning = loaded == null
        ? null
        : staleRateWarning(loaded, currency, today);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Wrap(
          spacing: DsSpace.lg,
          runSpacing: DsSpace.lg,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            AppSegmented<String>(
              key: const Key('rates-currency'),
              segments: [
                for (final c in currencies)
                  AppSegment(c.code, c.code, tooltip: c.name),
              ],
              selected: currency,
              onChanged: (c) => setState(() => _currency = c),
            ),
            if (current != null)
              Text(
                'Курс на ${Fmt.date(today)}: ${Fmt.rate(current.rate)} грн '
                '(діє з ${Fmt.date(current.date)})',
                key: const Key('rates-current'),
                style: const TextStyle(fontFeatures: AppTheme.tabularFigures),
              ),
          ],
        ),
        if (warning != null) ...[
          const SizedBox(height: DsSpace.md),
          NoticeBanner(
            key: const Key('rates-warning'),
            tone: StatusTone.warning,
            text: warning,
          ),
        ],
        const SizedBox(height: DsSpace.lg),
        ListenableBuilder(
          listenable: _model,
          builder: (context, _) => Wrap(
            spacing: DsSpace.lg,
            runSpacing: DsSpace.lg,
            crossAxisAlignment: WrapCrossAlignment.start,
            children: [
              // Two tracks of the grid: «Діє з» and the rate side by side.
              SizedBox(
                width: 2 * DsForm.track + DsForm.gap,
                child: FormBuilder(
                  key: _form,
                  fields: _rateFields(currency),
                  values: {
                    ..._model.values,
                    'date': _model.values['date'] ?? _defaultDate(today),
                  },
                  errors: _model.errors,
                  readOnly: ActionHost.of(context).busy,
                  onChanged: _model.set,
                ),
              ),
              const ActionButtons(),
            ],
          ),
        ),
        const SizedBox(height: DsSpace.lg),
        Expanded(
          child: Card(
            clipBehavior: Clip.antiAlias,
            child: AsyncView<List<ExchangeRate>>(
              value: rates,
              onRetry: () => ref.invalidate(exchangeRatesProvider(currency)),
              data: (list) => DenseTable<ExchangeRate>(
                semanticsId: 'settings.exchangeRates',
                rows: list,
                emptyText: 'Курсів $currency ще немає',
                columns: [
                  GridColumn(
                    id: 'date',
                    role: ColumnRole.code,
                    label: 'Діє з',
                    value: (r) => Fmt.date(r.date),
                  ),
                  GridColumn(
                    id: 'rate',
                    role: ColumnRole.amount,
                    label: 'Курс, грн',
                    value: (r) => Fmt.rate(r.rate),
                  ),
                  GridColumn(
                    id: 'current',
                    label: '',
                    value: (r) => identical(r, current)
                        ? 'чинний на ${Fmt.date(today)}'
                        : '',
                    flex: 1,
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// «Діє з» and the rate of the new value. The rate field's hint shows the
/// format, not another currency's figure.
List<FieldMeta> _rateFields(String currency) => [
  const FieldMeta(
    name: 'date',
    label: 'Діє з',
    kind: FieldKind.date,
    required: true,
  ),
  FieldMeta(
    name: 'rate',
    label: 'Курс, грн за 1 $currency',
    kind: FieldKind.rate,
    required: true,
    hint: '0,0000',
  ),
];
