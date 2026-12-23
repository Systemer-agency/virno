// Conditions over the profile of an organization (the server's `Visibility`)
// and the wordings of a field chosen by them (`FieldMeta.wordings`): the first
// wording whose condition holds gives the label and the hint, and if none
// holds, the field's own texts apply. An instance gets them already chosen
// (`fieldStates.<field>.label` / `.help`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';

const _fop = {'op': 'FLAG', 'name': 'entrepreneur'};
const _group3 = {'op': 'FLAG', 'name': 'singleTax3'};
const _legal = {'op': 'NOT', 'of': _fop};

/// «Дохід за подвійною ставкою» of «Вступні дані єдиного податку», as the
/// server describes it.
final _excess = FieldMeta.fromJson({
  'name': 'incomeExcess',
  'label': 'Підвищена ставка',
  'kind': 'AMOUNT',
  'hint': 'Дохід кварталу за підвищеною ставкою, грн',
  'applies': _group3,
  'wordings': [
    {
      'applies': {
        'op': 'ALL',
        'of': [_legal, _group3],
      },
      'label': 'Подвійна ставка',
      'hint': 'Дохід кварталу за подвійною ставкою, грн',
    },
    {
      'applies': {
        'op': 'ALL',
        'of': [_fop, _group3],
      },
      'label': 'Ставка 15 %',
    },
  ],
});

void main() {
  test('a condition holds over the flags of a profile', () {
    ProfileCondition c(Map<String, Object?> json) =>
        ProfileCondition.fromJson(json);
    const fop3 = {ProfileFlag.entrepreneur, ProfileFlag.singleTax3};
    const legal3 = {ProfileFlag.singleTax3};
    expect(c(_fop).holds(fop3), isTrue);
    expect(c(_legal).holds(fop3), isFalse);
    expect(c(_legal).holds(legal3), isTrue);
    final any = c({
      'op': 'ANY',
      'of': [
        {'op': 'FLAG', 'name': 'singleTax1'},
        {'op': 'FLAG', 'name': 'singleTax2'},
      ],
    });
    expect(
      (any.holds(fop3), any.holds({ProfileFlag.singleTax2})),
      (false, true),
    );
    // A flag or an operation from a newer server never holds.
    expect(c({'op': 'FLAG', 'name': 'later'}).holds(fop3), isFalse);
    expect(c({'op': 'SOME'}).holds(fop3), isFalse);
    expect(
      c({
        'op': 'NOT',
        'of': {'op': 'FLAG', 'name': 'later'},
      }).holds({}),
      isTrue,
    );
  });

  test('the first wording that holds gives the label and the hint', () {
    final legal = _excess.wordedFor({ProfileFlag.singleTax3});
    expect(
      (legal.label, legal.hint),
      ('Подвійна ставка', 'Дохід кварталу за подвійною ставкою, грн'),
    );
    // A wording without a hint keeps the hint of the field.
    final fop = _excess.wordedFor({
      ProfileFlag.entrepreneur,
      ProfileFlag.singleTax3,
    });
    expect(
      (fop.label, fop.hint),
      ('Ставка 15 %', 'Дохід кварталу за підвищеною ставкою, грн'),
    );
    // None holds, so the field stays as it is.
    final fop2 = _excess.wordedFor({
      ProfileFlag.entrepreneur,
      ProfileFlag.singleTax2,
    });
    expect(identical(fop2, _excess), isTrue);
    // The applicability of the field.
    expect(_excess.appliesTo({ProfileFlag.singleTax3}), isTrue);
    expect(_excess.appliesTo({ProfileFlag.singleTax2}), isFalse);
  });

  test('a table part names the organizations it is for', () {
    final t = TableMeta.fromJson({
      'name': 'esvMonths',
      'label': 'ЄСВ за себе',
      'applies': _fop,
      'fields': <Object?>[],
    });
    expect(t.applies!.holds({ProfileFlag.entrepreneur}), isTrue);
    expect(t.applies!.holds({}), isFalse);
  });

  test('the states of an instance word its fields and its columns', () {
    final states = FieldStates.fromJson({
      'incomeExcess': {'label': 'Подвійна ставка', 'help': 'Подвійна, грн'},
      'quarters/*/income': {'label': 'Ставка групи', 'help': ''},
      'esvMonths': {'visible': false},
    });
    final view = states.viewOf(_excess, const {});
    expect(
      (view.meta.label, view.meta.hint),
      ('Подвійна ставка', 'Подвійна, грн'),
    );
    const income = FieldMeta(
      name: 'income',
      label: 'Дохід',
      kind: FieldKind.amount,
      hint: 'Дохід кварталу',
    );
    const quarters = TableMeta(
      name: 'quarters',
      label: 'Дохід',
      fields: [income],
    );
    const esv = TableMeta(name: 'esvMonths', label: 'ЄСВ', fields: [income]);
    final shown = states.shownTables([quarters, esv]);
    expect([for (final t in shown) t.name], ['quarters']);
    // An empty help: the column has no hint for the organization.
    expect(
      (shown.single.fields.single.label, shown.single.fields.single.hint),
      ('Ставка групи', ''),
    );
    // No wording: the same table is returned.
    expect(
      identical(FieldStates.empty.wordedTable(quarters), quarters),
      isTrue,
    );
    // New rows keep the wordings of the columns.
    expect(
      states
          .withoutRowsOf('quarters')
          .stateOfColumn('quarters', 'income')
          .label,
      'Ставка групи',
    );
  });
}
