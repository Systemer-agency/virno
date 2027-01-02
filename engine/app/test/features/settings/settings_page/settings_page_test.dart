import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/theme/theme_variant.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../users/users_page/users_page_harness.dart'
    show NetworkSettingsViewHarness;
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import '../../../support/test_theme.dart';
import 'accounting_policy_card/accounting_policy_card_harness.dart';
import 'period_policy_harness.dart';
import 'settings_page_harness.dart';

import '../settings_fixtures.dart';

void main() {
  testWidgets('1280×700: every tab of the strip is reached from the keyboard '
      'and shown whole; «Усі вкладки» while they do not fit (KB2)', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      settingsRpc(),
      location: '/settings',
      window: const Size(1280, 700),
    );
    final tabs = app.harness(SettingsPageHarness.kind).tabs;
    await tabs.select(tabs.labels.first);
    for (var i = 0; i < tabs.labels.length; i++) {
      if (i > 0) {
        await app.screen.keys.arrowRight();
        await tester.pumpAndSettle();
      }
      expect(tabs.selectedIndex, i);
      expect(tabs.isTabSeen(i), isTrue, reason: '«${tabs.labels[i]}»');
    }
    if (tabs.hasMore) {
      final menu = await tabs.openMore();
      expect(menu.labels, tabs.labels);
      expect(app.screen.arrowMenu.currentText, tabs.labels.last);
      await menu.keys.escape();
    }
  });

  group('База даних', () {
    testWidgets('the open base and the server address are on the page', (
      tester,
    ) async {
      final app = await pumpApp(tester, settingsRpc(), location: '/settings');
      final settings = app.harness(SettingsPageHarness.kind);
      expect(settings.baseCard.baseName, 'Відкрита база: «demo.db»');
      expect(settings, showsText('Відкрита база: «demo.db»'));
      expect(settings, showsText('Сервер обліку'));
      expect(settings.serverUrl, isShown);
    });
  });

  group('Інтерфейс', () {
    testWidgets('a card for every theme, the stored one is chosen and '
        'the theme is kept on this computer', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=interface',
      );
      final view = app.harness(InterfaceSettingsViewHarness.kind);
      // Every theme of the registry: the stored one (that of the suite,
      // OBLIK_TEST_THEME; «virno» by default) is chosen and described under
      // the cards.
      final chosen = testThemeVariant.spec;
      expect(view.theme.selectedLabel, chosen.label);
      expect(view.theme.labels, [for (final t in DsThemes.all) t.label]);
      expect(view.themeDescription, startsWith(chosen.description));
      expect(view.themeDescription, endsWith('на цьому комп\'ютері.'));
      expect(view.accent, chosen.scheme.primary);
      expect(view.navBackground, chosen.colors.navBackground);
      // Not a database preference: the login screen needs it before a database
      // is open.
      expect(rpc.count('ui.prefs.set'), 0);
    });

    for (final variant in AppThemeVariant.values.skip(1)) {
      final spec = variant.spec;
      testWidgets('choosing «${spec.label}» redraws the application at once '
          'and keeps it on this computer', (tester) async {
        final rpc = settingsRpc();
        final app = await pumpApp(
          tester,
          rpc,
          location: '/settings?tab=interface',
          store: {'session.period': '2026-03', 'ui.theme': 'virno'},
        );
        final view = app.harness(InterfaceSettingsViewHarness.kind);
        await view.theme.select(spec.label);
        expect(view.theme.selectedLabel, spec.label);
        expect(view.themeDescription, startsWith(spec.description));
        // The accent and the menu of the theme.
        expect(view.accent, spec.scheme.primary);
        expect(view.navBackground, spec.colors.navBackground);
        expect(app.store.getString('ui.theme'), variant.name);
        expect(rpc.count('ui.prefs.set'), 0);
        // And back again: nothing of the theme remains.
        await view.theme.select(DsThemes.virno.label);
        expect(view.accent, DsThemes.virno.scheme.primary);
        expect(view.navBackground, DsThemes.virno.colors.navBackground);
        expect(app.store.getString('ui.theme'), 'virno');
      });
    }

    for (final gone in ['classic', 'modern', 'cozy']) {
      testWidgets('a stored «$gone» of an older client opens in the default '
          '«virno»', (tester) async {
        // «Класична» no longer exists: without a migration, an unknown stored
        // value reads as the default.
        final app = await pumpApp(
          tester,
          settingsRpc(),
          location: '/settings?tab=interface',
          store: {'session.period': '2026-03', 'ui.theme': gone},
        );
        final view = app.harness(InterfaceSettingsViewHarness.kind);
        expect(view.theme.selectedLabel, DsThemes.virno.label);
        expect(view.accent, DsThemes.virno.scheme.primary);
        expect(view.navBackground, DsThemes.virno.colors.navBackground);
      });
    }

    testWidgets('«Щільність таблиць» is «Звичайна» until chosen; «Щільна» '
        'redraws the rows at once and is kept on this computer', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: '/settings?tab=interface',
      );
      final view = app.harness(InterfaceSettingsViewHarness.kind);
      expect(view.density.selectedLabel, 'Звичайна');
      expect(view.gridSize.row, DsSize.gridRow);
      expect(view.gridSize.header, DsSize.gridHeader);
      await view.density.select('Щільна');
      expect(view.density.selectedLabel, 'Щільна');
      expect(view.gridSize.row, DsSize.gridRowDense);
      expect(view.gridSize.header, DsSize.gridHeaderDense);
      expect(app.store.getString('ui.density'), 'dense');
    });

    testWidgets('a stored density opens the application with it; an unknown '
        'one is «Звичайна»', (tester) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: '/settings?tab=interface',
        store: {'session.period': '2026-03', 'ui.density': 'dense'},
      );
      final view = app.harness(InterfaceSettingsViewHarness.kind);
      expect(view.density.selectedLabel, 'Щільна');
      expect(view.gridSize.row, DsSize.gridRowDense);
    });

    testWidgets('showing all sections greys out the unused ones', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=interface',
      );
      // ФОП Петренко: no VAT, no stock, no fixed assets.
      await app.shell.organization.tap();
      await MenuHarness(tester).entry('ФОП Петренко').tap();
      expect(app.shell.section('vat'), isNotShown);
      await app
          .harness(InterfaceSettingsViewHarness.kind)
          .pref('show-all-sections')
          .tap();
      expect(app.shell.section('vat'), isShown);
      expect(app.shell.section('assets'), isShown);
      expect(app.store.getString('ui.showAllSections'), 'true');
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {'showAllSections': true},
      });
    });

    testWidgets('«Після проведення лишатися в документі» is off by default '
        'and is kept in the base and in the browser', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=interface',
      );
      final view = app.harness(InterfaceSettingsViewHarness.kind);
      final pref = view.pref('stay-after-post');
      expect(pref, showsText('Після проведення лишатися в документі'));
      expect(pref, showsTextContaining('Ctrl+Enter проводить документ'));
      // The other variant is in the menu of the single main button.
      expect(pref, showsTextContaining('тоді — у меню її стрілки'));
      expect(app.store.getString('ui.stayAfterPost'), isNull);
      await pref.tap();
      expect(app.store.getString('ui.stayAfterPost'), 'true');
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {'stayAfterPost': true},
      });
    });
  });

  group('Дата заборони змін', () {
    testWidgets('without the right «Встановити» and «Зняти заборону» are '
        'disabled with the reason of the server', (tester) async {
      final noSetup = refusalOf('Налаштування обліку', 'ділянки «Облік»');
      final rpc = settingsRpc();
      refuseMethods(rpc, {'period.lock.set': noSetup});
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final lock = app.harness(PeriodLockCardHarness.kind);
      expect(lock.current, 'Зараз: заборонено зміни по 28.02.2026');
      await lock.dateField('2026-02-28').enterText('31.03.2026');
      expect(lock.applyButton.isEnabled, isFalse);
      expect(lock.applyButton.tooltip, contains(noSetup));
      expect(lock.clearButton.isEnabled, isFalse);
      expect(lock.clearButton.tooltip, contains(noSetup));
      expect(rpc.count('period.lock.set'), 0);
    });

    testWidgets('moving the lock forward applies at once', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final lock = app.harness(PeriodLockCardHarness.kind);
      expect(rpc.lastParams('period.lock.get'), {'org': orgId});
      expect(lock.current, 'Зараз: заборонено зміни по 28.02.2026');
      expect(app.screen, showsText('Зараз: заборонено зміни по 28.02.2026'));
      expect(lock.applyButton.isEnabled, isFalse);

      await lock.dateField('2026-02-28').enterText('31.03.2026');
      await lock.applyButton.tap();
      expect(rpc.lastParams('period.lock.set'), {
        'org': orgId,
        'date': '2026-03-31',
      });
      expect(app.screen, showsText('Дата заборони змін: 31.03.2026'));
      expect(app.screen, showsText('Зараз: заборонено зміни по 31.03.2026'));
    });

    testWidgets('moving back or clearing asks for confirmation', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final lock = app.harness(PeriodLockCardHarness.kind);
      await lock.dateField('2026-02-28').enterText('31.01.2026');
      await lock.applyButton.tap();
      var confirm = lock.confirmDialog;
      expect(confirm.title, 'Перенести дату заборони назад?');
      expect(app.screen, showsText('Перенести дату заборони назад?'));
      expect(
        app.screen,
        showsTextContaining('Документи з 01.02.2026 по 28.02.2026'),
      );
      // The new lock date itself stays locked.
      expect(
        app.screen,
        showsTextContaining(
          'по 31.01.2026 включно зміни лишаться забороненими',
        ),
      );
      await confirm.cancel();
      expect(rpc.count('period.lock.set'), 0);

      await lock.clearButton.tap();
      confirm = lock.confirmDialog;
      expect(confirm.title, 'Зняти заборону?');
      expect(app.screen, showsText('Зняти заборону?'));
      await confirm.confirmButton.tap();
      expect(rpc.lastParams('period.lock.set'), {'org': orgId, 'date': null});
      expect(app.screen, showsText('Заборону змін знято'));
      expect(app.screen, showsText('Зараз: заборони немає'));
      expect(lock.clearButton.isEnabled, isFalse);
    });
  });

  group('Облікова політика', () {
    testWidgets('loads on the period end and saves changes keeping unknown '
        'keys', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      expect(rpc.lastParams('policy.get'), {
        'org': orgId,
        'date': '2026-03-31',
      });
      expect(app.screen, showsText('Облікова політика на 31.03.2026'));
      expect(policy, showsText('Чинна редакція з 01.01.2026'));
      expect(policy.saveButton.isEnabled, isFalse);

      final inventory = policy.field('inventoryMethod');
      expect(inventory.text, 'ФІФО');
      await inventory.choose('Середньозважена собівартість');
      final close79 = policy.field('close79Monthly');
      expect(close79.checkbox.label, 'Закривати рахунок 79 щомісяця');
      await close79.toggle();
      await policy.saveButton.tap();

      // The change of March is a new edition from the first day of the working
      // period, not the edition of January rewritten.
      expect(rpc.lastParams('policy.set'), {
        'org': orgId,
        'validFrom': '2026-03-01',
        'policy': {
          'inventoryMethod': 'AVERAGE',
          'allowNegativeStock': false,
          'close79Monthly': true,
          'assets': {'assetThreshold': '20000.00', 'mnmaMethod': '100'},
          'closing': {'profitTaxPeriod': 'YEAR', 'applyTaxDifferences': false},
          'vatCashMethod': false,
        },
      });
      expect(app.screen, showsText('Облікову політику збережено з 01.03.2026'));
    });

    // Enter on a policy clause in an explanation card opens the policy with the
    // keyboard on that option, not at the top of the page.
    testWidgets('the address of an option opens the policy with the focus '
        'on it', (tester) async {
      final app = await pumpApp(
        tester,
        settingsRpc(),
        location: AppRoutes.accountingPolicyOption('payroll.nightPercent'),
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      final option = policy.option('payroll', 'nightPercent');
      expect(option, isShown);
      expect(option.hasFocus, isTrue);
      expect(app.screen.focusedFieldName, 'nightPercent');
    });

    testWidgets('«Діє з» skips the locked days of the working period', (
      tester,
    ) async {
      final rpc = settingsRpc(lockDate: '2026-03-15');
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      await policy.field('close79Monthly').toggle();
      await policy.saveButton.tap();
      expect(rpc.lastParams('policy.set')['validFrom'], '2026-03-16');
    });

    testWidgets('another working period drops the edits: they belong to '
        'the edition of their period', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      await policy.field('close79Monthly').toggle();
      expect(policy.saveButton.isEnabled, isTrue);
      // With the focus in a field, the field is committed again when the click
      // takes the focus away, which must not mark the new period as changed.
      await policy.field('orderNumber').focus();
      final picker = await app.shell.openPeriod();
      await picker.choose(4);
      expect(app.screen, showsText('Облікова політика на 30.04.2026'));
      expect(rpc.lastParams('policy.get')['date'], '2026-04-30');
      expect(policy.saveButton.isEnabled, isFalse);
      expect(policy.field('close79Monthly').isChecked, isFalse);
      expect(policy.printButton.isEnabled, isTrue);
    });

    testWidgets('server validation errors stay on the form', (tester) async {
      final rpc = settingsRpc()
        ..onError(
          'policy.set',
          const RpcException(
            code: RpcErrorCode.validation,
            message: 'Помилка перевірки даних',
            data: {
              'kind': 'VALIDATION',
              'messages': [
                {
                  'field': 'policy.assets.assetThreshold',
                  'message': "Поріг суттєвості для ОЗ не може бути від'ємним",
                },
              ],
            },
          ),
        );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      final close79 = policy.field('close79Monthly');
      expect(close79.checkbox.label, 'Закривати рахунок 79 щомісяця');
      await close79.toggle();
      await policy.saveButton.tap();
      expect(
        policy,
        showsText("• Поріг суттєвості для ОЗ не може бути від'ємним"),
      );
      expect(policy.saveButton.isEnabled, isTrue);
    });

    for (final (what, start) in [
      ('a list option', 'inventoryMethod'),
      ('a text field', 'assetThreshold'),
    ]) {
      testWidgets('a refusal of the closed period (1002) keeps the focus in '
          '$what Ctrl+S was pressed in («Що лишилося»)', (tester) async {
        final rpc = settingsRpc()
          ..onError(
            'policy.set',
            const RpcException(
              code: RpcErrorCode.periodLocked,
              message:
                  'Період закрито: дата заборони змін 31.10.2026. Документи '
                  'з датою 01.01.2026 змінювати не можна',
            ),
          );
        final app = await pumpApp(
          tester,
          rpc,
          location: '/settings?tab=accounting',
        );
        final policy = app.harness(AccountingPolicyCardHarness.kind);
        final field = policy.field(start);
        if (start == 'inventoryMethod') {
          await field.choose('Середньозважена собівартість');
        } else {
          await field.focus();
          await field.enterText('25000');
        }
        expect(app.screen.focusedFieldName, start);
        await app.screen.keys.ctrl(LogicalKeyboardKey.keyS);
        expect(rpc.paramsOf('policy.set'), hasLength(1));
        expect(
          policy,
          showsText(
            'Період закрито: дата заборони змін 31.10.2026. Документи з '
            'датою 01.01.2026 змінювати не можна',
          ),
        );
        expect(app.screen.focusedFieldName, start);
      });
    }
  });

  group('Мережевий доступ', () {
    testWidgets('hours out of range stay under the field; Ctrl+S saves the '
        'fields', (tester) async {
      final rpc = settingsRpc()
        ..onValue('server.network.get', {
          'enabled': false,
          'active': false,
          'hostnames': <String>[],
          'idleHours': 12,
          'restartRequired': false,
          'usersWithoutPassword': 0,
        })
        ..on('server.network.set', (_) => {'restartRequired': false});
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      expect(network.saveButton.label, 'Зберегти');
      expect(network.saveButton.tooltip, contains('(Ctrl+S)'));
      final idle = network.field('idleHours');
      await idle.enterText('200');
      await network.keys.save();
      expect(idle.errorText, 'Від 1 до 168 годин');
      expect(rpc.count('server.network.set'), 0);

      await network.field('hostnames').enterText('buh-pc, buh-pc.local');
      await idle.enterText('8');
      await network.keys.save();
      expect(rpc.lastParams('server.network.set'), {
        'enabled': false,
        'hostnames': ['buh-pc', 'buh-pc.local'],
        'idleHours': 8,
      });
      expect(
        app.screen,
        showsText('Налаштування мережевого доступу збережено'),
      );
    });
  });

  group('Мережевий доступ, заданий оточенням', () {
    testWidgets('a setting of the environment is read-only with its '
        'variable; the others still save', (tester) async {
      final rpc = settingsRpc()
        ..onValue('server.network.get', {
          'enabled': true,
          'active': true,
          'hostnames': <String>[],
          'idleHours': 48,
          'restartRequired': false,
          'usersWithoutPassword': 0,
          'fixedByEnvironment': [
            {'field': 'enabled', 'variable': 'OBLIK_NETWORK'},
            {'field': 'idleHours', 'variable': 'OBLIK_SESSION_IDLE_HOURS'},
          ],
        })
        ..on('server.network.set', (_) => {'restartRequired': false});
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      expect(
        network.environment,
        showsText(
          'Задано змінними оточення, з якими запущено програму: мережевий '
          'доступ — OBLIK_NETWORK; завершення неактивного сеансу — '
          'OBLIK_SESSION_IDLE_HOURS. Тут їх не змінити: змініть змінні там, '
          'де запускають програму, і перезапустіть її.',
        ),
      );
      expect(network.enabled.isChecked, isTrue);
      expect(network.enabled.isEnabled, isFalse);
      final idle = network.field('idleHours');
      expect(idle.isReadOnly, isTrue);
      expect(idle.hintText, 'Задано змінною оточення OBLIK_SESSION_IDLE_HOURS');
      final hostnames = network.field('hostnames');
      expect(hostnames.isReadOnly, isFalse);

      await hostnames.enterText('buh-pc');
      await network.keys.save();
      expect(rpc.lastParams('server.network.set'), {
        'enabled': true,
        'hostnames': ['buh-pc'],
        'idleHours': 48,
      });
    });

    testWidgets('nothing given by the environment: no notice, all '
        'editable', (tester) async {
      final rpc = settingsRpc()
        ..onValue('server.network.get', {
          'enabled': false,
          'active': false,
          'hostnames': <String>[],
          'idleHours': 12,
          'restartRequired': false,
          'usersWithoutPassword': 0,
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      expect(network.environment.exists, isFalse);
      expect(network.enabled.isEnabled, isTrue);
      expect(network.field('idleHours').isReadOnly, isFalse);
    });
  });

  group('Облікова політика з клавіатури', () {
    testWidgets('Ctrl+S saves a changed policy', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings?tab=accounting',
      );
      final policy = app.harness(AccountingPolicyCardHarness.kind);
      expect(policy.saveButton.label, 'Записати політику');
      final close79 = policy.field('close79Monthly');
      await close79.toggle();
      // The key is in the tooltip of the button once there is a change.
      expect(policy.saveButton.tooltip, contains('(Ctrl+S)'));
      // Ctrl+S from a field of the card
      await close79.focus();
      await policy.keys.save();
      expect(rpc.count('policy.set'), 1);
      expect(app.screen, showsText('Облікову політику збережено з 01.03.2026'));
    });
  });
}
