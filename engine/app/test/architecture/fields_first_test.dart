// An input form goes fields first («Форма введення»): Enter and Tab go through
// all its fields and only then to its buttons. In the reading order of Flutter,
// a button that shares a row with a field comes before the fields under it:
// Enter from «Діє з» of the accounting policy would go to «Друк наказу» beside
// it, and the next Enter would print instead of moving to the number of the
// order.
//
// So every screen of `lib/features/` with input fields and `ActionButtons`
// orders itself fields first, with `TabOrder.fieldsFirst` (or `TabOrder.part`),
// `PageFrame(fieldsFirst: true)` or its own `OrderedTraversalPolicy` (a dialog
// that orders its footer). There are no exceptions (no ratchets): a row of
// filters over a list, buttons under the last field and a field with its own
// button go fields first too. The order is the same there, and one rule holds
// for every form of the program.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The widgets in which a user types or chooses a value.
const _inputs = [
  'FieldEditor',
  'FormBuilder',
  'TextField',
  'TextFormField',
  'DsDropdownField',
  'DsCheckboxField',
  'DsSearchField',
  'DsRadioGroup',
];

/// A screen that orders its fields first.
bool _ordered(String code) =>
    callsOf(code, 'TabOrder.fieldsFirst').isNotEmpty ||
    callsOf(code, 'TabOrder.part').isNotEmpty ||
    callsOf(code, 'OrderedTraversalPolicy').isNotEmpty ||
    [
      for (final (_, open) in callsOf(code, 'PageFrame'))
        namedArgsAt(code, open)['fieldsFirst']?.value,
    ].contains('true');

/// Whether the source [src] is a screen with input fields and
/// `ActionButtons` that does not order its fields first.
bool needsFieldsFirst(String src) {
  final code = blankCommentsAndStrings(src);
  if (callsOf(code, 'ActionButtons').isEmpty) return false;
  if (!_inputs.any((w) => callsOf(code, w).isNotEmpty)) return false;
  return !_ordered(code);
}

void main() {
  test('every screen of lib/features with fields and ActionButtons goes '
      'fields first', () {
    final found = [
      for (final (path, src) in libSources())
        if (path.startsWith('lib/features/') && needsFieldsFirst(src)) path,
    ];
    expect(
      found,
      isEmpty,
      reason:
          'Поля й ActionButtons без порядку «спершу поля»: обгорніть форму '
          'введення в TabOrder.fieldsFirst (кнопки — після полів) або '
          'PageFrame(fieldsFirst: true):\n${found.join('\n')}',
    );
  });

  test('the scanner: fields with ActionButtons need an order; any of the '
      'orders passes; comments and strings do not count', () {
    expect(
      needsFieldsFirst('Wrap(children: [FieldEditor(), ActionButtons()])'),
      isTrue,
    );
    expect(
      needsFieldsFirst(
        'Row(children: [DsDropdownField<String>(), '
        'ActionButtons(only: [x])])',
      ),
      isTrue,
    );
    // No fields, or no buttons.
    expect(needsFieldsFirst('Column(children: [ActionButtons()])'), isFalse);
    expect(needsFieldsFirst('Column(children: [FormBuilder()])'), isFalse);
    // ordered
    expect(
      needsFieldsFirst(
        'TabOrder.fieldsFirst(Column(children: '
        '[FieldEditor(), ActionButtons()]))',
      ),
      isFalse,
    );
    expect(
      needsFieldsFirst(
        'TabOrder.part(1, Column(children: '
        '[FormBuilder(), ActionButtons()]))',
      ),
      isFalse,
    );
    expect(
      needsFieldsFirst(
        'PageFrame(fieldsFirst: true, actions: '
        '[ActionButtons()], child: FormBuilder())',
      ),
      isFalse,
    );
    expect(
      needsFieldsFirst(
        'FocusTraversalGroup(policy: '
        'OrderedTraversalPolicy(), child: [TextField(), ActionButtons()])',
      ),
      isFalse,
    );
    // PageFrame without fieldsFirst, or with false, orders nothing.
    expect(
      needsFieldsFirst(
        'PageFrame(fieldsFirst: false, actions: '
        '[ActionButtons()], child: FormBuilder())',
      ),
      isTrue,
    );
    expect(
      needsFieldsFirst(
        'PageFrame(actions: [ActionButtons()], '
        'child: FormBuilder())',
      ),
      isTrue,
    );
    // A comment or a string is not a call.
    expect(needsFieldsFirst('// FieldEditor()\nActionButtons();'), isFalse);
    expect(
      needsFieldsFirst('ActionButtons(); final s = "TextField()";'),
      isFalse,
    );
    expect(
      needsFieldsFirst(
        '// TabOrder.fieldsFirst(x)\n'
        'FieldEditor(); ActionButtons();',
      ),
      isTrue,
    );
    // A name that only starts like an input is not one.
    expect(needsFieldsFirst('MyFieldEditorHint(); ActionButtons();'), isFalse);
  });
}
