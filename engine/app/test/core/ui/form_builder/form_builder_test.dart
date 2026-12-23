// Tests `FormBuilder` and `FormModel` («Форми»): which fields a form shows (the
// server's state takes priority over `visibleWhen`; service fields), obligation
// from the state, the messages under the fields and the focus on the first one,
// Enter in the visual order of one and two columns, a computed field passed by,
// and the quick form and its switch.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/condition.dart';
import 'package:oblik/core/models/field_states.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';
import 'package:oblik/core/validation/form_validation.dart';
import 'package:oblik/core/validation/validation_errors.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';

FieldMeta _text(
  String name, {
  String? facet,
  bool required = false,
  bool computed = false,
  bool service = false,
  Condition? visibleWhen,
}) => FieldMeta(
  name: name,
  label: 'Поле $name',
  kind: FieldKind.string,
  facet: facet,
  required: required,
  computed: computed,
  service: service,
  visibleWhen: visibleWhen,
);

ValidationErrors _errors(Map<String, String> byField) => ValidationErrors.of(
  clientValidationError([
    for (final e in byField.entries)
      FieldMessage(field: e.key, message: e.value),
  ]),
);

/// The builder over values it keeps itself, as a screen does.
Future<FormBuilderHarness> _pump(
  WidgetTester tester,
  List<FieldMeta> fields, {
  Map<String, Object?> values = const {},
  FieldStates? states,
  ValidationErrors? errors,
  bool quick = false,
  // The composition of the quick card the server declares (`meta.quick`).
  List<String> quickFields = const ['code', 'name'],
  Set<String> prefilled = const {},
  double width = 560,
  Map<String, Object?>? seen,
  List<String>? commits,
  List<bool>? allFields,
  ValueChanged<String>? onExplain,
  bool periods = false,
}) async {
  final current = {...values};
  await pumpHost(
    tester,
    StatefulBuilder(
      builder: (context, setState) => Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: width,
          child: SingleChildScrollView(
            child: FormBuilder(
              fields: fields,
              values: current,
              states: states,
              errors: errors,
              quick: quick,
              quickFields: quickFields,
              prefilled: prefilled,
              onAllFieldsChanged: allFields?.add,
              onExplain: onExplain,
              periods: periods,
              onChanged: (field, value, {repr, required commit}) =>
                  setState(() {
                    current[field] = value;
                    seen?[field] = value;
                    if (commit) commits?.add('$field=$value');
                  }),
            ),
          ),
        ),
      ),
    ),
  );
  return ScreenHarness(tester).first(FormBuilderHarness.kind);
}

void main() {
  testWidgets('the server hides a field its visibleWhen would show; a '
      'service field and a false visibleWhen hide it too', (tester) async {
    final kind = _text('kind');
    final fields = [
      kind,
      _text('shown', visibleWhen: const Condition.fieldIn('kind', ['A'])),
      _text(
        'hiddenByServer',
        visibleWhen: const Condition.fieldIn('kind', ['A']),
      ),
      _text(
        'hiddenByCondition',
        visibleWhen: const Condition.fieldIn('kind', ['B']),
      ),
      _text('secret', service: true),
    ];
    final form = await _pump(
      tester,
      fields,
      values: {'kind': 'A'},
      states: const FieldStates({'hiddenByServer': FieldState(visible: false)}),
    );
    expect(form.fieldNames, ['kind', 'shown']);
  });

  testWidgets('without states the conditions of the fields decide', (
    tester,
  ) async {
    final form = await _pump(
      tester,
      [
        _text('kind'),
        _text('a', visibleWhen: const Condition.fieldIn('kind', ['A'])),
      ],
      values: {'kind': 'A'},
    );
    expect(form.fieldNames, ['kind', 'a']);
    await form.field('kind').enterText('B');
    expect(form.fieldNames, ['kind']);
  });

  testWidgets('a hidden field with an error is shown with its value and '
      'message; without the error it hides again', (tester) async {
    // «Ліквідаційна вартість» typed for account 104, then the account changed
    // to 112 before the save: the save rejects the hidden value.
    final fields = [
      _text('account'),
      _text(
        'residualValue',
        visibleWhen: const Condition.fieldIn('account', ['104']),
      ),
    ];
    const values = {'account': '112', 'residualValue': '500.00'};
    final form = await _pump(
      tester,
      fields,
      values: values,
      errors: _errors({'residualValue': 'Не застосовується для МНМА'}),
    );
    expect(form.fieldNames, ['account', 'residualValue']);
    expect(form.field('residualValue').text, '500.00');
    expect(form.field('residualValue').errorText, 'Не застосовується для МНМА');
    await form.focusFirstError();
    expect(ScreenHarness(tester).focusedFieldName, 'residualValue');

    final clean = await _pump(tester, fields, values: values);
    expect(clean.fieldNames, ['account']);
  });

  testWidgets('obligation and lock come from the server', (tester) async {
    final form = await _pump(
      tester,
      [_text('a'), _text('b', required: true)],
      states: const FieldStates({
        'a': FieldState(required: true, hint: 'Так вимагає статус'),
        'b': FieldState(required: false, readOnly: true),
      }),
    );
    expect(form.field('a').isRequired, isTrue);
    expect(form.field('a').label, 'Поле a *');
    expect(form.field('a').helperText, 'Так вимагає статус');
    expect(form.field('b').isRequired, isFalse);
    expect(form.field('b').isReadOnly, isTrue);
  });

  testWidgets('the messages stand under the fields; the focus goes to the '
      'first one in the order of the form', (tester) async {
    final form = await _pump(tester, [
      _text('a'),
      _text('b'),
      _text('c'),
    ], errors: _errors({'c': 'Помилка c', 'b': 'Помилка b'}));
    expect(form.field('b').errorText, 'Помилка b');
    expect(form.field('c').errorText, 'Помилка c');
    expect(form.field('a').errorText, isNull);
    await form.focusFirstError();
    expect(ScreenHarness(tester).focusedFieldName, 'b');
  });

  testWidgets('a long reason of the state and a long error stand under the '
      'field whole, on as many lines as they need, and push the fields below '
      'down («Не раніше …, дати документа-підстави «Акт викона…»)', (
    tester,
  ) async {
    const hint =
        'Не раніше дати підстави «Акт виконаних робіт (ЦПД, гіг-контракт) '
        'АЦ-000008 від 30.11.2026»';
    const error =
        'Документ введено на підставі «Акт виконаних робіт (ЦПХ, '
        'гіг-контракт) АЦ-000008 від 30.11.2026», а його дата 29.11.2026 — '
        'раніша: виплачують винагороду, яку нарахував акт. Поставте дату не '
        'ранішу за 30.11.2026';
    for (final width in [260.0, 560.0]) {
      final form = await _pump(
        tester,
        [_text('date'), _text('number'), _text('amount'), _text('comment')],
        width: width,
        states: const FieldStates({'date': FieldState(hint: hint)}),
        errors: _errors({'amount': error}),
      );
      for (final (name, text) in [('date', hint), ('amount', error)]) {
        final message = form.field(name).message!;
        expect(message.text, text, reason: '$name, $width');
        expect(message.cut, isFalse, reason: '$name, $width');
        expect(message.lines, greaterThan(1), reason: '$name, $width');
        for (final other in form.fields.where((f) => f.name != name)) {
          expect(
            other.rect.overlaps(message.rect),
            isFalse,
            reason: '${other.name} over the text under $name, $width',
          );
        }
      }
    }
  });

  testWidgets('Enter goes down one column, a computed field passed by', (
    tester,
  ) async {
    final form = await _pump(tester, [
      _text('a'),
      _text('total', computed: true),
      _text('b', facet: 'Банк'),
      _text('c', facet: 'Банк'),
    ]);
    expect(form.grid.columns, 1);
    final screen = ScreenHarness(tester);
    await form.field('a').focus();
    final visited = ['a'];
    for (var i = 0; i < 2; i++) {
      await form.field(screen.focusedFieldName!).commit();
      visited.add(screen.focusedFieldName!);
    }
    expect(visited, ['a', 'b', 'c']);
  });

  testWidgets('Enter and Tab pass by a field the form only shows: a block '
      '«Аналітика» or «Адреса витрат» left whole, «Розподіл» of a split row '
      '(keyboard.md §3)', (tester) async {
    final form = await _pump(
      tester,
      [
        _text('a'),
        const FieldMeta(
          name: 'analytics',
          label: 'Аналітика',
          kind: FieldKind.analytics,
        ),
        const FieldMeta(
          name: 'expense',
          label: 'Адреса витрат',
          kind: FieldKind.costAddress,
          required: true,
        ),
        const FieldMeta(
          name: 'split',
          label: 'Розподіл',
          kind: FieldKind.analyticsSplit,
        ),
        _text('b'),
      ],
      values: {
        'analytics': {'projects': 'p-1'},
        r'analytics$': 'Проєкт «Альфа»',
        'split': {'share': 'PERCENT', 'parts': <Object?>[]},
        r'split$': 'розподілено: 3 частини',
      },
    );
    // The fields show the server's wording.
    expect(form.field('analytics').text, 'Проєкт «Альфа»');
    expect(form.field('split').text, 'розподілено: 3 частини');
    final screen = ScreenHarness(tester);
    await form.field('a').focus();
    await screen.keys.enterAsTheBrowser();
    expect(screen.focusedFieldName, 'b');
    await form.field('a').focus();
    await form.keys.tab();
    expect(screen.focusedFieldName, 'b');
  });

  testWidgets('a field the server marks as explained: «?» and Shift+F1; a '
      'computed one becomes a stop of Enter and Tab; outdated states mark '
      'nothing', (tester) async {
    final explained = <String>[];
    const states = FieldStates({
      'a': FieldState(explained: true),
      'total': FieldState(explained: true),
    });
    final form = await _pump(
      tester,
      [_text('a'), _text('total', computed: true), _text('b')],
      states: states,
      onExplain: explained.add,
    );
    expect(form.field('a').isExplained, isTrue);
    expect(form.field('a').explainButton.excludedFromFocus, isTrue);
    expect(form.field('b').isExplained, isFalse);
    await form.field('a').explain();
    expect(explained, ['a']);
    // «a» → the explained computed «total» → «b».
    final screen = ScreenHarness(tester);
    await form.field('a').commit();
    expect(screen.focusedFieldName, 'total');
    await form.keys.explain();
    expect(explained, ['a', 'total']);
    await form.keys.tab();
    expect(screen.focusedFieldName, 'b');
    // Shift+F1 in a field without a mark does nothing.
    await form.keys.explain();
    expect(explained, ['a', 'total']);

    final stale = await _pump(
      tester,
      [_text('a')],
      states: states.outdated,
      onExplain: explained.add,
    );
    expect(stale.field('a').isExplained, isFalse);
    expect(stale.field('a').explainButton, isNotShown);
  });

  testWidgets('Enter in two columns: the first column down, then the second', (
    tester,
  ) async {
    final fields = [
      for (final n in ['a', 'b', 'c']) _text(n),
      for (final n in ['d', 'e', 'f']) _text(n, facet: 'Банк'),
    ];
    final form = await _pump(tester, fields, width: 1400);
    expect(form.grid.columns, 2);
    expect(form.grid.fieldOrder, ['a', 'b', 'c', 'd', 'e', 'f']);
    final screen = ScreenHarness(tester);
    await form.field('a').focus();
    final visited = ['a'];
    for (var i = 0; i < 5; i++) {
      await form.field(screen.focusedFieldName!).commit();
      visited.add(screen.focusedFieldName!);
    }
    expect(visited, form.grid.fieldOrder);
  });

  testWidgets('the quick form: the main fields and those with an error; '
      '«Усі реквізити» and Alt+A keep the values', (tester) async {
    final seen = <String, Object?>{};
    final allFields = <bool>[];
    final fields = [
      _text('name', required: true),
      _text('note'),
      _text('phone'),
      _text('iban'),
    ];
    final form = await _pump(
      tester,
      fields,
      quick: true,
      errors: _errors({'iban': 'Невірний IBAN'}),
      seen: seen,
      allFields: allFields,
    );
    expect(form.fieldNames, ['name', 'iban']);
    expect(form.allFieldsButton.label, 'Усі реквізити (ще 2)');

    await form.field('name').enterText('Альфа');
    await form.toggleAllFields();
    expect(allFields, [true]);
    expect(form.fieldNames, ['name', 'note', 'phone', 'iban']);
    expect(form.allFieldsButton.label, 'Лише основні');
    expect(form.field('name').text, 'Альфа');
    expect(ScreenHarness(tester).focusedFieldName, 'name');

    await form.allFieldsButton.tap();
    expect(allFields, [true, false]);
    expect(form.fieldNames, ['name', 'iban']);
    expect(seen, {'name': 'Альфа'});
  });

  testWidgets('the quick form shows the declared and the prefilled fields', (
    tester,
  ) async {
    final form = await _pump(
      tester,
      [
        _text('name', required: true),
        _text('edrpou'),
        _text('kind'),
        _text('note'),
      ],
      quick: true,
      quickFields: ['code', 'name', 'edrpou'],
      prefilled: {'kind'},
    );
    expect(form.fieldNames, ['name', 'edrpou', 'kind']);
    expect(form.allFieldsButton.label, 'Усі реквізити (ще 1)');
  });

  // The server says why a field matters for this item («Дія Сіті: вид
  // діяльності» of a resident), so the quick card shows the field with the
  // reason.
  testWidgets('the quick form shows a field the server gives a reason for', (
    tester,
  ) async {
    final form = await _pump(
      tester,
      [_text('name', required: true), _text('diiaActivity'), _text('note')],
      quick: true,
      states: FieldStates.fromJson({
        'diiaActivity': {'hint': 'Організація — резидент Дія Сіті'},
      }),
    );
    expect(form.fieldNames, ['name', 'diiaActivity']);
    expect(form.allFieldsButton.label, 'Усі реквізити (ще 1)');
  });

  testWidgets('a value is committed once, when the field is left', (
    tester,
  ) async {
    final commits = <String>[];
    final seen = <String, Object?>{};
    final form = await _pump(
      tester,
      [_text('a'), _text('b')],
      seen: seen,
      commits: commits,
    );
    await form.field('a').focus();
    await form.field('a').enterText('Альфа');
    expect(seen, {'a': 'Альфа'});
    expect(commits, isEmpty);
    await form.field('a').commit();
    expect(ScreenHarness(tester).focusedFieldName, 'b');
    expect(commits, ['a=Альфа']);
  });

  testWidgets(
    'in a field of several lines («Призначення платежу») the arrows move the caret, ↑ ↓ between its lines',
    (tester) async {
      final form = await _pump(tester, [
        _text('a'),
        const FieldMeta(
          name: 'purpose',
          label: 'Призначення платежу',
          kind: FieldKind.text,
        ),
        _text('b'),
      ]);
      final purpose = form.field('purpose');
      await purpose.focus();
      await purpose.enterText('Оплата за рахунком\nбез ПДВ');
      expect(purpose.caret, 26);
      await form.keys.arrowUp();
      expect(purpose.caret, 7);
      await form.keys.arrowLeft();
      expect(purpose.caret, 6);
      await form.keys.arrowDown();
      expect(purpose.caret, 25);
      await form.keys.arrowRight();
      expect(purpose.caret, 26);
      expect(ScreenHarness(tester).focusedFieldName, 'purpose');
    },
  );

  testWidgets('a form without hidden fields has no switch', (tester) async {
    final form = await _pump(tester, [
      _text('name', required: true),
    ], quick: true);
    expect(form.allFieldsButton, isNotShown);
  });

  group('FormModel', () {
    final fields = [_text('a'), _text('b')];

    test('changed: an empty text is no value', () {
      final model = FormModel(fields: fields, initial: {'a': null});
      expect(model.changed, isFalse);
      model.set('a', '');
      expect(model.changed, isFalse);
      model.set('b', 'x');
      expect(model.changed, isTrue);
      model.set('b', null);
      expect(model.changed, isFalse);
    });

    test('a new value takes away the messages of its field only', () {
      final model = FormModel(fields: fields, initial: {'a': '1'})
        ..errors = _errors({'a': 'Помилка a', 'b': 'Помилка b'});
      model.set('a', '1');
      expect(model.errors!.fieldMessage('a'), 'Помилка a');
      model.set('a', '2');
      expect(model.errors!.fieldMessage('a'), isNull);
      expect(model.errors!.fieldMessage('b'), 'Помилка b');
    });

    test('a representation travels next to its reference', () {
      final model = FormModel(
        fields: fields,
        initial: {'a': 'id-1', r'a$': 'ТОВ «Альфа»', 'extra': 1},
      )..set('a', 'id-2', repr: 'ТОВ «Бета»');
      expect(model.values, {'a': 'id-2', r'a$': 'ТОВ «Бета»', 'extra': 1});
      expect(model.reprs, {'a': 'ТОВ «Бета»'});
    });
  });

  group('periods: «Початок — Кінець періоду» is one field', () {
    FieldMeta date(String name, String label) => FieldMeta(
      name: name,
      label: label,
      kind: FieldKind.date,
      required: true,
    );
    final fields = [
      date('from', 'Початок періоду'),
      date('to', 'Кінець періоду'),
      _text('account'),
    ];
    const values = {'from': '2026-03-01', 'to': '2026-03-31'};

    testWidgets('the pair from / to is one frame «Період»', (tester) async {
      final form = await _pump(tester, fields, values: values, periods: true);
      expect(form.count(DsPeriodRangeFieldHarness.kind), 1);
      expect(form.periodField.label, 'Період *');
      expect(form.periodField.text, '01.03.2026 — 31.03.2026');
      expect(form.fieldNames, ['from', 'account']);
    });

    testWidgets('without periods every date is a field of its own', (
      tester,
    ) async {
      final form = await _pump(tester, fields, values: values);
      expect(form.count(DsPeriodRangeFieldHarness.kind), 0);
      expect(form.fieldNames, ['from', 'to', 'account']);
    });

    testWidgets('Enter: the start, the end, then the next field', (
      tester,
    ) async {
      final commits = <String>[];
      final form = await _pump(
        tester,
        fields,
        values: values,
        periods: true,
        commits: commits,
      );
      final screen = ScreenHarness(tester);
      await form.field('from').focus();
      await form.field('from').commitText('02.03.2026');
      expect(screen.focusedFieldName, 'to');
      await form.field('to').commitText('15.03.2026');
      expect(screen.focusedFieldName, 'account');
      expect(commits, ['from=2026-03-02', 'to=2026-03-15']);
    });

    testWidgets('a message of an end stands under the frame; the focus goes '
        'to that end', (tester) async {
      final form = await _pump(
        tester,
        fields,
        values: values,
        periods: true,
        errors: _errors({'to': 'Кінець поза роком'}),
      );
      expect(form.periodField.errorText, 'Кінець поза роком');
      await form.focusFirstError();
      expect(ScreenHarness(tester).focusedFieldName, 'to');
    });

    testWidgets('a short period typed into the start sets both ends', (
      tester,
    ) async {
      final commits = <String>[];
      final form = await _pump(
        tester,
        fields,
        values: values,
        periods: true,
        commits: commits,
      );
      await form.field('from').focus();
      await form.field('from').commitText('2кв2026');
      expect(commits, ['from=2026-04-01', 'to=2026-06-30']);
      expect(form.periodField.text, '01.04.2026 — 30.06.2026');
    });
  });
}
