import 'dart:async';

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/file_saver.dart';
import '../../../shell/routes.dart';
import '../../setup/setup_fields.dart';
import '../../setup/setup_logic.dart';
import '../../setup/setup_slots.dart';
import '../migration_api.dart';
import '../migration_routes.dart';

/// The tab «З BAS / 1С» of «Залишки», the last one: the
/// balances kept in BAS / 1С are not typed in the wizard.
const basBalanceTab = BalanceTab('bas', 'З BAS / 1С', order: 90);

/// «Перенести залишки з BAS / 1С після створення»: the wizard sets no period
/// lock on the date of the balances (a lock would stop the migration on that
/// date) and opens «Перенесення з BAS / 1С» after `org.create`.
const fromBasPath = 'balances.fromBas';

/// The balances come from BAS / 1С after the creation ([fromBasPath]).
bool balancesFromBas(SetupDraft d) => d.flag(fromBasPath);

/// The `migration` module's part of the wizard: the «З BAS / 1С» tab of
/// «Залишки»; with its flag set, the wizard holds back the period lock and
/// opens the migration on the date of the balances after «Створити».
final migrationSetupParts = <SetupPart>[
  SetupPart(
    SetupStep.balances,
    tabs: [
      SetupBalanceTab(
        basBalanceTab,
        shown: (_) => true,
        build: _basTab,
        header: _hint,
      ),
    ],
    summary: (d) => [
      if (balancesFromBas(d))
        (
          id: 'fromBas',
          label: 'Залишки з BAS / 1С',
          value:
              'після «Створити» відкриється майстер «Перенесення з BAS / 1С» з '
              'датою залишків ${Fmt.date(d.balancesDate)}',
        ),
    ],
    lockDeferred: (d) => balancesFromBas(d)
        ? 'після перенесення з BAS / 1С '
              '(${AppCommands.hint(AppCommands.palette)} «Дата заборони змін»)'
        : null,
    // The balances come from BAS / 1С, so the next thing to do is the migration
    // on the date of the balances.
    afterCreate: (d) => balancesFromBas(d)
        ? (
            message:
                'Підприємство «${d.str('requisites.shortName')}» створено. '
                'Додайте файли, збережені в BAS / 1С',
            location: MigrationRoutes.root,
          )
        : null,
  ),
];

/// The line under the title of «Залишки»: where the balances of BAS / 1С go.
Widget _hint(SetupPartContext ctx) => Text(
  balancesFromBas(ctx.draft)
      ? 'Залишки буде перенесено з BAS / 1С після створення '
            '(вкладка «З BAS / 1С»).'
      : 'Залишки є в BAS / 1С? Їх можна не вводити вручну — '
            'вкладка «З BAS / 1С».',
  key: const Key('setup-bas-hint'),
  style: TextStyle(color: Theme.of(ctx.context).colorScheme.primary),
);

/// «З BAS / 1С»: balances kept in BAS / 1С are not typed here. The wizard
/// creates the enterprise and opens «Перенесення з BAS / 1С» on the same date;
/// «Шаблон XLSX» and «Структура файлів» show what the files contain.
Widget _basTab(SetupPartContext ctx) {
  final d = ctx.draft;
  final context = ctx.context;
  final date = Fmt.date(d.balancesDate);
  final fromBas = balancesFromBas(d);
  return ListView(
    key: const Key('setup-bas'),
    padding: const EdgeInsets.only(top: 12),
    children: [
      Text(
        'Якщо облік вівся в BAS Бухгалтерія 2.x або 1С:Бухгалтерія 8.3, '
        'залишки не треба вводити вручну. Позначте «Перенести залишки з '
        'BAS / 1С після створення» і натисніть «Далі» → «Створити»: майстер '
        'створить підприємство, а потім відкриє майстер «Перенесення з BAS '
        '/ 1С» з датою залишків $date. Там додаються файли, збережені в '
        'BAS як XLSX або CSV: списки довідників (контрагенти, номенклатура, '
        'працівники, договори) і «Оборотно-сальдова відомість по рахунку» '
        'з деталізацією за субконто для кожного рахунку із сальдо, або одна '
        'таблиця залишків за шаблоном.',
      ),
      const SizedBox(height: 8),
      ctx.form([
        setupFlagField(
          fromBasPath,
          'Перенести залишки з BAS / 1С після створення',
          hint:
              'Після «Створити» відкриється «Головне → Перенесення з BAS / '
              '1С» з датою залишків $date.',
        ),
      ]),
      if (fromBas && d.flag('start.setLockDate'))
        ctx.note(
          'Дату заборони змін на $date майстер не встановить: вона '
          'заборонила б перенесення на цю дату. Встановіть її після '
          'перенесення'
          '${AppCommands.byInput(context, keys: ' (${AppCommands.hint(AppCommands.palette)} «Дата заборони змін»)', touch: '')}.',
        ),
      if (fromBas && hasBalanceRows(d))
        ctx.note(
          '⚠ На інших вкладках уже введено залишки: їх теж буде проведено '
          'документом «Введення залишків». Перевірте, щоб перенесення з BAS '
          'їх не задвоїло (воно попередить про наявний документ).',
        ),
      if (d.isFop)
        ctx.note(
          'ФОП: переносяться гроші, розрахунки з контрагентами й '
          'працівниками, запаси й податки (ЄП, ВЗ, ЄСВ за себе). Різницю '
          'залишків програма запише як власні кошти підприємця (Кт 401). '
          'Основні засоби й НМА переносяться зі списку ОЗ.'
          // Names the tabs for what the account balances do not hold (a single
          // tax payer's income of the year), because BAS does not bring it
          // over.
          '${[for (final t in ctx.balanceTabs)
            if (t.notInAccounts) ' ${t.label} введіть на вкладці «${t.label}» — у залишках BAS його немає.'].join()}',
        ),
      const SizedBox(height: 12),
      Wrap(
        spacing: DsSpace.md,
        runSpacing: DsSpace.sm,
        children: [
          keyedAction(
            OutlinedButton.icon(
              key: const Key('setup-bas-template'),
              onPressed: () => unawaited(_basTemplate(ctx)),
              icon: const Icon(Icons.download_outlined),
              label: const Text('Шаблон XLSX'),
            ),
          ),
          keyedAction(
            OutlinedButton.icon(
              key: const Key('setup-bas-structure'),
              onPressed: () =>
                  context.go(AppRoutes.help('migration', anchor: 'files')),
              icon: const Icon(Icons.help_outline),
              label: const Text('Структура файлів'),
            ),
          ),
        ],
      ),
      ctx.note(
        '«Шаблон XLSX» — аркуші з колонками, які програма розпізнає; '
        '«Структура файлів» — довідка: обов\'язкові колонки, формати дат і '
        'сум, приклад рядка і де взяти таблицю в BAS / 1С.',
      ),
    ],
  );
}

/// «Шаблон XLSX» of the migration (`migration.template.get`).
Future<void> _basTemplate(SetupPartContext ctx) async {
  final context = ctx.context;
  try {
    final t = await ctx.ref.read(migrationApiProvider).template();
    final saved = await saveBytesFile(
      t.fileName,
      t.bytes,
      mimeType:
          'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    );
    if (context.mounted) showInfoSnack(context, saved);
  } on Object catch (e) {
    if (context.mounted) showErrorSnack(context, e);
  }
}
