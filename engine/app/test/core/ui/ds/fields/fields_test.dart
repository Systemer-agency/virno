// Guards the design system's fields: every field kind, side by side, has the
// same height, the same text size and line box, and its value on the same line.
// A field that grows a pixel or renders its text at another size fails here.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';

/// One field of the gallery: its key, the widget and whether it is
/// single-line (multi-line text grows by design and is checked for the
/// font only).
typedef Sample = ({String name, Widget widget, bool singleLine});

const _lineHeight = DsLineHeight.body;

Sample _editor(
  String name,
  FieldMeta meta, {
  Object? value,
  String? repr,
  bool readOnly = false,
}) => (
  name: name,
  singleLine: meta.kind != FieldKind.text,
  widget: FieldEditor(
    meta: meta,
    value: value,
    repr: repr,
    readOnly: readOnly,
    onChanged: (_, _, {required commit}) {},
  ),
);

/// The field «Період» of two dates (`DsPeriodRangeField`).
Sample _periodRange(
  String name,
  String? from,
  String? to, {
  bool readOnly = false,
}) => (
  name: name,
  singleLine: true,
  widget: DsPeriodRangeField(
    from: const FieldMeta(
      name: 'from',
      label: 'Початок періоду',
      kind: FieldKind.date,
      required: true,
    ),
    to: const FieldMeta(
      name: 'to',
      label: 'Кінець періоду',
      kind: FieldKind.date,
      required: true,
    ),
    fromValue: from,
    toValue: to,
    readOnly: readOnly,
    onChanged: (_, _, {required commit}) {},
  ),
);

/// Each kind empty, with a value and read-only; reference kinds also with
/// both suffix buttons (a value shows «clear» next to «…»).
List<Sample> _samples() {
  const string = FieldMeta(name: 's', label: 'Рядок', kind: FieldKind.string);
  const text = FieldMeta(name: 't', label: 'Текст', kind: FieldKind.text);
  const integer = FieldMeta(name: 'i', label: 'Ціле', kind: FieldKind.int_);
  const amount = FieldMeta(name: 'a', label: 'Сума', kind: FieldKind.amount);
  const qty = FieldMeta(name: 'q', label: 'Кількість', kind: FieldKind.qty);
  const date = FieldMeta(name: 'd', label: 'Дата', kind: FieldKind.date);
  const period = FieldMeta(name: 'p', label: 'Місяць', kind: FieldKind.period);
  const ref = FieldMeta(
    name: 'r',
    label: 'Покупець',
    kind: FieldKind.ref,
    refType: 'counterparty',
    required: true,
  );
  const account = FieldMeta(
    name: 'acc',
    label: 'Рахунок',
    kind: FieldKind.account,
  );
  const choice = FieldMeta(
    name: 'e',
    label: 'Вид',
    kind: FieldKind.enum_,
    enumValues: [
      EnumValue(value: 'a', label: 'Перший'),
      EnumValue(value: 'b', label: 'Другий'),
    ],
  );
  const flag = FieldMeta(name: 'b', label: 'Ознака', kind: FieldKind.bool_);
  return [
    _editor('string-empty', string),
    _editor('string-value', string, value: 'Значення'),
    _editor('string-ro', string, value: 'Значення', readOnly: true),
    _editor('text-value', text, value: 'Багато\nрядків'),
    _editor('int-value', integer, value: 12),
    _editor('amount-empty', amount),
    _editor('amount-value', amount, value: '1250.50'),
    _editor('amount-ro', amount, value: '1250.50', readOnly: true),
    _editor('qty-value', qty, value: '3'),
    _editor('date-empty', date),
    _editor('date-value', date, value: '2026-03-01'),
    _editor('date-ro', date, value: '2026-03-01', readOnly: true),
    _editor('period-value', period, value: '2026-03'),
    _editor('period-ro', period, value: '2026-03', readOnly: true),
    _periodRange('period-range-value', '2026-03-01', '2026-03-31'),
    _periodRange('period-range-empty', null, null),
    _periodRange('period-range-ro', '2026-03-01', '2026-03-31', readOnly: true),
    _editor('ref-empty', ref),
    _editor('ref-value', ref, value: alphaId, repr: 'ТОВ «Альфа»'),
    _editor('ref-ro', ref, value: alphaId, repr: 'ТОВ «Альфа»', readOnly: true),
    _editor('account-value', account, value: '361', repr: 'Розрахунки'),
    _editor('enum-empty', choice),
    _editor('enum-value', choice, value: 'a'),
    _editor('enum-ro', choice, value: 'a', readOnly: true),
    _editor('bool-value', flag, value: true),
    _editor('bool-ro', flag, value: false, readOnly: true),
    (
      name: 'textfield-plain',
      singleLine: true,
      widget: const TextField(decoration: InputDecoration(labelText: 'Назва')),
    ),
    (
      name: 'textfield-nolabel',
      singleLine: true,
      widget: TextField(
        decoration: DsFieldStyle.bareDecoration(hint: 'Підказка'),
      ),
    ),
    (
      name: 'readonly-number',
      singleLine: true,
      widget: const DsReadOnlyField(label: 'Номер', text: '00012'),
    ),
    (
      name: 'readonly-empty',
      singleLine: true,
      widget: const DsReadOnlyField(label: 'Номер', text: ''),
    ),
    (
      name: 'value-actions',
      singleLine: true,
      widget: DsValueField(
        label: 'Група',
        text: 'Товари',
        actions: [
          DsFieldButton(
            id: 'test-1',
            icon: DsIcons.close,
            tooltip: 'Очистити',
            onPressed: () {},
          ),
          DsFieldButton(
            id: 'test-2',
            icon: DsIcons.more,
            tooltip: 'Вибрати',
            onPressed: () {},
          ),
        ],
      ),
    ),
    (
      name: 'search-hint',
      singleLine: true,
      widget: const DsSearchField(hint: 'Код або назва'),
    ),
    (
      name: 'search-label-clear',
      singleLine: true,
      widget: DsSearchField(label: 'Пошук', hint: 'Номер', onClear: () {}),
    ),
    (
      name: 'dropdown-value',
      singleLine: true,
      widget: DsDropdownField<int>(
        label: 'Рік',
        value: 2026,
        items: const [DropdownMenuItem(value: 2026, child: Text('2026'))],
        onChanged: (_) {},
      ),
    ),
    (
      name: 'dropdown-disabled',
      singleLine: true,
      widget: const DsDropdownField<int>(
        label: 'Рік',
        disabledHint: 'Спершу виберіть рахунок',
        items: [],
        onChanged: null,
      ),
    ),
  ];
}

Future<void> _pumpGallery(WidgetTester tester, List<Sample> samples) async {
  tester.view.physicalSize = const Size(400, 3000);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [rpcProvider.overrideWithValue(standardRpc())],
      child: MaterialApp(
        theme: AppTheme.of(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final s in samples)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: SizedBox(
                      key: Key(s.name),
                      width: 300,
                      child: s.widget,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}

/// The box of the gallery sample [name].
WidgetHarness _sample(WidgetTester tester, String name) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, Key(name));

void main() {
  testWidgets('the name stands over the box, smaller than the value', (
    tester,
  ) async {
    await _pumpGallery(tester, [
      for (final s in _samples())
        if (s.name == 'string-value') s,
    ]);
    final screen = ScreenHarness(tester);
    final name = screen.first(DsFieldLabelHarness.kind);
    expect(name.paintedFontSize, closeTo(DsFontSize.caption, 0.01));
    final field = _sample(tester, 'string-value');
    final value = field.valueLineRect(lineHeight: _lineHeight)!;
    expect(
      name.paintedBottom,
      lessThanOrEqualTo(field.rect.top + DsSize.fieldLabel),
    );
    expect(value.top, greaterThan(DsSize.fieldLabel));
  });

  testWidgets('every field kind has the same height, font and value line', (
    tester,
  ) async {
    final samples = _samples();
    await _pumpGallery(tester, samples);

    final mismatches = <String>[];
    Rect? reference;
    for (final s in samples) {
      final field = _sample(tester, s.name);
      for (final size in field.fontSizes) {
        if (size != DsFontSize.body) {
          mismatches.add('${s.name}: text of ${size}px');
        }
      }
      // The name over the box is smaller.
      if (field.nameFontSize case final name?
          when (name - DsFontSize.caption).abs() > 0.01) {
        mismatches.add('${s.name}: name of ${name}px');
      }
      if (!s.singleLine) continue;
      final height = field.size.height;
      // A field with a name has the name over its box.
      final labelled =
          s.name.startsWith('bool') ||
          fieldLabelOf(fieldDecorationUnder(field.element)) != null;
      final expected = labelled
          ? DsSize.fieldLabel + DsSize.control
          : DsSize.control;
      if (height != expected) {
        mismatches.add('${s.name}: height $height, not $expected');
      }
      if (s.name.startsWith('bool')) continue;
      final value = field.valueLineRect(lineHeight: _lineHeight);
      if (value == null) continue;
      if (value.height != _lineHeight) {
        mismatches.add('${s.name}: value line ${value.height}px high');
      }
      // Without a label the value stands in the middle of the field.
      if (fieldLabelOf(fieldDecorationUnder(field.element)) == null) {
        if ((value.center.dy - height / 2).abs() > 0.5) {
          mismatches.add('${s.name}: value line at ${value.top}');
        }
        continue;
      }
      reference ??= value;
      if ((value.top - reference.top).abs() > 0.5) {
        mismatches.add(
          '${s.name}: value line at ${value.top}, not '
          '${reference.top} like the others',
        );
      }
    }
    expect(mismatches, isEmpty);
  });

  testWidgets('in-field buttons are one size and never a Tab stop', (
    tester,
  ) async {
    await _pumpGallery(tester, _samples());
    final screen = ScreenHarness(tester);
    final buttons = screen.all(DsFieldButtonHarness.kind);
    expect(buttons, isNotEmpty);
    for (final b in buttons) {
      expect(b.buttonSize, const Size.square(DsSize.fieldButton), reason: '$b');
      expect(
        b.isWrappedInExcludeFocus,
        isFalse,
        reason: 'ExcludeFocus is inside DsFieldButton, not around it',
      );
    }
    // Every IconButton inside a field comes from DsFieldButton.
    expect(
      screen.iconButtonsInFields,
      buttons.length,
      reason: 'a raw IconButton inside a field',
    );
  });

  testWidgets('dense grid variant: same text, fits the grid row', (
    tester,
  ) async {
    final samples = <Sample>[
      (
        name: 'grid-editor',
        singleLine: true,
        widget: TextField(
          controller: TextEditingController(text: '12,50'),
          decoration: DsFieldStyle.gridCellDecoration(),
        ),
      ),
      (
        name: 'grid-editor-hint',
        singleLine: true,
        widget: TextField(
          decoration: DsFieldStyle.gridCellDecoration(hint: 'ДД.ММ.РРРР'),
        ),
      ),
      (
        name: 'grid-dropdown',
        singleLine: true,
        widget: DsInlineDropdown<String>(
          value: 'a',
          items: const [DropdownMenuItem(value: 'a', child: Text('Стаття'))],
          onChanged: (_) {},
        ),
      ),
      (
        name: 'grid-display',
        singleLine: true,
        widget: Builder(
          builder: (context) =>
              Text('12,50', style: DsFieldStyle.textOf(context)),
        ),
      ),
    ];
    await _pumpGallery(tester, samples);
    for (final s in samples) {
      final field = _sample(tester, s.name);
      expect(field.fontSizes, everyElement(DsFontSize.body), reason: s.name);
      expect(
        field.size.height,
        lessThanOrEqualTo(DsSize.gridRow),
        reason: s.name,
      );
      expect(field.lineHeights, everyElement(_lineHeight), reason: s.name);
    }
  });
}
