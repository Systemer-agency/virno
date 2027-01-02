// Checks the card of a norm (`NormCardPage`), a page of the shell with «←» back
// to the list: «На дату» with the server's line «звідки значення»; the history
// of both layers with the state on that date, and the intervals of a version
// that a temporary one interrupts; the actions the server allows on a row
// («Вилучити свою» (Del) on a version of the accountant, «Прийняти вбудовану»
// on the built-in one it overrides) with the trial write and the question; the
// rows of a list and the comparison of redactions; «Журнал».
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/test_app.dart';
import '../../../settings_fixtures.dart';
import '../norms_view_harness.dart';
import 'norm_card_page_harness.dart';

/// «Норми законодавства» with the card of the norm [label] open; [codes] turns
/// on «Показувати технічні коди».
Future<(TestApp, NormCardPageHarness)> _card(
  WidgetTester tester,
  String label, {
  bool codes = false,
}) async {
  final app = await pumpApp(
    tester,
    settingsRpc(),
    location: AppRoutes.norms,
    store: {'session.period': '2026-03', if (codes) 'ui.showTechCodes': 'true'},
  );
  final card = await app.harness(NormsViewHarness.kind).openCard(label);
  return (app, card);
}

const _wage = 'Мінімальна заробітна плата (місячна)';
const _base = 'Максимальна база ЄСВ, кількість мінімальних зарплат';

void main() {
  group('the card of a norm', () {
    testWidgets('what the norm is, who reads it and where its value on the '
        'date comes from', (tester) async {
      final (app, card) = await _card(tester, _wage);
      // The service code only with «Показувати технічні коди».
      expect(card.facts, isNot(contains('min_wage')));
      expect(card.facts, startsWith('Ділянка: Зарплата і кадри'));
      expect(card.facts, contains('Ділянка: Зарплата і кадри'));
      expect(card.facts, contains('Одиниця: грн'));
      expect(card.facts, contains('Читають розрахунки: ЄСВ'));
      expect(card.onDate.text, '20.03.2026');
      expect(
        card.source,
        '9 000,00 — ваша версія з 01.01.2026, Наказ про облікову політику; '
        'вбудована — 8 647,00',
      );
      expect(app.screen, showsTextContaining('вбудована — 8 647,00'));
    });

    testWidgets('the service code with «Показувати технічні коди»', (
      tester,
    ) async {
      final (_, card) = await _card(tester, _wage, codes: true);
      expect(
        card.facts,
        startsWith('Код: min_wage · Ділянка: Зарплата і кадри'),
      );
    });

    testWidgets('the history: both layers, the state, the basis; the version '
        'in force in bold; newest first', (tester) async {
      final (app, card) = await _card(tester, _wage);
      expect(card.table.columns, [
        'Діє з',
        'Діє по',
        'Значення',
        'Шар',
        'Стан',
        'Підстава',
        'Акт',
        'Стаття',
        'Редакція',
      ]);
      expect(card.table.columnTexts('Діє з'), [
        '01.01.2027',
        '01.01.2026',
        '01.01.2026',
        '01.01.2025',
      ]);
      expect(card.table.columnTexts('Шар'), [
        'Вбудована',
        'Ваша',
        'Вбудована',
        'Вбудована',
      ]);
      expect(card.stateBadge('01.01.2026', layer: 'Ваша').label, 'Діє зараз');
      expect(
        card.state('01.01.2026', layer: 'Вбудована').text,
        'Перекрита вашою',
      );
      expect(card.state('01.01.2025').text, 'Діяло до 31.12.2025');
      final draft = card.stateBadge('01.01.2027');
      expect(draft.label, 'Діятиме з 01.01.2027');
      expect(draft.tone, StatusTone.pending);
      expect(
        card
            .version('01.01.2027')
            .cell('Підстава')
            .first(StatusBadgeHarness.kind)
            .label,
        'Проєкт акта',
      );
      expect(app.screen, showsText('Перекрита вашою'));
    });

    testWidgets('a version interrupted by a temporary one: «діє по» the end of '
        'its first interval and when it is in force again, «Діятиме знову»', (
      tester,
    ) async {
      final (app, card) = await _card(tester, _base);
      final resumes = card.version('01.01.2018');
      expect(resumes.cell('Діє по').text, '31.12.2024; знову з 01.01.2027');
      expect(
        resumes.cell('Діє по').tooltip,
        'Діє з 01.01.2018 по 31.12.2024, з 01.01.2027: між ними — інша версія',
      );
      expect(card.stateBadge('01.01.2018').label, 'Діятиме знову з 01.01.2027');
      expect(card.version('01.01.2025').cell('Діє по').text, '31.12.2026');
      expect(app.screen, showsText('31.12.2024; знову з 01.01.2027'));
    });

    testWidgets('«На дату» asks the history and the source of that date', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_base);
      await card.onDate.commitText('01.01.2027');
      expect(rpc.lastParams('norms.versions.list'), {
        'code': 'esv_max_base_mult',
        'asOf': '2027-01-01',
      });
      expect(rpc.lastParams('norms.effective.get'), {
        'code': 'esv_max_base_mult',
        'date': '2027-01-01',
      });
      expect(app.screen, showsTextContaining('20 — вбудована версія'));
    });

    testWidgets('the actions follow the row: «Вилучити свою» on a version of '
        'the accountant, «Прийняти вбудовану» on the built-in one it '
        'overrides, none on the others', (tester) async {
      final (app, card) = await _card(tester, _wage);
      await card.version('01.01.2026', layer: 'Ваша').select();
      expect(card.actions.labels, [
        'Нова версія',
        'Нова версія на основі обраної',
        'Інші дії',
      ]);
      expect(card.actions.action('create').tooltip, contains('(Ins)'));
      expect(card.actions.action('open').tooltip, contains('(F2)'));
      final menu = await card.moreActions.open();
      expect(menu.labelOf('withdraw'), 'Вилучити свою (Del)');
      await card.keys.escape();
      await card.version('01.01.2026', layer: 'Вбудована').select();
      expect(card.actions.labels, [
        'Нова версія',
        'Нова версія на основі обраної',
        'Прийняти вбудовану',
      ]);
      await card.version('01.01.2025').select();
      expect(card.actions.labels, [
        'Нова версія',
        'Нова версія на основі обраної',
      ]);
      expect(app.screen, hidesText('Вилучити свою'));
    });

    testWidgets('without the right the actions stay with the reason of the '
        'server', (tester) async {
      JsonMap denied(JsonMap v) => {
        ...v,
        if (v['availableActions'] case final List<Object?> a)
          'availableActions': [
            for (final x in a)
              {...(x! as JsonMap), 'enabled': false, 'reason': noSetupReason},
          ],
      };
      final rpc = settingsRpc()
        ..on(
          'norms.list',
          (p) => normsList(p['date']! as String, reason: noSetupReason),
        )
        ..on(
          'norms.versions.list',
          (p) => [for (final v in normVersions[p['code']]!) denied(v)],
        );
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      await card.version('01.01.2026', layer: 'Ваша').select();
      final menu = await card.moreActions.open();
      expect(menu.canRun('withdraw'), isFalse);
      expect(menu.reasonOf('withdraw'), noSetupReason);
      await card.keys.escape();
      expect(card.actions.canRun('create'), isFalse);
      await card.keys.deleteRow();
      expect(app.screen, showsText(noSetupReason));
      expect(rpc.count('norms.versions.withdraw'), 0);
    });

    testWidgets('Del withdraws the version of the accountant: the trial, the '
        'question with the closed months, the write with the confirmation', (
      tester,
    ) async {
      final rpc = settingsRpc()
        ..on(
          'norms.versions.withdraw',
          (p) => normWrite(p, months: marchClosed),
        );
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      final ask = await card.withdraw('01.01.2026');
      expect(rpc.lastParams('norms.versions.withdraw'), {
        'code': 'min_wage',
        'validFrom': '2026-01-01',
        'status': 'ENACTED',
        'trial': true,
      });
      expect(ask.title, 'Вилучити свою версію?');
      expect(ask.what, startsWith('«$_wage» з 01.01.2026: 9 000,00.'));
      expect(
        ask.warning.messages.single,
        'Після збереження «потребує перезакриття»: ТОВ «Ромашка» — березень '
        '2026',
      );
      // A dangerous change: «Скасувати» has the focus, Enter refuses.
      expect(ask.cancelHasFocus, isTrue);
      await ask.keys.enter();
      expect(ask, isNotShown);
      expect(rpc.count('norms.versions.withdraw'), 1);

      final again = await card.withdraw('01.01.2026');
      await again.ok();
      expect(rpc.lastParams('norms.versions.withdraw'), {
        'code': 'min_wage',
        'validFrom': '2026-01-01',
        'status': 'ENACTED',
        'confirmClosedMonths': true,
      });
      expect(
        app.screen,
        showsText(
          'Вашу версію з 01.01.2026 вилучено. Закриті місяці потребують '
          'перезакриття.',
        ),
      );
    });

    testWidgets('a withdrawal that touches no closed month still asks', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      final ask = await card.withdraw('01.01.2026');
      expect(ask.has(NoticeBannerHarness.kind), isFalse);
      await ask.ok();
      expect(rpc.lastParams('norms.versions.withdraw')['trial'], isNull);
      expect(
        rpc.lastParams('norms.versions.withdraw')['confirmClosedMonths'],
        isNull,
      );
      expect(app.screen, showsText('Вашу версію з 01.01.2026 вилучено.'));
    });

    testWidgets('without the right to change closed months the question '
        'keeps the write disabled with the reason of the server', (
      tester,
    ) async {
      const reason =
          'Немає права «Версія норми в закритому періоді». Версія зачіпає '
          'закриті місяці. Ваші ролі: Бухгалтер.';
      final rpc = settingsRpc()
        ..on(
          'norms.versions.acceptBuiltin',
          (p) => normWrite(
            p,
            months: marchClosed,
            mayTouchClosed: false,
            reason: reason,
          ),
        );
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      final ask = await card.acceptBuiltin('01.01.2026');
      expect(ask.title, 'Прийняти вбудовану версію?');
      expect(ask.okButton.isEnabled, isFalse);
      expect(ask.refusal.message, reason);
      expect(app.screen, showsText(reason));
      await ask.keys.escape();
      expect(rpc.count('norms.versions.acceptBuiltin'), 1);
    });

    testWidgets('«Прийняти вбудовану» without closed months: the question, '
        'then the write', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      final ask = await card.acceptBuiltin('01.01.2026');
      expect(
        ask.what,
        'З 01.01.2026 діятиме вбудована версія «$_wage» (8 647,00); ваша '
        'версія цієї дати лишиться в історії з позначкою «Вилучена».',
      );
      await ask.keys.enter();
      expect(rpc.lastParams('norms.versions.acceptBuiltin'), {
        'code': 'min_wage',
        'validFrom': '2026-01-01',
      });
      expect(app.screen, showsText('Прийнято вбудовану версію з 01.01.2026.'));
    });

    testWidgets('a list: the rows of the redaction in force and the '
        'comparison with the previous one', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app
          .harness(NormsViewHarness.kind)
          .openCard('Ставки ПДВ, що діють');
      expect(
        card.rowsTitle,
        'Рядки редакції з 01.03.2021, що діє на 20.03.2026',
      );
      expect(card.rows.columns, ['Код графи', 'Відсоток', 'Основна']);
      expect(card.rows.columnTexts('Код графи'), ['20', '7', '14']);
      expect(card.rows.columnTexts('Основна'), ['так', 'ні', 'ні']);
      final compare = await card.compare('01.03.2021');
      expect(rpc.lastParams('norms.versions.diff'), {
        'code': 'vat_rates',
        'validFrom': '2021-03-01',
        'origin': 'BUILTIN',
      });
      expect(
        compare.summary,
        'Редакція з 01.03.2021 (вбудована) проти редакції з 01.04.2014 '
        '(вбудована): додано 1, прибрано 0, змінено 1, без змін 1.',
      );
      expect(compare.table.columnTexts('Зміна'), ['Додано', 'Змінено']);
      expect(compare.table.columnTexts('Основна'), ['ні', 'ні → так']);
      expect(app.screen, showsText('ні → так'));
    });

    testWidgets('«Журнал»: who changed the versions and when', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: AppRoutes.norms);
      final card = await app.harness(NormsViewHarness.kind).openCard(_wage);
      final journal = await card.openJournal();
      expect(rpc.lastParams('audit.entry.list'), {
        'entity': 'NORM',
        'entityId': 'min_wage',
      });
      expect(journal.columnTexts('Хто'), ['Олена Бухгалтер']);
      expect(journal.columnTexts('Версія з'), ['01.01.2026']);
      expect(journal.columnTexts('Значення'), ['9000.00']);
      expect(app.screen, showsText('Записано версію норми законодавства'));
    });
  });

  group('the card is a page of the shell', () {
    testWidgets('over the list: the side menu stays, no dialog; Esc goes back '
        'to the list on the same row', (tester) async {
      final (app, card) = await _card(tester, _base);
      expect(
        app.location,
        AppRoutes.norm('esv_max_base_mult', date: '2026-03-20'),
      );
      expect(app.shell.sideMenuBesidePage, isTrue);
      // The «Норми законодавства» page keeps its section.
      expect(app.shell.sideNavigation.selected, 'admin');
      expect(app.screen.has(AppDialogHarness.kind), isFalse);
      expect(card.backButton, isShown);
      await card.keys.escape();
      expect(app.screen.has(NormCardPageHarness.kind), isFalse);
      expect(app.location, AppRoutes.norms);
      final view = app.harness(NormsViewHarness.kind);
      expect(view.table.rowCount, 4);
      expect(
        view.table.row(view.table.selectedPosition).cellTexts,
        contains(_base),
      );
      expect(view.table.selectedPosition, isNot(0));
      expect(app.screen, showsText(_base));
    });

    testWidgets('«←» goes back to the list on the same row', (tester) async {
      final (app, card) = await _card(tester, _base);
      await card.backButton.tap();
      expect(app.screen.has(NormCardPageHarness.kind), isFalse);
      final view = app.harness(NormsViewHarness.kind);
      expect(
        view.table.row(view.table.selectedPosition).cellTexts,
        contains(_base),
      );
      expect(view.table.selectedPosition, isNot(0));
      expect(app.screen, showsText('Норми законодавства'));
    });

    testWidgets('the address of a norm (the card of an explanation) opens its '
        'page on the date of the calculation; «←» goes to the list', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.norm('min_wage', date: '2025-06-30'),
      );
      final card = app.screen.first(NormCardPageHarness.kind);
      expect(card.title, 'Мінімальна заробітна плата (місячна)');
      expect(card.onDate.text, '30.06.2025');
      expect(rpc.lastParams('norms.list'), {'date': '2025-06-30'});
      expect(rpc.lastParams('norms.effective.get'), {
        'code': 'min_wage',
        'date': '2025-06-30',
      });
      expect(app.shell.sideNavigation.selected, 'admin');
      await card.backButton.tap();
      expect(app.location, AppRoutes.norms);
      expect(app.harness(NormsViewHarness.kind).table.rowCount, 4);
      expect(app.screen, showsText('Ставки ПДВ, що діють'));
    });

    testWidgets('the former address `&norm=` leads to the page of the card', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: '/settings?tab=norms&norm=min_wage&date=2025-06-30',
      );
      expect(app.location, AppRoutes.norm('min_wage', date: '2025-06-30'));
      final card = app.screen.first(NormCardPageHarness.kind);
      expect(card.onDate.text, '30.06.2025');
      expect(app.screen, showsText('Мінімальна заробітна плата (місячна)'));
    });

    testWidgets('a code the server does not know: the page says so, «←» goes '
        'to the list', (tester) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: AppRoutes.norm('no_such_norm'),
      );
      final card = app.screen.first(NormCardPageHarness.kind);
      expect(card.isMissing, isTrue);
      expect(card.title, 'Норма законодавства');
      expect(app.screen, showsText('Такої норми в програмі немає'));
      await card.keys.escape();
      expect(app.location, AppRoutes.norms);
    });
  });
}
