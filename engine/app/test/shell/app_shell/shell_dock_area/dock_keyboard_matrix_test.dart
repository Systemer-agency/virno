// The keyboard between the editors of a page and a module's panel
// (`ShellDockArea`, `core/ui/editor_pause.dart`): every kind of editor × {the
// panel key in the middle of typing, then more characters; Esc back, then more
// characters; the key of the open panel; the panel going over the page and back
// beside it, then Esc}. Nothing typed is lost and nothing goes where it was not
// meant to.
//
// The rows are the metadata editors (`FieldEditor`, one file per kind in
// `core/ui/fields/field_editor/*_editor.dart`; the last test requires every
// such file to have its row here) on a test page, and the grid of a document's
// table part (a cell being typed, the cell of the cursor, the search of a
// reference cell).
//
// The widget tests run with the semantics tree on (`testWidgets`); a browser
// tab without it is checked live. The characters typed right after the panel
// key arrive as key events with their characters (the panel holds these); the
// rest go into the text field that has the focus, as the input method of the
// platform types them.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/page_back_keys/back_history.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_editors_page.dart';
import '../../../support/test_panel_module.dart';

/// The page of an editor: the test fields page (with a matrix) or the form of a
/// document with a row in its table.
enum _Page { fields, invoice }

/// One kind of editor: where it is, how the user starts typing in it, what it
/// holds, and what a character typed after Esc does to it.
class _Editor {
  const _Editor(
    this.name, {
    required this.file,
    required this.start,
    required this.read,
    required this.goOn,
    this.page = _Page.fields,
  });

  final String name;

  /// The file of the editor (`core/ui/fields/field_editor/<file>.dart`, or
  /// the grid).
  final String file;

  /// Where the editor is.
  final _Page page;

  /// The focus into the editor and the first characters typed.
  final Future<void> Function(TestApp app) start;

  /// What the editor holds now: its text, its value, its edit.
  final String Function(TestApp app) read;

  /// Back from the panel: a key typed now continues in the editor. Returns what
  /// the editor must then hold, given what it held before.
  final Future<String> Function(TestApp app, String before) goOn;
}

FieldHarness _field(TestApp app, String name) => app.screen.field(name);

TableSectionGridHarness _goods(TestApp app) => app.documentForm.table('goods');

String _cell(TestApp app, String column) {
  final g = _goods(app);
  if (!g.isEditing) return 'cell:${g.cellTextOf(0, column)}';
  return 'edit:${g.editorText}${g.isSuggesting ? '|list' : ''}';
}

/// What the text editor [name] holds after [more] is typed at its caret:
/// [before] (what was there) followed by [more]; a date or a month may add its
/// own dots.
Future<String> _typeOn(
  TestApp app,
  String name,
  String before,
  String more,
) async {
  await app.shell.keys.typeAtCaret(more);
  final now = _field(app, name).text;
  return now.startsWith(before) && now.length > before.length
      ? now
      : '$before$more';
}

final _editors = <_Editor>[
  for (final (name, kind) in const [
    ('note', 'рядок'),
    ('memo', 'багаторядкове поле'),
    ('sum', 'сума'),
    ('day', 'дата'),
    ('month', 'місяць'),
    ('accounts', 'перелік рахунків'),
  ])
    _Editor(
      'поле «$kind»',
      file: switch (name) {
        'day' => 'date_editor',
        'month' => 'period_editor',
        'accounts' => 'list_editor',
        _ => 'text_editor',
      },
      start: (app) async {
        await _field(app, name).focus();
        await app.shell.keys.typeAtCaret(name == 'month' ? '03' : '12');
      },
      read: (app) => _field(app, name).text,
      goOn: (app, before) => _typeOn(app, name, before, '1'),
    ),
  _Editor(
    'прапорець',
    file: 'bool_editor',
    start: (app) => _field(app, 'flag').focus(),
    read: (app) => '${testEditorValues['flag'] ?? false}',
    goOn: (app, before) async {
      await app.shell.keys.space();
      return 'true';
    },
  ),
  _Editor(
    'перелік',
    file: 'enum_editor',
    start: (app) => _field(app, 'mode').focus(),
    read: (app) => '${testEditorValues['mode']}',
    // Back in the list: the keyboard is in it again.
    goOn: (app, before) async =>
        _field(app, 'mode').hasFocus ? before : 'фокус не в переліку',
  ),
  _Editor(
    'поле-посилання з набраним пошуком',
    file: 'ref_editor',
    start: (app) async {
      await _field(app, 'party').focus();
      await app.shell.keys.typeAtCaret('аль');
    },
    read: (app) =>
        '${_field(app, 'party').text}'
        '${app.screen.has(RefSuggestListHarness.kind) ? '|list' : ''}',
    goOn: (app, before) async {
      await app.shell.keys.typeAtCaret('ф');
      return 'альф|list';
    },
  ),
  _Editor(
    'комірка, що редагується («Кількість»)',
    file: 'table_section_grid',
    page: _Page.invoice,
    start: (app) async {
      await _goods(app).select(0, 'qty');
      await app.shell.keys.typeKeys('1');
      await app.shell.keys.typeAtCaret('2');
    },
    read: (app) => _cell(app, 'qty'),
    goOn: (app, before) async {
      await app.shell.keys.typeAtCaret('3');
      return 'edit:123';
    },
  ),
  _Editor(
    'комірка під курсором («Ціна»)',
    file: 'table_section_grid',
    page: _Page.invoice,
    start: (app) => _goods(app).select(0, 'price'),
    read: (app) => _cell(app, 'price'),
    goOn: (app, before) async {
      await app.shell.keys.typeKeys('7');
      return 'edit:7';
    },
  ),
  _Editor(
    'пошук у комірці-посиланні («Номенклатура»)',
    file: 'table_section_grid',
    page: _Page.invoice,
    start: (app) async {
      await _goods(app).select(0, 'item');
      await app.shell.keys.typeKeys('с');
      await app.shell.keys.typeAtCaret('ті');
    },
    read: (app) => _cell(app, 'item'),
    goOn: (app, before) async {
      await app.shell.keys.typeAtCaret('л');
      return 'edit:стіл|list';
    },
  ),
  // A table part shown as a matrix (`core/ui/matrix_grid/`): the first
  // character starts the editor of the cell.
  _Editor(
    'клітинка матриці, що редагується',
    file: 'matrix_grid',
    start: (app) async {
      await _matrix(app).selectCell(testMatrixCounterparty, _matrixDay);
      await app.shell.keys.typeKeys('1');
      await app.shell.keys.typeAtCaret('2');
    },
    read: (app) {
      final grid = _matrix(app);
      return grid.isEditing
          ? 'edit:${grid.cellInput.text}'
          : 'cell:${grid.cellText(testMatrixCounterparty, _matrixDay)}';
    },
    goOn: (app, before) async {
      await app.shell.keys.typeAtCaret('3');
      return 'edit:123';
    },
  ),
];

const _matrixDay = '2026-02-03';

MatrixGridHarness _matrix(TestApp app) =>
    app.screen.first(MatrixGridHarness.kind);

Future<TestApp> _pump(WidgetTester tester, {required _Page page}) {
  testEditorValues.clear();
  testMatrixRows = testMatrixInitialRows;
  testPanelText.clear();
  final rpc = standardRpc()..onValue('doc.get', invoiceJson());
  rpc.onValue('ui.prefs.set', {'values': <String, Object?>{}});
  return pumpApp(
    tester,
    rpc,
    window: const Size(1440, 900),
    location: switch (page) {
      _Page.fields => testEditorsLocation,
      _Page.invoice => '/documents/$invoiceId',
    },
    modules: [...withTestPanel(), testEditorsModule],
  );
}

/// Ctrl+Shift+L and right after it [text], with no frame in between.
Future<void> _keyThenType(TestApp app, String text) =>
    app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, text);

void main() {
  for (final e in _editors) {
    testWidgets('${e.name}: клавіша панелі посеред вводу; Esc і ще символи; '
        'клавіша відкритої панелі', (tester) async {
      final app = await _pump(tester, page: e.page);
      await e.start(app);
      final before = e.read(app);
      // The panel key in the middle of typing, then more characters
      // immediately: all of them go to the panel, and the editor stays as it
      // was.
      await _keyThenType(app, 'ab');
      expect(testPanelText.text, 'ab', reason: 'у панелі');
      expect(app.shell.docks.panelHasFocus, isTrue);
      expect(e.read(app), before, reason: 'редактор після клавіші');
      // Esc: the editor is as it was, and further typing continues in it.
      await app.shell.keys.escape();
      expect(app.shell.docks.panelHasFocus, isFalse);
      expect(e.read(app), before, reason: 'редактор після Esc');
      final next = await e.goOn(app, before);
      expect(e.read(app), next, reason: 'ще символи після Esc');
      expect(testPanelText.text, 'ab', reason: 'панель не змінилась');
      // The key of the open panel from the editor: the characters typed after
      // it also go to the panel, and the editor stays as it is.
      await _keyThenType(app, 'cd');
      expect(testPanelText.text, 'abcd', reason: 'у відкритій панелі');
      expect(e.read(app), next, reason: 'редактор після другої клавіші');
    });

    testWidgets('${e.name}: панель над сторінкою й знову біля; Esc', (
      tester,
    ) async {
      final platform = BackHistory.current;
      final history = _FakeHistory();
      BackHistory.current = history;
      addTearDown(() => BackHistory.current = platform);
      final app = await _pump(tester, page: e.page);
      await e.start(app);
      final before = e.read(app);
      await _keyThenType(app, 'ab');
      // Narrower than 1126: over the page, with an entry of the history.
      tester.view.physicalSize = const Size(1000, 900);
      await tester.pumpAndSettle();
      expect(app.shell.docks.isOverlay, isTrue);
      expect(app.shell.docks.panelHasFocus, isTrue);
      expect(testPanelText.text, 'ab');
      // Wider again: the panel is beside the page, takes its history entry
      // back, and the router is notified.
      tester.view.physicalSize = const Size(1440, 900);
      await tester.pumpAndSettle();
      expect(history.backs, 1);
      await app.shell.docks.browserBack(history.pushed.single);
      await tester.pump(const Duration(milliseconds: 700));
      await tester.pumpAndSettle();
      expect(app.shell.docks.isOverlay, isFalse);
      expect(app.shell.docks.panelHasFocus, isTrue);
      expect(testPanelText.text, 'ab');
      // The panel's field has the focus back; although it selects all on focus
      // on the desktop and the web, the next character goes after «ab».
      await app.shell.keys.typeAtCaret('Z');
      expect(testPanelText.text, 'abZ', reason: 'набране в панелі');
      await app.shell.keys.escape();
      expect(app.shell.docks.panelHasFocus, isFalse);
      expect(e.read(app), before, reason: 'редактор після Esc');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
  }

  testWidgets('С3: «12» у «Кількість», клавіша панелі й «34» без пауз — «12» '
      'лишається в комірці (у редагуванні), «34» у панелі', (tester) async {
    final app = await _pump(tester, page: _Page.invoice);
    await _goods(app).select(0, 'qty');
    await app.shell.docks.typeThenKeyThenType(
      '12',
      LogicalKeyboardKey.keyL,
      '34',
    );
    expect(testPanelText.text, '34');
    expect(_cell(app, 'qty'), 'edit:12');
    await app.shell.keys.escape();
    expect(_cell(app, 'qty'), 'edit:12');
    await app.shell.keys.typeAtCaret('5');
    expect(_cell(app, 'qty'), 'edit:125');
  });

  testWidgets('a click on another field: the paused editor does what the '
      'loss of the focus does (the search of a reference closes)', (
    tester,
  ) async {
    final app = await _pump(tester, page: _Page.fields);
    await _field(app, 'party').focus();
    await app.shell.keys.typeAtCaret('аль');
    await _keyThenType(app, 'x');
    expect(app.screen.has(RefSuggestListHarness.kind), isTrue);
    await _field(app, 'note').tap();
    expect(app.screen.has(RefSuggestListHarness.kind), isFalse);
    expect(_field(app, 'party').text, '');
  });

  // The guard saw the editors of the metadata only; the grid of a matrix
  // commits what is typed too.
  test('every editor of the program has its row in the matrix: each editor '
      'of the metadata, and each file of lib/ with a text field that commits '
      'what is typed or steps aside for the panel', () {
    final dart = [
      for (final f in Directory('lib').listSync(recursive: true))
        if (f is File && f.path.endsWith('.dart')) f,
    ];
    String name(File f) => f.uri.pathSegments.last.replaceAll('.dart', '');
    final metadata = [
      for (final f in dart)
        if (f.path.contains('/core/ui/fields/field_editor/') &&
            f.path.endsWith('_editor.dart') &&
            !f.path.endsWith('/field_editor.dart'))
          name(f),
    ];
    // A text field (including the shared cell editor of the grids,
    // `GridCellEditor`, a text field in its own file) with a commit of what is
    // typed (`_commit`, `_commitEdit`, `commit: true` …), or a registration
    // with the editor pause: what a panel taking the keyboard may break.
    final textField = RegExp(
      r'\b(TextField|TextFormField|EditableText|GridCellEditor)\(',
    );
    final commits = RegExp(r'[cC]ommit[A-Za-z]*\(|PausableEditor|EditorPause');
    final committing = [
      for (final f in dart)
        if (!f.path.endsWith('/editor_pause.dart') &&
            !f.path.contains('/shell/app_shell/shell_dock_area/'))
          if (f.readAsStringSync() case final src
              when textField.hasMatch(src) && commits.hasMatch(src))
            name(f),
    ];
    final covered = {for (final e in _editors) e.file};
    expect(metadata, isNotEmpty);
    expect(committing, containsAll(['matrix_grid', 'table_section_grid']));
    expect(
      {...metadata, ...committing}.where((f) => !covered.contains(f)),
      isEmpty,
      reason: 'a new editor needs its row in the matrix',
    );
  });
}

class _FakeHistory extends BackHistory {
  final pushed = <RouteInformation>[];
  int backs = 0;

  @override
  bool get browser => true;

  @override
  void push(RouteInformation entry) => pushed.add(entry);

  @override
  void back() => backs++;
}
