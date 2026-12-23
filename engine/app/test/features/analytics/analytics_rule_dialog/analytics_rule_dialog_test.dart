// Tests the rule of an analytics type from a date: the accounts of the
// program's ceiling are shown in the groups of their ceiling, with its norm as
// the hint; a balance account takes a type only as derived from the analytics
// of the account, and is read-only otherwise; the dialog opens with the values
// of the rule in force.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/analytics/analytics_api.dart';
import 'package:oblik/features/analytics/analytics_page/analytics_page.dart';
import 'package:oblik/features/analytics/analytics_rule_dialog/analytics_rule_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../analytics_fixtures.dart';
import '../analytics_page/analytics_page_harness.dart';
import 'analytics_rule_dialog_harness.dart';

CatalogItem _type(int i) => CatalogItem.fromJson(analyticTypes[i]);

AnalyticsRules _rules() => AnalyticsRules.fromJson({
  'date': '2026-03-20',
  'rules': sampleAnalyticsRules(),
  'ceiling': analyticsCeiling,
});

void main() {
  group('Правило виду з дати', () {
    test('the fields: the date, the switch, the default, the derivation, '
        'the accounts by the groups of the ceiling', () {
      final fields = analyticsRuleDialogFields(_type(1), _rules());
      expect(
        [for (final f in fields) f.name],
        [
          'validFrom',
          'enabled',
          'defaultValue',
          'derivedFromCostObject',
          'account:23',
          'account:703',
          'account:92',
          'account:361',
        ],
      );
      final byName = {for (final f in fields) f.name: f};
      expect(byName['account:23']!.label, '23 Виробництво');
      expect(byName['account:23']!.facet, 'Об\'єкт витрат і види аналітики');
      expect(byName['account:92']!.facet, 'Види аналітики без об\'єкта витрат');
      expect(byName['account:361']!.facet, 'Лише похідна аналітика');
      expect(byName['account:361']!.readOnly, isTrue);
      expect(byName['account:361']!.hint, contains('Закон № 996-XIV'));
      expect(byName['account:23']!.readOnly, isFalse);
      expect(
        [for (final v in byName['account:23']!.enumValues) v.label],
        ['Обов\'язковий', 'Дозволений', 'Заборонений'],
      );
      // The values of an own list are the objects of the type.
      expect(byName['defaultValue']!.refType, analyticObjectCatalog);
      expect(byName['defaultValue']!.subtype, directionType);
    });

    test('a type that may be a cost object is not derived from one', () {
      final names = [
        for (final f in analyticsRuleDialogFields(_type(0), _rules())) f.name,
      ];
      expect(names, isNot(contains('derivedFromCostObject')));
    });

    test('a type of a catalog chooses its default from the catalog', () {
      final f = analyticsRuleDialogFields(
        _type(2),
        _rules(),
      ).firstWhere((f) => f.name == 'defaultValue');
      expect(f.refType, 'division');
      expect(f.subtype, isNull);
    });

    test('the values it opens with are the rule in force', () {
      final initial = analyticsRuleDialogInitial(
        _type(1),
        _rules(),
        today: '2026-03-20',
      );
      expect(initial, {
        'validFrom': '2026-03-20',
        'enabled': true,
        'defaultValue': mobileDirection,
        'derivedFromCostObject': true,
        'account:23': null,
        'account:703': null,
        'account:92': 'ALLOWED',
        'account:361': null,
      });
    });

    test('the rule of the values: an empty account is dropped', () {
      final rule = analyticsRuleOf(_type(1), _rules().of(directionType), {
        'validFrom': '2026-04-01',
        'enabled': true,
        'defaultValue': null,
        'derivedFromCostObject': false,
        'account:23': 'REQUIRED',
        'account:92': null,
      });
      expect(rule.accounts, [(mask: '23', presence: Presence.required)]);
      expect(rule.defaultValue, isNull);
      expect(rule.derivedFromCostObject, isFalse);
    });

    test('«Вимкнути з дати»: the date only, the rule switched off', () {
      expect(
        [
          for (final f in analyticsRuleDialogFields(
            _type(1),
            _rules(),
            switchOff: true,
          ))
            f.name,
        ],
        ['validFrom'],
      );
      final rule = analyticsRuleOf(_type(1), _rules().of(directionType), const {
        'validFrom': '2026-04-01',
      }, switchOff: true);
      expect(rule.enabled, isFalse);
      expect(rule.accounts, isNotEmpty);
    });

    testWidgets('on the screen: the balance account read-only with its norm, '
        'the presence by the keyboard, Esc closes', (tester) async {
      final app = await pumpApp(
        tester,
        analyticsRpc(),
        location: '${AnalyticsPage.route}?tab=rules',
      );
      final page = app.harness(AnalyticsPageHarness.kind);
      await page.focusRow('Об\'єкт витрат');
      final dialog = await page.change();
      expect(dialog.account('23').text, 'Обов\'язковий');
      expect(dialog.account('361').isReadOnly, isTrue);
      expect(dialog.hasField('derivedFromCostObject'), isFalse);
      expect(dialog.defaultValue.label, 'Типове значення');
      await dialog.press(LogicalKeyboardKey.escape);
      expect(page.screen.has(AnalyticsRuleDialogHarness.kind), isFalse);
    });
  });
}
