// «Колонки» of a table: the list of the columns, from the keyboard.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/columns_dialog/columns_dialog.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../harness_core/harness.dart';
import 'columns_dialog_harness.dart';

const _columns = [
  (key: 'date', label: 'Дата', shown: true),
  (key: 'number', label: 'Внутрішній №', shown: true),
  (key: 'comment', label: 'Коментар', shown: false),
];

const _defaults = [
  (key: 'date', label: 'Дата', shown: true),
  (key: 'number', label: 'Внутрішній №', shown: true),
  (key: 'comment', label: 'Коментар', shown: true),
];

/// Opens the dialog over a page; [result] gets what it returns.
Future<ColumnsDialogHarness> _open(
  WidgetTester tester,
  void Function(ColumnsDialogResult?) result,
) async {
  tester.view.physicalSize = const Size(1200, 800);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            key: const Key('open'),
            onPressed: () async => result(
              await showColumnsDialog(
                context,
                columns: _columns,
                defaults: _defaults,
              ),
            ),
            child: const Text('Колонки'),
          ),
        ),
      ),
    ),
  );
  await ScreenHarness(tester)
      .byKey(ButtonHarness.kind, const Key('open'))
      .click();
  return ScreenHarness(tester).first(ColumnsDialogHarness.kind);
}

void main() {
  testWidgets('the title, the columns and the keys in a line over them', (
    tester,
  ) async {
    final dialog = await _open(tester, (_) {});
    expect(dialog.title, 'Колонки');
    expect(dialog.labels, ['Дата', 'Внутрішній №', 'Коментар']);
    expect(dialog.shownLabels, ['Дата', 'Внутрішній №']);
    expect(dialog.body.text, contains('Пробіл — показати чи сховати колонку'));
    expect(dialog.upButton.label, 'Вище (Ctrl+↑)');
    expect(dialog.downButton.label, 'Нижче (Ctrl+↓)');
  });

  testWidgets('Space, Ctrl+↓ and Enter give the columns back', (tester) async {
    ColumnsDialogResult? got;
    final dialog = await _open(tester, (r) => got = r);
    await dialog.down(2);
    await dialog.toggle();
    await dialog.moveUp();
    await dialog.applyByKey();
    expect(got, isNotNull);
    expect(got!.reset, isFalse);
    expect(got!.columns, [
      (key: 'date', label: 'Дата', shown: true),
      (key: 'comment', label: 'Коментар', shown: true),
      (key: 'number', label: 'Внутрішній №', shown: true),
    ]);
  });

  testWidgets('«Типові налаштування» puts the defaults in the list and says '
      'so', (tester) async {
    ColumnsDialogResult? got;
    final dialog = await _open(tester, (r) => got = r);
    await dialog.defaultsButton.click();
    expect(dialog.shownLabels, ['Дата', 'Внутрішній №', 'Коментар']);
    await dialog.applyButton.click();
    expect(got!.reset, isTrue);
    expect(got!.columns, _defaults);
  });

  testWidgets('Esc gives nothing back', (tester) async {
    var called = false;
    ColumnsDialogResult? got;
    final dialog = await _open(tester, (r) {
      called = true;
      got = r;
    });
    await dialog.toggle();
    await dialog.escape();
    expect(called, isTrue);
    expect(got, isNull);
  });
}
