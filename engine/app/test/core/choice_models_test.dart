import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';

import '../support/choice_fixtures.dart';

void main() {
  group('FieldMeta: choice parameters (UX2 §6.2)', () {
    test(
      'parses choice, autoFill and fillFrom of purchase_receipt.contract',
      () {
        final f = FieldMeta.fromJson(purchaseContractField);
        expect(f.autoFill, isTrue);
        expect(f.choice, hasLength(3));
        final org = f.choice[0];
        expect(org.param, r'$org');
        expect(org.source, ChoiceSourceKind.context);
        expect(org.context, 'ORG');
        expect(org.implicit, isTrue);
        expect(org.strict, isTrue);
        final cp = f.choice[1];
        expect(cp.source, ChoiceSourceKind.field);
        expect(cp.field, 'counterparty');
        expect(cp.sourceFields, ['counterparty']);
        final kind = f.choice[2];
        expect(kind.source, ChoiceSourceKind.value);
        expect(kind.value, ['PURCHASE', 'OTHER']);
        expect(kind.message, startsWith('Договір має бути з постачальником'));
        expect(f.hasSoftChoice, isFalse);

        final receipt = DocumentTypeMeta.fromJson(purchaseReceiptMeta);
        final counterparty = receipt.fields.first;
        expect(counterparty.fillFrom.single.field, 'contract');
        expect(counterparty.fillFrom.single.attr, 'counterparty');
      },
    );

    test('a field of an older server has no choice data', () {
      final f = FieldMeta.fromJson({
        'name': 'contract',
        'label': 'Договір',
        'kind': 'REF',
        'refType': 'contract',
      });
      expect(f.choice, isEmpty);
      expect(f.fillFrom, isEmpty);
      expect(f.autoFill, isFalse);
      expect(f.visibleWhen, isNull);
      expect(f.hidden, isFalse);
      expect(f.skipOnTab, isFalse);
      expect(f.dimOf, isNull);
      expect(f.enumSource, isNull);
      expect(f.isVisibleIn(const {}), isTrue);
      expect(f.toJson().containsKey('choice'), isFalse);
    });

    test('attr, map, soft, not and when sources', () {
      final f = FieldMeta.fromJson({
        'name': 'contract',
        'label': 'Договір',
        'kind': 'REF',
        'refType': 'contract',
        'choice': [
          {'param': 'currency', 'field': 'bankAccount', 'attr': 'currency'},
          {
            'param': 'kind',
            'field': 'operation',
            'map': {
              'CUSTOMER_PAYMENT': ['SALE', 'OTHER'],
            },
          },
          {
            'param': r'$id',
            'field': 'warehouseFrom',
            'not': true,
            'strict': false,
            'when': {
              'field': 'operation',
              'in': ['SUPPLIER_PAYMENT'],
            },
          },
        ],
      });
      expect(f.choice[0].source, ChoiceSourceKind.attr);
      expect(f.choice[0].attr, 'currency');
      expect(f.choice[1].source, ChoiceSourceKind.map);
      expect(f.choice[1].map['CUSTOMER_PAYMENT'], ['SALE', 'OTHER']);
      final third = f.choice[2];
      expect(third.negate, isTrue);
      expect(third.strict, isFalse);
      expect(third.when!.field, 'operation');
      expect(third.sourceFields, ['warehouseFrom', 'operation']);
      expect(f.hasSoftChoice, isTrue);

      // Round trip keeps the wire form.
      final again = FieldMeta.fromJson(f.toJson());
      expect(
        again.choice.map((c) => c.toJson()),
        f.choice.map((c) => c.toJson()),
      );
      expect(again.choice[2].toJson()['not'], isTrue);
      expect(again.choice[2].toJson()['strict'], isFalse);
    });

    test('visibleWhen, hidden, skipOnTab, dimOf, enumSource survive copyWith', () {
      final f = FieldMeta.fromJson({
        'name': 'group1',
        'label': 'Групування 1',
        'kind': 'ENUM',
        'dimOf': 'register',
        'enumSource': 'REGISTERS',
        'skipOnTab': true,
        'visibleWhen': {
          'field': 'mode',
          'in': ['BALANCE', 'true', '20'],
        },
      });
      final c = f.copyWith(readOnly: true);
      expect(c.readOnly, isTrue);
      expect(c.dimOf, 'register');
      expect(c.enumSource, 'REGISTERS');
      expect(c.skipOnTab, isTrue);
      expect(c.visibleWhen!.anyOf, ['BALANCE', 'true', '20']);
      // The same comparison as the server's Condition::holds: the string form.
      expect(c.isVisibleIn({'mode': 'BALANCE'}), isTrue);
      expect(c.isVisibleIn({'mode': true}), isTrue);
      expect(c.isVisibleIn({'mode': 20}), isTrue);
      expect(c.isVisibleIn({'mode': 'MOVEMENTS'}), isFalse);
      expect(c.isVisibleIn(const {}), isFalse);

      final hidden = FieldMeta.fromJson({
        'name': 'purposeAuto',
        'label': 'Призначення (авто)',
        'kind': 'STRING',
        'hidden': true,
      });
      expect(hidden.isVisibleIn(const {}), isFalse);
      expect(hidden.toJson()['hidden'], isTrue);
    });

    test('an empty value matches the "" alternative of visibleWhen', () {
      const w = Condition.fieldIn('op', ['']);
      expect(w.holdsIn(const {}), isTrue);
      expect(w.holdsIn({'op': null}), isTrue);
      expect(w.holdsIn({'op': 'x'}), isFalse);
    });

    test(
      'visibleWhen and when of a choice speak the language of requiredWhen',
      () {
        final f = FieldMeta.fromJson({
          'name': 'fee',
          'label': 'Комісія',
          'kind': 'DECIMAL',
          'visibleWhen': {
            'or': [
              {
                'field': 'op',
                'in': ['FEE'],
              },
              {
                'field': 'foreign',
                'notIn': ['', 'false'],
              },
            ],
          },
          'choice': [
            {
              'param': 'kind',
              'value': 'SALE',
              'when': {
                'and': [
                  {
                    'field': 'op',
                    'in': ['FEE'],
                  },
                  {
                    'field': 'side',
                    'notIn': ['BUYER'],
                  },
                ],
              },
            },
          ],
        });
        expect(f.isVisibleIn({'op': 'FEE'}), isTrue);
        expect(f.isVisibleIn({'op': 'X', 'foreign': true}), isTrue);
        expect(f.isVisibleIn({'op': 'X'}), isFalse);
        expect(f.choice.single.sourceFields, ['op', 'side']);
        expect(f.toJson()['visibleWhen'], f.visibleWhen!.toJson());
        // The retired `{field, values}` shape is no condition and never holds.
        final retired = FieldMeta.fromJson({
          'name': 'rate',
          'label': 'Курс',
          'kind': 'DECIMAL',
          'visibleWhen': {
            'field': 'foreign',
            'values': ['true'],
          },
        });
        expect(retired.isVisibleIn({'foreign': true}), isFalse);
      },
    );

    test('choiceDependentsOf finds the fields reading a source field', () {
      final receipt = DocumentTypeMeta.fromJson(purchaseReceiptMeta);
      expect(
        FieldMeta.choiceDependentsOf(
          receipt.fields,
          'counterparty',
        ).map((f) => f.name),
        ['contract'],
      );
      expect(
        FieldMeta.choiceDependentsOf(
          receipt.fields,
          'contract',
        ).map((f) => f.name),
        ['counterparty'],
      );
      // The type-following dependents are unchanged.
      expect(FieldMeta.dependentsOf(receipt.fields, 'counterparty'), isEmpty);
    });
  });

  group('other metadata', () {
    test('ReportMeta.sortable defaults to true', () {
      expect(ReportMeta.fromJson({'code': 'trial_balance'}).sortable, isTrue);
      expect(
        ReportMeta.fromJson({'code': 'account_card', 'sortable': false})
            .sortable,
        isFalse,
      );
    });

    test('AccountMeta.selectable defaults to true', () {
      expect(AccountMeta.fromJson({'code': '361'}).selectable, isTrue);
      expect(
        AccountMeta.fromJson({'code': '36', 'selectable': false}).selectable,
        isFalse,
      );
    });

    test('PolicyOptionMeta', () {
      final o = PolicyOptionMeta.fromJson({
        'module': 'production',
        'moduleLabel': 'Виробництво',
        'field': {
          'name': 'defaultDivision',
          'label': 'Підрозділ за замовчуванням',
          'kind': 'REF',
          'refType': 'division',
        },
      });
      expect(o.module, 'production');
      expect(o.moduleLabel, 'Виробництво');
      expect(o.field.refType, 'division');
      // An older server sends no class, setup or group.
      expect(o.optionClass, OptionClass.element);
      expect(o.setup, isFalse);
      expect(o.group, isNull);
      expect(o.id, 'production.defaultDivision');
      expect(o.key, 'production.defaultDivision');
      expect(o.formKey, 'production');
    });

    test('PolicyOptionMeta of a group: class, setup, the nested object of '
        'the section', () {
      final o = PolicyOptionMeta.fromJson({
        'module': 'closing',
        'moduleLabel': 'Закриття періоду',
        'class': 'ELEMENT',
        'setup': true,
        'group': 'doubtfulDebts',
        'field': {'name': 'method', 'label': 'Метод', 'kind': 'ENUM'},
      });
      expect(o.optionClass, OptionClass.element);
      expect(o.optionClass.title, 'Елементи облікової політики');
      expect(o.setup, isTrue);
      expect(o.id, 'closing.doubtfulDebts.method');
      expect(o.key, 'closing.doubtfulDebts.method');
      expect(o.isNamedBy('closing.doubtfulDebts.method'), isTrue);
      expect(o.isNamedBy('closing.method'), isFalse);
      expect(o.formKey, 'closing.doubtfulDebts');
      final policy = <String, Object?>{
        'inventoryMethod': 'FIFO',
        'closing': {
          'profitTaxPeriod': 'YEAR',
          'doubtfulDebts': {'period': 'YEAR'},
        },
      };
      expect(o.sectionOf(policy), {'period': 'YEAR'});
      expect(o.isSetIn(policy), isFalse);
      expect(o.valueIn(policy), isNull);
      final changed = o.withValue(policy, 'AGING');
      expect(changed, {
        'inventoryMethod': 'FIFO',
        'closing': {
          'profitTaxPeriod': 'YEAR',
          'doubtfulDebts': {'period': 'YEAR', 'method': 'AGING'},
        },
      });
      expect(o.isSetIn(changed), isTrue);
      expect(o.valueIn(changed), 'AGING');
      // A policy without the section gets both the section and the group.
      expect(o.withValue(const {}, 'NONE'), {
        'closing': {
          'doubtfulDebts': {'method': 'NONE'},
        },
      });
    });

    test('PolicyOptionMeta: the classes on the wire; a flat option is named '
        'by its id and by its bare key', () {
      for (final (wire, cls, title) in [
        ('TAX_CHOICE', OptionClass.taxChoice, 'Рішення платника податків'),
        ('ORG_SETTING', OptionClass.orgSetting, 'Налаштування організації'),
        ('UNKNOWN', OptionClass.element, 'Елементи облікової політики'),
      ]) {
        final o = PolicyOptionMeta.fromJson({
          'module': 'core',
          'flat': true,
          'class': wire,
          'field': {'name': 'inventoryMethod', 'label': 'М', 'kind': 'ENUM'},
        });
        expect(o.optionClass, cls, reason: wire);
        expect(o.optionClass.title, title);
        expect(o.id, 'core.inventoryMethod');
        expect(o.key, 'inventoryMethod');
        expect(o.isNamedBy('inventoryMethod'), isTrue);
        expect(o.isNamedBy('core.inventoryMethod'), isTrue);
        expect(o.withValue({'a': 1}, 'AVERAGE'), {
          'a': 1,
          'inventoryMethod': 'AVERAGE',
        });
      }
    });
  });

  group('choice answers', () {
    test('ChoiceApplied: chip text, list values joined with «або»', () {
      final chips = ChoiceApplied.listFrom(contractApplied('ТОВ «Офіс-Центр»'));
      expect(chips.map((c) => c.display), [
        'Організація = ТОВ «Приклад Трейд»',
        'Контрагент = ТОВ «Офіс-Центр»',
        'Вид = З постачальником або Інший',
      ]);
      expect(chips.every((c) => c.strict), isTrue);
      expect(ChoiceApplied.listFrom(null), isEmpty);
      final soft = ChoiceApplied.fromJson({
        'param': '@employedIn',
        'label': 'Працює в місяці',
        'strict': false,
      });
      expect(soft.display, 'Працює в місяці');
      final not = ChoiceApplied.fromJson({
        'param': 'kind',
        'label': 'Вид',
        'value': 'Послуга',
        'negate': true,
      });
      expect(not.display, 'Вид ≠ Послуга');
      expect(soft.strict, isFalse);
    });

    test('ChoicePaged.hasSoft', () {
      const strict = ChoicePaged<int>(
        items: [1],
        total: 1,
        applied: [ChoiceApplied(param: 'a', label: 'A')],
      );
      expect(strict.hasSoft, isFalse);
      expect(strict.hasMore, isFalse);
      const soft = ChoicePaged<int>(
        items: [1],
        total: 5,
        applied: [ChoiceApplied(param: 'a', label: 'A', strict: false)],
      );
      expect(soft.hasSoft, isTrue);
      expect(soft.hasMore, isTrue);
    });

    test('ChoiceLinks', () {
      final links = ChoiceLinks.fromJson({
        'changes': [
          {'path': 'division', 'value': null},
          {'path': 'contract', 'value': contractSweetPurchaseId, 'repr': 'Д-3'},
        ],
        'notices': [
          {'field': 'division', 'message': 'Поле «Підрозділ» очищено'},
        ],
      });
      expect(links.changes, hasLength(2));
      expect(links.changes.first.value, isNull);
      expect(links.changes.last.repr, 'Д-3');
      expect(links.notices.single.message, 'Поле «Підрозділ» очищено');
      expect(links.isEmpty, isFalse);
      expect(ChoiceLinks.fromJson(const {}).isEmpty, isTrue);
      expect(ChoiceLinks.fromJson(const {}).notices, isEmpty);
    });

    test('BasedOnOption', () {
      final options = [
        for (final j in basedOnOptionsResident) BasedOnOption.fromJson(j),
      ];
      expect(options.first.available, isTrue);
      final ti = options.last;
      expect(ti.type, 'vat.tax_invoice');
      expect(ti.available, isFalse);
      expect(ti.needsPost, isFalse);
      expect(ti.reason, startsWith('Податкову накладну на це надходження'));
      expect(ti.alternative, 'vat.incoming_tax_invoice');
      expect(ti.alternativeLabel, 'Вхідна податкова накладна');
      // One document per source: the question and its reason are the server's.
      expect(ti.unique, isTrue);
      expect(ti.hint, contains('п. 201.1 ПКУ'));
      expect(ti.alternativeUnique, isTrue);
      expect(options.first.unique, isTrue);
      expect(options.first.alternativeUnique, isFalse);
    });

    test('choiceRequestToJson omits empty optional parts', () {
      final ChoiceRequest r = (
        form: ChoiceForm.document('trade.purchase_receipt'),
        field: 'contract',
        table: null,
        org: 'o1',
        date: '2026-03-15',
        values: const {'counterparty': 'c1'},
        row: null,
      );
      expect(choiceRequestToJson(r), {
        'form': 'document:trade.purchase_receipt',
        'field': 'contract',
        'org': 'o1',
        'date': '2026-03-15',
        'values': {'counterparty': 'c1'},
      });
      expect(
        choiceRequestToJson(r, withField: false).containsKey('field'),
        isFalse,
      );
      // `choice.links.calculate` has no `table` / `row`: the server refuses
      // a param it does not declare
      final ChoiceRequest inRow = (
        form: ChoiceForm.document('trade.purchase_receipt'),
        field: 'item',
        table: 'goods',
        org: 'o1',
        date: null,
        values: const {},
        row: const {'item': 'i1'},
      );
      expect(choiceRequestToJson(inRow)['table'], 'goods');
      expect(choiceRequestToJson(inRow, withField: false), {
        'form': 'document:trade.purchase_receipt',
        'org': 'o1',
        'values': <String, Object?>{},
      });
      expect(ChoiceForm.catalog('employee'), 'catalog:employee');
      expect(
        ChoiceForm.report('trade.reconciliation_act'),
        'report:trade.reconciliation_act',
      );
    });
  });
}
