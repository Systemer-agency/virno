import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/list_builder/list_builder.dart';

import '../../../harness_core/harness.dart';

/// The rows of the test list: what [ListRows.load] answers next.
class ListRows {
  ListRows(this.rows);

  /// The rows for the next load; an [error] makes it fail instead.
  List<String> rows;
  Object? error;

  /// The loads started.
  int loads = 0;

  /// Rows that come only when the test lets them ([hold]).
  Future<void>? hold;

  void Function()? _invalidate;

  /// Loads the rows again, the way «Оновити» or a change pushed by the
  /// server does; one frame, the new rows may still be on their way.
  Future<void> reload(WidgetTester tester) async {
    _invalidate?.call();
    await tester.pump();
  }

  late final provider = FutureProvider.autoDispose<List<String>>((_) async {
    loads++;
    final wait = hold;
    if (wait != null) await wait;
    final e = error;
    if (e != null) throw e;
    return rows;
  });
}

/// A screen of one [ListBuilder] of [data] (a column «Назва») with the
/// [actions] of the selected row, in a [window] (1280×700).
Future<ScreenHarness> pumpListScreen(
  WidgetTester tester,
  ListRows data, {
  List<AppAction> Function(String? selected)? actions,
  Widget? filters,
  String emptyText = 'Рядків немає',
  Size window = const Size(1280, 700),
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      child: MaterialApp(
        theme: AppTheme.of(),
        // The app's scope, which a test finger switches.
        builder: (context, child) => InputModeScope(child: child!),
        home: Scaffold(
          body: Consumer(
            builder: (context, ref, _) {
              data._invalidate = () => ref.invalidate(data.provider);
              return ListBuilder<String>(
                id: 'test.list',
                value: ref.watch(data.provider),
                onRetry: () => ref.invalidate(data.provider),
                rowKey: (r) => r,
                actions: actions,
                filters: filters,
                emptyText: emptyText,
                columns: [
                  GridColumn(id: 'name', label: 'Назва', value: (r) => r),
                ],
              );
            },
          ),
        ),
      ),
    ),
  );
  await HarnessSettle.run(tester);
  return ScreenHarness(tester);
}

/// Drives `ListBuilder`, a list screen: its action buttons above its table.
class ListBuilderHarness extends Harness {
  ListBuilderHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ListBuilderHarness>(
    'список',
    _isList,
    ListBuilderHarness.new,
  );

  static bool _isList(Widget w) => w is ListBuilder;

  /// The list's action buttons.
  ActionButtonsHarness get actions => first(ActionButtonsHarness.kind);

  /// The rows.
  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// «Таблиця / Картки» in the bar of the list.
  GridLayoutToggleHarness get layoutToggle =>
      first(GridLayoutToggleHarness.kind);

  /// The loading and the error of the rows.
  AsyncViewHarness get state => first(AsyncViewHarness.kind);

  /// The id the table keeps its sort under (`DenseTable.sortPrefsId`).
  String? get sortId => table.widgetAs<DenseTable<Object?>>().sortPrefsId;

  /// The button for action [id].
  ButtonHarness action(String id) => actions.action(id);

  /// «⋮» of the list: the red commands, and those that did not fit.
  ActionMoreButtonHarness get more => first(ActionMoreButtonHarness.kind);

  /// Whether the command [id] of «⋮» can run and, when it cannot, why; the
  /// menu is closed again.
  Future<({bool enabled, String? reason})> command(String id) async {
    final menu = await more.open();
    final state = (enabled: menu.canRun(id), reason: menu.reasonOf(id));
    await keys.escape();
    return state;
  }

  /// A click on the row with [text].
  Future<void> selectRow(String text) => table.rowWithText(text).select();

  /// One touch of a finger on the row with [text].
  Future<void> touchRow(String text) => table.rowWithText(text).touch();

  /// A long press of a finger on the row with [text]: its menu.
  Future<ActionMenuHarness> holdRow(String text) async {
    await table.rowWithText(text).touchAndHold();
    return actionMenu;
  }

  /// The right button on the row with [text]: its menu.
  Future<ActionMenuHarness> rowMenu(String text) async {
    await table.rowWithText(text).openMenu();
    return actionMenu;
  }
}
