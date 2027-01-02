import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../providers.dart';
import '../../storage/key_value_store.dart';
import '../../ui_prefs.dart';
import '../async_view/async_view.dart';
import '../ds/ds.dart';
import '../grid_sort.dart';
import '../input_mode/finger_long_press/finger_long_press.dart';
import '../input_mode/menu_click/menu_click.dart';
import '../input_mode/finger_tap/finger_tap.dart';
import '../input_mode/input_mode.dart';
import '../overflow_text/overflow_text.dart';
import '../actions/action_menu/action_menu.dart';
import '../actions/app_commands.dart';
import '../columns_dialog/columns_dialog.dart';
import '../table_selection/table_selection.dart';
import 'column_view.dart';

export '../grid_sort.dart' show GridSort, GridSortKey, compareUk;
export '../ds/ds.dart' show GridLayout, GridLayoutChoice, RowCardPlace;
export 'column_view.dart' show ColumnChoice, ColumnView;

/// What a [DenseTable] column holds. The role sets the column's size, so a
/// feature never sets a column width in pixels: a measured role takes its width
/// from its texts, and the remaining room goes to the text columns
/// (`test/architecture/grid_style_test.dart`). The rule «сума ніколи не
/// обрізається» lives in this one place: a number, a date, a code or a state is
/// as wide as its widest value and its label in two lines
/// ([GridStyle.labelWidth]).
enum ColumnRole {
  /// Text: a description, a comment, an organization, an address. Shares the
  /// width the measured columns leave ([GridColumn.flex]) and is never narrower
  /// than its label in two lines or [DsGrid.textColumnMinWidth]. A long value
  /// is cut with «…»; hovering and the row card show it in full.
  text,

  /// Text that identifies a row: the individual, the item, the counterparty,
  /// the kind of a document, the action and the object of a change. Shares the
  /// remaining width like [text], but is never narrower than its widest value,
  /// capped at its readable words ([GridColumn.sample], else
  /// [DsGrid.readableName]). A narrow window cuts the other text columns first,
  /// and a longer value ends with «…» («Бондарен…» in «Працівник» at
  /// 1920×1080).
  name,

  /// A number: an amount, a quantity, a rate, a count, a share. Right-aligned
  /// with tabular figures; as wide as its widest value and never cut with «…».
  amount,

  /// A date, a moment or a period («31.12.2026», «Березень 2026»): as wide
  /// as its widest value.
  date,

  /// A code or a short word: the number of a document, an account, the
  /// code of an item, «так» / «ні», a kind in one word: as wide as its
  /// widest value.
  code,

  /// A state drawn as a badge or a pill (`StatusBadge`, `StatusPill`): as wide
  /// as its widest value with the icon and the padding around it.
  status,

  /// A mark: an icon, a check box, a small button. It is as wide as a control.
  mark;

  /// The width of the column comes from its texts.
  bool get measured => !words && this != mark;

  /// The column shares the width the measured columns leave.
  bool get words => this == text || this == name;
}

/// Column of a [DenseTable].
class GridColumn<T> {
  const GridColumn({
    required this.id,
    required this.label,
    required this.value,
    this.role = ColumnRole.text,
    this.builder,
    this.picture,
    this.flex = 1,
    this.sortable = true,
    this.sortValue,
    this.sortKey,
    this.tooltip,
    this.title,
    this.hiddenByDefault = false,
    this.sample,
    this.strong = false,
    RowCardPlace? card,
    bool? essential,
  }) : assert(
         role != ColumnRole.text || sample == null,
         'a column of words keeps readable words as ColumnRole.name',
       ),
       _essential = essential,
       card = card ?? (essential == true ? RowCardPlace.auto : null);

  /// What the column holds; it sizes the column ([ColumnRole]).
  final ColumnRole role;

  /// The widest value the column must hold in addition to the values in its
  /// rows, so that a column of a list loaded by pages, or of a table filled
  /// while the user types, keeps its width (a sum of «1 000 000 000,00» for
  /// amounts of a document). In a column that identifies a row
  /// ([ColumnRole.name]), it is the text that stays readable in a narrow window
  /// («Реалізація товарів» for the kind of a document; `null` means
  /// [DsGrid.readableName]). Elsewhere `null` means the values of the rows
  /// alone. A plain text column ([ColumnRole.text]) has none: it gives way
  /// first.
  final String? sample;

  /// The [builder] of the column writes some values in bold (a delay in days):
  /// a measured column is wide enough for them.
  final bool strong;

  /// In a table whose columns the user chooses ([DenseTable.columnsPrefsId]),
  /// this column stays hidden until the user shows it in «Колонки…» («Змінив»
  /// in a journal). Other tables show it.
  final bool hiddenByDefault;

  /// The column's key in the user's column choice ([DenseTable.columnsPrefsId],
  /// `ColumnView`): its [id]. Each key names one column.
  String get key => id;

  /// The place of the column in the collapsed card of a row (the cards layout).
  /// With `null` the engine places it by the rule of [cardSpecOf]. An explicit
  /// place is `title` (the number and the date of a document or the name of an
  /// item), `amount`, `detail` or `state`; [RowCardPlace.auto] marks a column
  /// the row is read by and lets the rule place it; [RowCardPlace.hidden] never
  /// puts it on the collapsed card. The screen that builds its columns from the
  /// metadata sets it (`catalogColumns`).
  ///
  /// The same columns stay in view in a table wider than its space
  /// ([essential]): `essential: true` is a card column that the rule places
  /// ([RowCardPlace.auto]).
  final RowCardPlace? card;

  /// Whether the column stays in view when the table is wider than the space it
  /// has (a tablet held upright, a phone). The essential columns of such a
  /// table come first, in their order, and the rest follow them behind the
  /// horizontal scroll. These are the date, the number, the name or
  /// counterparty and the amount of a row. A table that fits keeps the order of
  /// [DenseTable.columns], and so does a table without essential columns.
  ///
  /// The columns a collapsed card shows ([card]) are the ones a narrow table
  /// keeps in view, unless `essential: false` says that a column of the card
  /// has no room there (the kind of a document, which would push its amount
  /// past the edge).
  bool get essential =>
      _essential ?? (card != null && card != RowCardPlace.hidden);
  final bool? _essential;

  /// The column's stable name: the key of its field («amount», «counterparty»),
  /// never derived from its position. In the semantics tree its cell in the row
  /// at display position `p` is `grid:<table>/<p>/<id>`, so a script reads one
  /// value by its row and column. The user's column choice and the column
  /// widths are stored under this name.
  final String id;

  final String label;

  /// Text of the cell (also used for tooltips, sorting and CSV-like copy).
  final String Function(T row) value;

  /// Optional custom cell widget.
  final Widget Function(BuildContext context, T row)? builder;

  /// The picture before the text of the cell (the section a document belongs
  /// to). It repeats what the text says, so a screen reader skips it.
  final GlassIconData? Function(T row)? picture;

  /// The side of the [picture] and its room before the text.
  static const double pictureSize = 24;
  static const double _pictureRoom = pictureSize + DsSpace.md;

  /// The share of a column of words ([ColumnRole.words]) in the width the
  /// measured columns leave (a name over a comment: 3 to 1). Not a size.
  final int flex;

  /// Right-aligned with tabular figures: a [ColumnRole.amount].
  bool get numeric => role == ColumnRole.amount;

  /// `false` for columns that make no sense to sort (icons, buttons).
  final bool sortable;

  /// Client-side sort value. By default the column sorts by [value]: as
  /// numbers when every non-empty value is a number, as dates when every
  /// one is a date (`dd.MM.yyyy`), otherwise as Ukrainian text. Empty
  /// values (`null`, `''`) always go last.
  final Comparable<Object?>? Function(T row)? sortValue;

  /// The server's `orderBy` field. With [DenseTable.onSortChanged] only
  /// columns that have it are sortable; with client sorting it is the key
  /// of the column in [GridSort] (default: [label]).
  final String? sortKey;

  /// Full text of the cell shown on hover; by default the tooltip appears
  /// only when [value] does not fit the column.
  final String Function(T row)? tooltip;

  /// Name of a column without a [label] (an icon column) in the sort menu
  /// (Ctrl+F6) and in the header tooltip, e.g. «Стан».
  final String? title;

  /// The cell text of [row] ([value]) for code that does not know [T] (a test
  /// harness that reads every row of a list).
  String textOf(Object? row) => value(row as T);

  /// Name of the column for the sort menu and tooltips.
  String get displayName => label.isNotEmpty ? label : (title ?? 'Позначка');

  String get _clientKey => sortKey ?? label;
}

/// Computes column widths: fixed ones first, then the others share the
/// remaining width by flex. A flexible column whose share is below its
/// `minWidth` gets that minimum, and the rest is shared again among the others.
/// The table therefore overflows (and scrolls horizontally) only when the
/// minimums themselves do not fit, not because a short share was raised to its
/// minimum while the long ones kept theirs (that would cut «Вид документа» and
/// «Контрагент» of a journal to a few letters at 1280×700). All grids use this
/// rule: lists, document tables and reports.
List<double> layoutColumns(
  List<({double? width, int flex, double minWidth})> cols,
  double available,
) {
  final widths = [for (final c in cols) c.width];
  var free = [
    for (var i = 0; i < cols.length; i++)
      if (cols[i].width == null) i,
  ];
  while (free.isNotEmpty) {
    final used = widths.fold<double>(0, (s, w) => s + (w ?? 0));
    final remaining = available - used;
    final flexSum = free.fold<int>(0, (s, i) => s + cols[i].flex);
    final short = [
      for (final i in free)
        if (flexSum == 0 ||
            remaining * cols[i].flex / flexSum < cols[i].minWidth)
          i,
    ];
    if (short.isEmpty) {
      for (final i in free) {
        widths[i] = remaining * cols[i].flex / flexSum;
      }
      break;
    }
    for (final i in short) {
      widths[i] = cols[i].minWidth;
    }
    free = [
      for (final i in free)
        if (!short.contains(i)) i,
    ];
  }
  return [for (final w in widths) w ?? 0];
}

/// [widths] that fit [available] exactly when they are over it by no more than
/// [slack]: the space of a grid may end in a part of a pixel (a card that takes
/// a share of the page), and the least widths of its columns, whole pixels, then
/// come out a part of a pixel wider. The widest column gives up the difference;
/// a table wider than that keeps its widths and scrolls.
List<double> trimSlack(List<double> widths, double available, double slack) {
  final over = widths.fold<double>(0, (a, b) => a + b) - available;
  if (over <= 0 || over > slack || widths.isEmpty) return widths;
  final widest = widths.indexOf(widths.reduce(math.max));
  return [for (final (i, w) in widths.indexed) i == widest ? w - over : w];
}

/// [cols] widened toward [oneLine], the widths of their labels on one line,
/// while the table has room: a measured column by its width, a text column by
/// its minimum width. The room that the fixed widths and the minimums of the
/// stretching columns leave in [available] goes to the labels first, in column
/// order, and the rest to the stretching columns. A one-line header keeps one
/// more table row in view than a two-line one (a document at 1280×700,
/// `DsForm.tableBudgetRows`). A narrow window keeps the labels in two lines,
/// never cut.
List<({double? width, int flex, double minWidth})> widenToLabels(
  List<({double? width, int flex, double minWidth})> cols,
  List<double> oneLine,
  double available,
) {
  var spare = available;
  for (final c in cols) {
    spare -= c.width ?? c.minWidth;
  }
  if (spare <= 0) return cols;
  return [
    for (var i = 0; i < cols.length; i++)
      if (cols[i].width case final w? when i < oneLine.length && oneLine[i] > w)
        () {
          final grow = math.min(oneLine[i] - w, spare);
          spare -= grow;
          return (width: w + grow, flex: cols[i].flex, minWidth: w + grow);
        }()
      // A column of words keeps its label in one line too while the room
      // allows: its least width grows to it (its share may be wider).
      else if (cols[i].width == null &&
          i < oneLine.length &&
          oneLine[i] > cols[i].minWidth)
        () {
          final grow = math.min(oneLine[i] - cols[i].minWidth, spare);
          spare -= grow;
          return (
            width: null,
            flex: cols[i].flex,
            minWidth: cols[i].minWidth + grow,
          );
        }()
      else
        cols[i],
  ];
}

/// [cols] in which the measured columns that are empty in every row give up
/// room first. When the widths and minimum widths of [cols] do not fit
/// [available], a column with a [floors] entry (a number, date or code that no
/// row has, kept as wide as its sample) narrows toward that floor (its label in
/// two lines), in proportion to what it can give up. This happens before a text
/// column is cut to its minimum width or the table scrolls sideways («Премія за
/// період з» of an accrual gives its room to «Працівник»). A table that fits
/// keeps [cols].
List<({double? width, int flex, double minWidth})> giveEmptyRoom(
  List<({double? width, int flex, double minWidth})> cols,
  List<double?> floors,
  double available,
) {
  var need = -available;
  var can = 0.0;
  for (var i = 0; i < cols.length; i++) {
    final w = cols[i].width ?? cols[i].minWidth;
    need += w;
    final f = i < floors.length ? floors[i] : null;
    if (f != null && f < w) can += w - f;
  }
  if (need <= 0 || can <= 0) return cols;
  final share = math.min(1.0, need / can);
  return [
    for (var i = 0; i < cols.length; i++)
      if (i < floors.length && floors[i] != null)
        () {
          final c = cols[i];
          final w = c.width ?? c.minWidth;
          final f = floors[i]!;
          if (f >= w) return c;
          final now = w - (w - f) * share;
          return c.width == null
              ? (width: null, flex: c.flex, minWidth: now)
              : (width: now, flex: c.flex, minWidth: now);
        }()
      else
        cols[i],
  ];
}

/// The widths of [cols] in a grid that reserves [gutter] px right of the last
/// column (for the switch «Таблиця / Картки»): the columns share
/// `available - gutter` ([layoutColumns]), so a fixed-width column keeps its
/// width. When they fit only without that space, because the minimums of the
/// stretching columns leave less than [gutter], the stretching columns shrink
/// below their minimums to make room, in proportion to their widths (if there
/// are none, the widest column does). So a table that fits without the switch
/// does not start to scroll sideways because of it (Дія Сіті at 1440×900, the
/// registry of tax invoices at 1280×700). The columns of [names]
/// ([ColumnRole.name]) keep their words while the other stretching columns can
/// make the room with a quarter of their widths («Працівник» of an accrual on a
/// page of 1844 px). No column is cut under its least width ([labels]: of its
/// label, or of the numbers it shows): what the stretching ones cannot give comes
/// from the widest of the rest.
List<double> layoutColumnsWithGutter(
  List<({double? width, int flex, double minWidth})> cols,
  double available,
  double gutter, {
  Set<int> names = const {},
  Map<int, double> labels = const {},
}) {
  final place = math.max(0.0, available - gutter);
  final widths = layoutColumns(cols, place);
  final total = widths.fold<double>(0, (a, b) => a + b);
  if (gutter <= 0 || total <= place) return widths;
  final full = layoutColumns(cols, available);
  final fullTotal = full.fold<double>(0, (a, b) => a + b);
  if (fullTotal > available) return widths; // too wide either way: scroll
  final excess = fullTotal - place;
  final stretching = [
    for (var i = 0; i < cols.length; i++)
      if (cols[i].width == null) i,
  ];
  var widest = 0;
  for (var i = 1; i < full.length; i++) {
    if (full[i] > full[widest]) widest = i;
  }
  final givers = stretching.isNotEmpty ? stretching : [widest];
  double sum(Iterable<int> of) => of.fold<double>(0, (a, i) => a + full[i]);
  if (sum(givers) <= excess) return widths;
  // What each column can give without cutting its label ([labels]).
  final room = [
    for (var i = 0; i < full.length; i++)
      math.max(0.0, full[i] - (labels[i] ?? 0)),
  ];
  double spare(Iterable<int> of) => of.fold<double>(0, (a, i) => a + room[i]);
  final kept = [...givers.where(names.contains)];
  final first = [...givers.where((i) => !names.contains(i))];
  final fromGivers = math.min(excess, spare(givers));
  final fromFirst = kept.isEmpty
      ? fromGivers
      : math.min(fromGivers, math.min(spare(first), sum(first) * _gutterShare));
  double share(int i, double taken, List<int> of) =>
      taken <= 0 ? 0 : taken * room[i] / spare(of);
  final given = [
    for (var i = 0; i < full.length; i++)
      if (first.contains(i))
        full[i] - share(i, fromFirst, first)
      else if (kept.contains(i))
        full[i] - share(i, fromGivers - fromFirst, kept)
      else
        full[i],
  ];
  // What the words cannot give comes from the widest of the other columns (a
  // long code).
  final rest = excess - fromGivers;
  if (rest <= 0) return given;
  int? other;
  for (var i = 0; i < full.length; i++) {
    if (givers.contains(i) || room[i] < rest) continue;
    if (other == null || full[i] > full[other]) other = i;
  }
  if (other == null) return widths;
  given[other] -= rest;
  return given;
}

/// The share of its width that a column of text gives up for the switch
/// «Таблиця / Картки» before a column of names gives up any
/// ([layoutColumnsWithGutter]).
const _gutterShare = 0.25;

/// [columns] with the essential ones ([GridColumn.essential]) first, each group
/// in its original order, so that a table wider than its space keeps them in
/// view (otherwise «Сума» of the journal is behind the right edge at 820 px).
/// Returns [columns] itself when none is essential or the order does not
/// change.
List<GridColumn<T>> essentialFirst<T>(List<GridColumn<T>> columns) {
  final first = [
    for (final c in columns)
      if (c.essential) c,
  ];
  if (first.isEmpty || first.length == columns.length) return columns;
  final ordered = [
    ...first,
    for (final c in columns)
      if (!c.essential) c,
  ];
  for (var i = 0; i < columns.length; i++) {
    if (!identical(ordered[i], columns[i])) return ordered;
  }
  return columns;
}

/// Whether [c] is an icon column (a column without a label, drawn by its
/// builder, such as the state of a document or the icon of an item). The card
/// shows it as the state of the row.
bool _isIconColumn<T>(GridColumn<T> c) => c.label.isEmpty && c.builder != null;

/// What the collapsed card of a [DenseTable] row shows, derived from its
/// columns alone, with no code specific to a document, a catalog or a column:
/// * an explicit [GridColumn.card] place wins;
/// * an icon column is the state of the row;
/// * a numeric column is an amount, and the last one is on the right;
/// * the essential text columns ([GridColumn.essential]) name the row: the
///   first two of them, if no column is placed in the title (the number and the
///   date of a document); the other essential ones come first on the second
///   line (the counterparty);
/// * otherwise the rule of [RowCardSpec.of] applies: the first text column is
///   the title, the next ones form the second line.
RowCardSpec cardSpecOf<T>(List<GridColumn<T>> columns) {
  final titled = columns.any((c) => c.card == RowCardPlace.title);
  var titles = 0;
  return RowCardSpec.of([
    for (final c in columns)
      () {
        final icon = _isIconColumn(c);
        final place = switch (c.card) {
          null || RowCardPlace.auto when icon => RowCardPlace.state,
          null => RowCardPlace.auto,
          final p => p,
        };
        final names =
            !titled &&
            place == RowCardPlace.auto &&
            c.card == RowCardPlace.auto &&
            !c.numeric &&
            titles < RowCardSpec.maxTitle;
        if (names) titles++;
        return RowCardColumn(
          label: c.displayName,
          id: c.id,
          kind: c.numeric ? RowCardKind.money : RowCardKind.text,
          title: names,
          summary: c.card == RowCardPlace.auto,
          place: place,
        );
      }(),
  ]);
}

/// Keyboard-first dense list grid.
///
/// ↑/↓/PgUp/PgDn/Home/End move the selection; Enter or F2 activates the
/// selected row (as does a double click). Additional keys (Ins, Delete…) are
/// delegated to [onKey].
///
/// **Touch** (`InputModeScope`). With the mouse, a click selects a row, a
/// double click activates it and the right button opens [onContextMenu]. In the
/// touch mode, one touch selects and activates the row (opens a document), and
/// a long press selects it and opens [onContextMenu]. The tooltips of the cells
/// and headers are for the mouse only: in the touch mode they are off, so a
/// long press opens the row menu, not a tooltip.
///
/// **Sorting**. A click on a header sorts ascending, the second click
/// descending, the third removes the column from the sort; Ctrl+F6 (or Alt+F6)
/// opens «Сортувати за…».
/// - Without [onSortChanged] the table sorts [rows] itself (client mode): this
///   is the default for every table whose data is loaded in full. The sort has
///   up to [GridSort.maxKeys] keys, as in a spreadsheet: a click on another
///   column sorts by it, and the rows equal in it keep the order they had (the
///   old keys follow); Shift+click (Shift with a choice in the menu) adds the
///   column as the next key. With more than one key every sorted header shows
///   the number of its key by the arrow ([GridSort] has the rules).
/// - With [onSortChanged] (server mode) the table only shows [sort] and reports
///   the new one; the page reloads the rows in that order. Only columns with
///   [GridColumn.sortKey] are sortable then, by one key: the server sorts by
///   one field ([GridSort.single]).
///
/// With [sortPrefsId] the sort is kept in `ui.prefs` as `sort.<id>` (client
/// mode also restores it; a server-mode page reads it with [readGridSort]
/// before its first load).
///
/// Indices in [onActivate], [onSelectionChanged], [onKey],
/// [DenseTableState.selected] and [DenseTableState.select] are always indices
/// into [rows], whatever the displayed order: when the order changes, the
/// selection follows the row, not the position.
///
/// **Cards** ([layout]): a mode of the same table, not a separate one. The
/// rows, columns, selection, sort, keys and gestures stay, and a row is drawn
/// as a collapsed [RowCard] ([cardSpecOf]: the title, the amount on the right,
/// the second line, the state). [GridLayout.auto] shows cards in a phone window
/// for a table that opens its rows ([onActivate]: a journal, a list, a picker)
/// and a table otherwise; the user's choice ([layoutChoice], kept on the device
/// under the id of the table) wins. A bar above the cards has «Сортувати за…»
/// (the menu of Ctrl+F6). For a table that can be cards
/// ([DenseTableState.switchable]), the switch «Таблиця / Картки»
/// ([GridLayoutToggle]) is in one place on every screen: at the end of that bar
/// and, in the table, in the right corner of the column header. In the table it
/// has its own space right of the last column ([DenseTableState.layoutGutter]):
/// the columns share the rest, and the switch takes no column's width.
///
/// **After a save**. A page that returns from the form of a row (a document
/// saved or posted, an item created) calls [DenseTableState.reveal]: the row is
/// selected, glides into view ([DsDuration.scroll]) once the page is back on
/// the screen, and briefly carries the «just changed» mark: the theme's accent,
/// which appears immediately, holds and fades slowly ([DsDuration.highlightIn],
/// [DsDuration.highlightHold], [DsDuration.highlightFade]). The mark follows
/// the row by its [rowKey], not its position, so it stays on the row when a
/// reload moves it. With «less motion» the row is in view immediately and the
/// mark appears and disappears without a fade.
///
/// **Scrolling.** A cursor move of more than one row (PgUp, PgDn, Home, End)
/// and ← → of a wide table glide ([DsDuration.scroll]); a one-row step and the
/// repeats of a held key follow the key immediately, so a held ↓ or PgDn never
/// lags. A position restored by the program (new rows arrived, the order or
/// layout changed, [DenseTableState.select]) is applied immediately.
///
/// **Reloading.** [reloading] draws a thin line under the header (over the card
/// bar): the rows on the screen are being reloaded (`skipLoadingOnReload` keeps
/// them), and the line takes no room.
class DenseTable<T> extends StatefulWidget {
  const DenseTable({
    super.key,
    required this.columns,
    required this.rows,
    this.onActivate,
    this.onSelectionChanged,
    this.onKey,
    this.rowTextStyle,
    this.initialSelected = 0,
    this.autofocus = false,
    this.focusNode,
    this.headerTakesKeyboard = true,
    this.emptyText = 'Немає даних',
    this.emptyChild,
    this.footer,
    this.sort,
    this.onSortChanged,
    this.sortPrefsId,
    this.rowKey,
    this.maxVisibleRows,
    this.semanticsId,
    this.onContextMenu,
    this.layout = GridLayout.auto,
    this.layoutChoice,
    this.fixedLayout = false,
    this.reloading = false,
    this.columnsPrefsId,
  });

  /// The columns the table may show, in their default order. With
  /// [columnsPrefsId] the user chooses which of them show and in what order.
  final List<GridColumn<T>> columns;
  final List<T> rows;
  final void Function(int index, T row)? onActivate;
  final void Function(int index, T row)? onSelectionChanged;

  /// The menu of row [index] at [position] (global), opened with the right
  /// mouse button or a long finger press after the row is selected. The page
  /// shows the row's commands (`showActionMenu`) followed by [copy]: «Копіювати
  /// в буфер», «Копіювати з заголовками», «Копіювати рядок» and «Копіювати
  /// таблицю» of the table (`tableCopyEntries`). Without this callback the
  /// table shows only the copy entries.
  final void Function(
    int index,
    T row,
    Offset position,
    List<ActionMenuEntry> copy,
  )?
  onContextMenu;

  /// Extra key handling; receives the selected index (or -1 when empty).
  final KeyEventResult Function(KeyEvent event, int selected)? onKey;
  final TextStyle? Function(BuildContext context, T row)? rowTextStyle;
  final int initialSelected;
  final bool autofocus;
  final FocusNode? focusNode;

  /// Whether a click on the header (a sort, resizing a column) moves the
  /// keyboard into the table, as a click on a row does. `false` for a list
  /// whose keyboard lives in a search field above it (a picker: ↑ ↓, Enter,
  /// typing and Backspace act on the list from there, and the click returns the
  /// keyboard to that field).
  final bool headerTakesKeyboard;
  final String emptyText;

  /// Shown instead of [emptyText] when there are no rows (a text with an
  /// action, e.g. «Створити» in a picker).
  final Widget? emptyChild;

  /// Optional widget pinned below the rows: a [GridFooter] with totals or a
  /// «Завантажити ще» button. It spans the visible width: a table wider than
  /// its space scrolls its columns, never its footer.
  final Widget? footer;

  /// Sizes the table by its rows instead of filling the parent: the header, up
  /// to [maxVisibleRows] rows (more scroll inside) and the [footer]. An empty
  /// table keeps [DsGrid.emptyStateRows] rows for its empty state. Meant for a
  /// table inside a scrolling page or a dashboard panel; pass the number of
  /// rows to show them all.
  final int? maxVisibleRows;

  /// How many rows of a table (header included) fit in [height], at least one.
  /// For a table that shows only what fits and never scrolls inside a scrolling
  /// page («Нещодавні» of a section). Room for the horizontal scroll thumb
  /// ([DsGrid.thumbPlace]) is reserved, because it is not yet known whether the
  /// columns fit.
  static int rowsIn(double height, DsGridSize size) => math.max(
    1,
    ((height - size.header - DsGrid.thumbPlace) / size.row).floor(),
  );

  /// Current sort: in server mode the order of [rows]; in client mode the
  /// initial sort (used when nothing is stored under [sortPrefsId]).
  final GridSort? sort;

  /// Server mode: called with the new sort (or `null` for the default
  /// order); the page reloads [rows].
  final ValueChanged<GridSort?>? onSortChanged;

  /// Key of the stored sort: `sort.<sortPrefsId>` in `ui.prefs`. Requires a
  /// `ProviderScope` above the table.
  final String? sortPrefsId;

  /// Identity of a row, to keep the selection on the same row when a
  /// server-sorted page reloads [rows] in another order (default: `==`).
  final Object? Function(T row)? rowKey;

  /// The id of the table in the semantics tree when it has no [sortPrefsId]:
  /// the table is `grid:<id>`, its row at display position `p` is
  /// `grid:<id>/<p>`, and the cell of a column with a [GridColumn.id] is
  /// `grid:<id>/<p>/<column>`. [sortPrefsId] serves as the id when set; without
  /// either, the table has no identifier.
  final String? semanticsId;

  /// The default row layout ([GridLayout.auto]: cards in a phone window if the
  /// table opens its rows). A user's choice saved for the table overrides it.
  final GridLayout layout;

  /// The layout chosen for this table, when the host shares it (and lays itself
  /// out by it); `null` if the table keeps its own under its id. The switch
  /// «Таблиця / Картки» belongs to the table either way.
  final GridLayoutChoice? layoutChoice;

  /// The rows are always drawn as [layout] (`auto` resolved by the window
  /// width), regardless of the user's choice for other tables: no switch
  /// «Таблиця / Картки» and no «Сортувати» bar over the cards. For a short list
  /// in a fixed order inside a page that scrolls, with [maxVisibleRows]: just
  /// the cards, at their own height, so a finger on them scrolls the page
  /// («Нещодавні» on a phone).
  final bool fixedLayout;

  /// The rows on the screen are being reloaded; a quiet line under the header
  /// shows it ([BusyBar] with `fade`).
  final bool reloading;

  /// Lets the user choose the columns of this table («Змінити форму» of BAS):
  /// which of [columns] show and in what order, kept in `ui.prefs` as
  /// `view.<id>` (per user, on every device; `ColumnView`). The header menu
  /// (right button), the row menu and Shift+F10 offer «Колонки…»
  /// ([ColumnsDialog]) and «Типові налаштування», which restores the order of
  /// [columns], their widths and the set of columns not
  /// [GridColumn.hiddenByDefault]. The widths the user drags are kept under the
  /// same id unless [sortPrefsId] keeps them. Phone cards show the row card,
  /// not the chosen columns. Every column has its own [GridColumn.key]. `null`
  /// means the columns are [columns], as given.
  final String? columnsPrefsId;

  String? get _gridId => switch (sortPrefsId ?? semanticsId) {
    null => null,
    // A full `grid:…` is taken as it is.
    final id when id.startsWith('grid:') => id,
    final id => 'grid:$id',
  };

  @override
  State<DenseTable<T>> createState() => DenseTableState<T>();
}

/// Reads a table's stored sort ([DenseTable.sortPrefsId]), for a server-sorted
/// page that needs it before the first load.
GridSort? readGridSort(WidgetRef ref, String sortPrefsId) => GridSort.fromJson(
  ref.read(layoutPrefsProvider.notifier).get(UiPrefKeys.sort(sortPrefsId)),
);

class DenseTableState<T> extends State<DenseTable<T>>
    with SingleTickerProviderStateMixin {
  final _scroll = ScrollController();
  final _hScroll = ScrollController();
  FocusNode? _ownFocus;
  late int _selected = widget.initialSelected;

  /// Client mode: the active sort.
  GridSort? _clientSort;

  /// Display order (indices into rows); `null` if the rows show as given.
  List<int>? _order;

  /// Inverse of [_order]: display position of each row.
  List<int>? _pos;
  Object? _orderRows;
  int _orderLength = -1;
  GridSort? _orderSort;

  /// Server mode: the row to select again after the reload.
  Object? _pendingKey;
  bool _hasPending = false;

  FocusNode get focusNode =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'DenseTable'));

  GridLayoutChoice? _ownChoice;

  /// The layout chosen for the table: the host's ([DenseTable.layoutChoice]) or
  /// the table's own, kept on the device under its id.
  GridLayoutChoice get layoutChoice =>
      widget.layoutChoice ??
      (_ownChoice ??= GridLayoutChoice(
        prefsId: switch (widget.sortPrefsId ?? widget.semanticsId) {
          final id? when id.startsWith('grid:') => id.substring(5),
          final id => id,
        },
        store: _store,
        initial: _defaultLayout,
      ));

  /// [DenseTable.layout], except that «auto» means cards only for a table that
  /// opens its rows (a journal, a list, a picker): a data panel or an editor
  /// with controls in its cells stays a table unless it says otherwise.
  GridLayout get _defaultLayout =>
      widget.layout == GridLayout.auto && widget.onActivate == null
      ? GridLayout.table
      : widget.layout;

  KeyValueStore? get _store {
    try {
      return ProviderScope.containerOf(
        context,
        listen: false,
      ).read(keyValueStoreProvider);
    } on Object {
      return null; // a bare widget test: the choice lives with the table
    }
  }

  /// Whether the table can be cards, and so shows the switch «Таблиця /
  /// Картки»: its default is not a table (by [_defaultLayout], a data panel or
  /// a table asked to be one is a table), or it is drawn as cards now.
  bool get switchable =>
      !widget.fixedLayout && (_defaultLayout != GridLayout.table || _cards);

  /// Whether the rows are drawn as cards now.
  bool get showsCards => _cards;
  bool _cards = false;
  bool _laidOut = false;

  /// The height of a drawn row: a table row or a collapsed card.
  double get _rowExtent =>
      _cards ? RowCard.collapsedHeight : DsGridSize.of(context).row;

  bool get _serverMode => widget.onSortChanged != null;

  /// Index (into [DenseTable.rows]) of the selected row, -1 when empty.
  int get selected =>
      widget.rows.isEmpty ? -1 : _selected.clamp(0, widget.rows.length - 1);

  /// The selected row, `null` when the table is empty.
  T? get selectedRow {
    final i = selected;
    return i < 0 ? null : widget.rows[i];
  }

  /// The active sort (server mode: [DenseTable.sort], its first key).
  GridSort? get sort => _serverMode ? widget.sort?.single : _clientSort;

  /// Displayed order of the rows (indices into [DenseTable.rows]).
  List<int> get displayOrder {
    _ensureOrder();
    return _order ?? List<int>.generate(widget.rows.length, (i) => i);
  }

  @override
  void initState() {
    super.initState();
    _clientSort = widget.sort;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The theme (its font) may have changed: measure the widths again.
    _measuredFor = null;
    _readWidths();
    _readView();
    if (!_prefsRead) {
      _prefsRead = true;
      final id = widget.sortPrefsId;
      if (id != null && !_serverMode) {
        final stored = _prefs?.get(UiPrefKeys.sort(id));
        if (stored != null) _clientSort = GridSort.fromJson(stored);
      }
    }
  }

  bool _prefsRead = false;

  LayoutPrefs? get _prefs {
    try {
      return ProviderScope.containerOf(
        context,
        listen: false,
      ).read(layoutPrefsProvider.notifier);
    } on Object {
      // No ProviderScope (a bare widget test): the sort is not kept.
      return null;
    }
  }

  @override
  void didUpdateWidget(DenseTable<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    final own = _ownChoice;
    if (own != null &&
        (widget.layout != oldWidget.layout ||
            (widget.onActivate == null) != (oldWidget.onActivate == null) ||
            widget.sortPrefsId != oldWidget.sortPrefsId)) {
      // A different default or id: read the choice again.
      _ownChoice = null;
      WidgetsBinding.instance.addPostFrameCallback((_) => own.dispose());
    }
    if (widget.columnsPrefsId != oldWidget.columnsPrefsId) {
      // A different table in the same place has its own column choice.
      _viewSub?.close();
      _viewSub = null;
      _view = null;
      _viewRead = false;
      _readView();
    }
    if (_widthsIdOf(widget) != _widthsIdOf(oldWidget)) {
      // A different table in the same place has its own widths.
      _widthsSub?.close();
      _widthsSub = null;
      _widths.clear();
      _widthsRead = false;
      _readWidths();
    }
    final wasServer = oldWidget.onSortChanged != null;
    if (!_serverMode && (wasServer || widget.sort != oldWidget.sort)) {
      // Initial sort changed, or the page fell back from server sorting.
      _clientSort = widget.sort;
    }
    final rowsChanged = !identical(widget.rows, oldWidget.rows);
    final before = _selectedIdentity(oldWidget.rows);
    if (_hasPending && rowsChanged) {
      final i = _indexOfKey(_pendingKey);
      _hasPending = false;
      _pendingKey = null;
      if (i >= 0) {
        _selected = i;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) _ensureVisible(i);
        });
      }
    }
    if (rowsChanged && _selectedIdentity(widget.rows) != before) {
      // New rows arrived (a list loaded after the page, or a reload with a new
      // row before the selected one), so the selected index now names another
      // row. A page whose buttons follow the selection («Видати токен…» of an
      // agent) must hear of it as of a move. This happens after this frame,
      // when [selectedRow] already reads the new rows.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        final i = selected;
        if (i >= 0) widget.onSelectionChanged?.call(i, widget.rows[i]);
      });
    }
  }

  /// What the selection points at in [rows]: the key of the selected row
  /// ([DenseTable.rowKey]), or, without a key, the number of rows, so that a
  /// list rebuilt with equal rows does not count as a change. `null` for an
  /// empty list.
  Object? _selectedIdentity(List<T> rows) {
    if (rows.isEmpty) return null;
    final rowKey = widget.rowKey;
    if (rowKey == null) return rows.length;
    return rowKey(rows[_selected.clamp(0, rows.length - 1)]);
  }

  int _indexOfKey(Object? key) {
    final rowKey = widget.rowKey;
    for (var i = 0; i < widget.rows.length; i++) {
      final row = widget.rows[i];
      if ((rowKey == null ? row : rowKey(row)) == key) return i;
    }
    return -1;
  }

  @override
  void dispose() {
    _viewSub?.close();
    _widthsSub?.close();
    _pressTimer?.cancel();
    _dropCoverWait();
    _mark.dispose();
    _ownChoice?.dispose();
    _scroll.dispose();
    _hScroll.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  /// Selects the row at [index] in [DenseTable.rows] and brings it into view
  /// immediately: for a position the program restores (the cursor kept on its
  /// row when new rows arrive). For a row the user has just returned to, use
  /// [reveal].
  void select(int index) => _select(index);

  /// Selects the row [index]. [scroll] brings it into view (with [smooth], a
  /// distance longer than one row glides).
  void _select(int index, {bool smooth = false, bool scroll = true}) {
    if (widget.rows.isEmpty) return;
    final i = index.clamp(0, widget.rows.length - 1);
    if (i != _selected) {
      setState(() => _selected = i);
      widget.onSelectionChanged?.call(i, widget.rows[i]);
    }
    if (scroll) _ensureVisible(i, smooth: smooth);
  }

  /// Shows the row [index] that the user has just returned to (a document saved
  /// or posted in its form, an item created). The row is selected immediately,
  /// so the page's keys and buttons act on it. Once the page is back on the
  /// screen (the page above it has gone, `secondaryAnimation` of its route),
  /// the row glides to the middle of the view if it is not in view and, with
  /// [mark], briefly carries the «just changed» mark ([markRows]).
  void reveal(int index, {bool mark = true}) {
    if (widget.rows.isEmpty) return;
    final i = index.clamp(0, widget.rows.length - 1);
    final key = _rowKeyOf(widget.rows[i]);
    _select(i, scroll: false);
    _whenShown(() {
      final at = _indexOfKey(key);
      if (at < 0) return;
      _bringToMiddle(at);
      if (mark) markRows([key]);
    });
  }

  /// Moves the selection by [delta] rows in the displayed order.
  void moveSelection(int delta) => _selectAt(_positionOf(selected) + delta);

  /// Moves the keyboard cursor; a move of more than one row glides. With
  /// [smooth] `false` it moves immediately: the repeats of a held key
  /// ([KeyRepeatEvent]) must follow the key, or the rows would trail further
  /// behind the cursor with every repeat (each glide restarts from where the
  /// last one got to).
  void _selectAt(int position, {bool smooth = true}) {
    if (widget.rows.isEmpty) return;
    final p = position.clamp(0, widget.rows.length - 1);
    _select(_order == null ? p : _order![p], smooth: smooth);
  }

  // ---- the mark «just changed» ------------------------------------------

  /// Drives the mark: one pass from 0 to 1, during which it appears, holds and
  /// fades ([_markLevel]).
  late final AnimationController _mark = AnimationController(vsync: this)
    ..addStatusListener((status) {
      if (status == AnimationStatus.completed && _marked.isNotEmpty) {
        setState(() => _marked = const {});
      }
    });

  /// The mark's intensity over its run (0…1).
  late Animation<double> _markLevel = _mark;

  /// The keys of the rows that carry the mark now ([DenseTable.rowKey]).
  Set<Object?> _marked = const {};

  /// The keys of the rows marked «just changed» now.
  Set<Object?> get markedKeys => _marked;

  /// The keys of the rows in the last mark, kept after it fades: what the table
  /// last showed as «just changed» (for a harness that checks after the motion
  /// has ended).
  Set<Object?> get lastMarkedKeys => _lastMarked;
  Set<Object?> _lastMarked = const {};

  /// The mark's current intensity: 1 at its peak, 0 if there is no mark.
  double get markLevel => _marked.isEmpty ? 0 : _markLevel.value;

  /// Whether the row at [index] in [DenseTable.rows] is marked now.
  bool isMarked(int index) =>
      index >= 0 &&
      index < widget.rows.length &&
      _marked.contains(_rowKeyOf(widget.rows[index]));

  /// Marks the rows with [keys] as «just changed» ([DenseTable.rowKey]): the
  /// accent appears immediately ([DsDuration.highlightIn]), holds
  /// ([DsDuration.highlightHold]) and fades slowly
  /// ([DsDuration.highlightFade]). With «less motion» it appears and disappears
  /// instantly, after the same hold. A new mark replaces the previous one.
  void markRows(Iterable<Object?> keys) {
    final next = {...keys};
    if (next.isEmpty) return;
    final reduced = DsMotion.reduced(context);
    const fadeIn = DsDuration.highlightIn;
    const hold = DsDuration.highlightHold;
    const fade = DsDuration.highlightFade;
    _mark.duration = reduced ? hold : fadeIn + hold + fade;
    _markLevel = reduced
        ? _mark.drive(ConstantTween(1.0))
        : _mark.drive(
            TweenSequence<double>([
              TweenSequenceItem(
                tween: Tween(
                  begin: 0.0,
                  end: 1.0,
                ).chain(CurveTween(curve: DsMotion.enter)),
                weight: fadeIn.inMilliseconds.toDouble(),
              ),
              TweenSequenceItem(
                tween: ConstantTween(1.0),
                weight: hold.inMilliseconds.toDouble(),
              ),
              TweenSequenceItem(
                tween: Tween(
                  begin: 1.0,
                  end: 0.0,
                ).chain(CurveTween(curve: DsMotion.standard)),
                weight: fade.inMilliseconds.toDouble(),
              ),
            ]),
          );
    setState(() => _marked = _lastMarked = next);
    _mark.forward(from: 0);
  }

  /// The mark level used to paint [row]: the mark's animation for a marked row,
  /// nothing for the others. Every row listens to one, so a row that gains or
  /// loses the mark keeps the shape of its subtree.
  Animation<double> _markOf(T row) =>
      _marked.contains(_rowKeyOf(row)) ? _markLevel : kAlwaysDismissedAnimation;

  Object? _rowKeyOf(T row) => widget.rowKey == null ? row : widget.rowKey!(row);

  // ---- once the page is shown -------------------------------------------

  Animation<double>? _cover;
  AnimationStatusListener? _coverListener;

  /// Runs [action] once the table's page is on the screen: immediately, or when
  /// the page above it (a closing form) has gone, so the user sees the row
  /// glide and light up, not just the end of it behind the form.
  void _whenShown(VoidCallback action) {
    _dropCoverWait();
    final cover = ModalRoute.of(context)?.secondaryAnimation;
    if (cover == null || cover.status == AnimationStatus.dismissed) {
      action();
      return;
    }
    void listener(AnimationStatus status) {
      if (status != AnimationStatus.dismissed) return;
      _dropCoverWait();
      if (mounted) action();
    }

    _cover = cover;
    _coverListener = listener;
    cover.addStatusListener(listener);
  }

  void _dropCoverWait() {
    final listener = _coverListener;
    if (listener != null) _cover?.removeStatusListener(listener);
    _cover = null;
    _coverListener = null;
  }

  int _positionOf(int index) {
    _ensureOrder();
    if (index < 0) return 0;
    return _pos == null ? index : _pos![index];
  }

  /// Brings the row [index] into view with the smallest scroll. With [smooth],
  /// a distance longer than one row glides; a one-row step is immediate, so a
  /// held key never lags behind.
  void _ensureVisible(int index, {bool smooth = false}) {
    if (!_scroll.hasClients) return;
    final top = _positionOf(index) * _rowExtent;
    final bottom = top + _rowExtent;
    final pos = _scroll.position;
    final at = _rowsTarget ?? pos.pixels;
    double? to;
    if (top < at) {
      to = top;
    } else if (bottom > at + pos.viewportDimension) {
      to = bottom - pos.viewportDimension;
    }
    if (to == null) return;
    _scrollTo(
      _scroll,
      to,
      smooth: smooth && (_rowsTarget != null || (to - at).abs() > _rowExtent),
    );
  }

  /// Brings the row [index] to the middle of the view when it is not
  /// wholly in view, smoothly ([reveal]).
  void _bringToMiddle(int index) {
    if (!_scroll.hasClients) return;
    final top = _positionOf(index) * _rowExtent;
    final pos = _scroll.position;
    final at = _rowsTarget ?? pos.pixels;
    final view = pos.viewportDimension;
    if (top >= at && top + _rowExtent <= at + view) return;
    _scrollTo(_scroll, top - (view - _rowExtent) / 2, smooth: true);
  }

  /// Where the rows are gliding to now; `null` if they are still. A key pressed
  /// during the glide counts from this target, not from the midway position.
  double? _rowsTarget;
  double? _columnsTarget;
  int _rowsRun = 0;
  int _columnsRun = 0;

  /// Scrolls [controller] to [to]: smoothly ([DsDuration.scroll],
  /// [DsMotion.standard]) with [smooth] unless «less motion» asks otherwise,
  /// else immediately.
  void _scrollTo(
    ScrollController controller,
    double to, {
    required bool smooth,
  }) {
    final pos = controller.position;
    final target = to.clamp(pos.minScrollExtent, pos.maxScrollExtent);
    final rows = identical(controller, _scroll);
    final run = rows ? ++_rowsRun : ++_columnsRun;
    final duration = DsMotion.of(context, DsDuration.scroll);
    if (!smooth || duration == Duration.zero) {
      if (rows) {
        _rowsTarget = null;
      } else {
        _columnsTarget = null;
      }
      controller.jumpTo(target);
      return;
    }
    if (rows) {
      _rowsTarget = target;
    } else {
      _columnsTarget = target;
    }
    unawaited(
      controller
          .animateTo(target, duration: duration, curve: DsMotion.standard)
          .whenComplete(() {
            if (rows && run == _rowsRun) _rowsTarget = null;
            if (!rows && run == _columnsRun) _columnsTarget = null;
          }),
    );
  }

  int get _pageSize {
    if (!_scroll.hasClients) return 10;
    return math.max(
      1,
      (_scroll.position.viewportDimension / _rowExtent).floor() - 1,
    );
  }

  void _activate(int i) {
    if (i < 0 || i >= widget.rows.length) return;
    widget.onActivate?.call(i, widget.rows[i]);
  }

  // ---- pointer -----------------------------------------------------------

  /// The last press of the primary button on a row: a second press on the same
  /// row, soon after and near it, is a double click. It is counted here instead
  /// of by a `DoubleTapGestureRecognizer`, which drops a second press that
  /// comes less than `kDoubleTapMinTime` (40 ms) after the first, and a
  /// browser's double click can be that fast (a double click of the driver
  /// would not open a document in the journal).
  ///
  /// The time is kept by a [Timer], not by event time stamps: a timer follows
  /// the clock of a test (`fakeAsync`), while the stamps of a tester's events
  /// are all zero.
  ({int row, Offset where})? _lastPress;
  Timer? _pressTimer;

  bool _touch(BuildContext context) =>
      InputModeScope.of(context) == InputMode.touch;

  /// A finger down on a row and not yet lifted: it selects the row when it
  /// lifts ([_onRowPointerUp]). A finger that moves farther than a tap allows
  /// scrolls the table, and the row it started on stays as it was (a swipe over
  /// the positions of the staffing selects no position and reloads no workers).
  /// The mouse selects on press.
  ({int pointer, int row, Offset where})? _finger;

  void _onRowPointerDown(PointerDownEvent event, int i) {
    focusNode.requestFocus();
    if (_shiftPress) {
      // Shift+click extends the copy range ([_onCellPointerDown]): the cursor
      // row stays and no double click is counted.
      _shiftPress = false;
      _lastPress = null;
      return;
    }
    // The kind of the press, not the mode: the scope above learns of the press
    // after the row does.
    if (InputMode.ofPointer(event.kind) == InputMode.touch) {
      _finger = (pointer: event.pointer, row: i, where: event.position);
    } else {
      _finger = null;
      select(i);
    }
    _pressTimer?.cancel();
    // A Ctrl+click of a Mac is the right button: no half of a double click.
    if (event.buttons != kPrimaryButton || MenuClick.opensMenu(event)) {
      _lastPress = null;
      return;
    }
    final last = _lastPress;
    final second =
        last != null &&
        last.row == i &&
        (event.position - last.where).distance <= kDoubleTapSlop;
    if (second) {
      _lastPress = null;
      // A finger has opened the row with its first touch already.
      if (!_touch(context)) _activate(i);
      return;
    }
    _lastPress = (row: i, where: event.position);
    _pressTimer = Timer(kDoubleTapTimeout, () => _lastPress = null);
  }

  void _onRowPointerMove(PointerMoveEvent event) {
    final f = _finger;
    if (f == null || f.pointer != event.pointer) return;
    if ((event.position - f.where).distance > kTouchSlop) {
      // A scroll, not a touch: no row, no double click.
      _finger = null;
      _lastPress = null;
    }
  }

  void _onRowPointerUp(PointerUpEvent event) {
    _range.endDrag();
    final f = _finger;
    if (f == null || f.pointer != event.pointer) return;
    _finger = null;
    select(f.row);
  }

  /// A single finger tap on row [i] selects the row, then opens it: the host
  /// reads the selection it opens (the same order as with a press that selects
  /// immediately).
  void _fingerTap(int i) {
    _finger = null;
    select(i);
    _activate(i);
  }

  /// The gestures of row [i], the same for a table row and its card: a mouse
  /// press selects (a quick second press opens, as a double click); a finger
  /// selects when lifted unless it has scrolled, and a single finger tap opens
  /// ([FingerTap]: on lift, outside the gesture arena, without waiting for a
  /// double tap); a long press of a finger ([FingerLongPress]: never a held
  /// mouse button) and the right button open the row menu.
  Widget _rowGestures(BuildContext context, int i, Widget child) {
    return Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: (event) => _onRowPointerDown(event, i),
      onPointerMove: _onRowPointerMove,
      onPointerUp: _onRowPointerUp,
      onPointerCancel: (_) {
        _finger = null;
        _range.endDrag();
      },
      // The row has no separate tap in the semantics tree: a click from a
      // script or a screen reader reaches it as a press (the double click of
      // the web). The menu opens when the right button is pressed.
      child: MenuClick(
        behavior: HitTestBehavior.opaque,
        onMenu: (at) => _openMenu(i, at),
        child: FingerLongPress(
          onLongPressStart: (d) => _openMenu(i, d.globalPosition),
          child: widget.onActivate == null
              ? child
              : FingerTap(onTap: () => _fingerTap(i), child: child),
        ),
      ),
    );
  }

  void _openMenu(int i, Offset position) {
    if (i < 0 || i >= widget.rows.length) return;
    focusNode.requestFocus();
    // A row inside the range keeps the range (the menu copies it); a row
    // outside it becomes current.
    final p = _positionOf(i);
    final inRange = _range.hasRange && _rangeRows().contains(p);
    if (!inRange) {
      if (_range.clear()) setState(() {});
      select(i);
    }
    final copy = [
      ...tableCopyEntries(
        context,
        TableCopyActions(
          copy: () => unawaited(copySelection()),
          copyWithHeaders: () => unawaited(copySelection(headers: true)),
          copyRow: () => unawaited(copyRows([p])),
          copyTable: () => unawaited(copyTable()),
        ),
        dividerBefore: widget.onContextMenu != null,
      ),
      ..._columnEntries(),
    ];
    final menu = widget.onContextMenu;
    if (menu != null) {
      menu(i, widget.rows[i], position, copy);
    } else {
      unawaited(showEntryMenu(context, position: position, entries: copy));
    }
  }

  // ---- sorting ---------------------------------------------------------

  /// A column without a label (an icon column) sorts only when it says
  /// how ([GridColumn.sortValue] or [GridColumn.sortKey]).
  bool _isSortable(GridColumn<T> c) =>
      c.sortable &&
      (_serverMode
          ? c.sortKey != null
          : c.label.isNotEmpty || c.sortKey != null || c.sortValue != null);

  String _keyOf(GridColumn<T> c) => _serverMode ? c.sortKey! : c._clientKey;

  void _ensureOrder() {
    if (_serverMode) {
      _order = null;
      _pos = null;
      return;
    }
    final s = _clientSort;
    if (identical(_orderRows, widget.rows) &&
        _orderLength == widget.rows.length &&
        _orderSort == s) {
      return;
    }
    _orderRows = widget.rows;
    _orderLength = widget.rows.length;
    _orderSort = s;
    // The keys whose columns are present and sortable (a stored key of a column
    // no longer in the table is skipped).
    final keys = [
      if (s != null)
        for (final k in s.keys)
          if (widget.columns
                  .where((c) => c._clientKey == k.key && _isSortable(c))
                  .firstOrNull
              case final col?)
            (col, k.ascending),
    ];
    if (keys.isEmpty || widget.rows.length < 2) {
      _order = null;
      _pos = null;
      return;
    }
    final rows = widget.rows;
    List<Object?> valuesOf(GridColumn<T> col) {
      final sv = col.sortValue;
      if (sv != null) return [for (final r in rows) sv(r)];
      return sortValuesOfTexts([
        for (final r in rows) col.value(r),
      ], numeric: col.numeric);
    }

    final order = sortedOrderBy(rows.length, [
      for (final (col, ascending) in keys)
        if (valuesOf(col) case final values) ((i) => values[i], ascending),
    ]);
    final pos = List<int>.filled(rows.length, 0);
    for (var p = 0; p < order.length; p++) {
      pos[order[p]] = p;
    }
    _order = order;
    _pos = pos;
  }

  void _setSort(GridSort? next) {
    _range.clear();
    final id = widget.sortPrefsId;
    if (id != null) {
      _prefs?.set(UiPrefKeys.sort(id), next?.toJson());
    }
    if (_serverMode) {
      final row = selectedRow;
      if (row != null) {
        _pendingKey = widget.rowKey == null ? row : widget.rowKey!(row);
        _hasPending = true;
      }
      widget.onSortChanged!(next);
      return;
    }
    final keep = selected;
    setState(() => _clientSort = next);
    if (keep >= 0) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _ensureVisible(keep);
      });
    }
  }

  /// A click on the header of [c]; with Shift (client mode) the column is
  /// added as the next key ([GridSort.cycleAdded]).
  void _onHeaderTap(GridColumn<T> c) => _setSort(
    !_serverMode && HardwareKeyboard.instance.isShiftPressed
        ? GridSort.cycleAdded(sort, _keyOf(c))
        : GridSort.cycle(sort, _keyOf(c), single: _serverMode),
  );

  Future<void> _openSortMenu() async {
    final cols = (_cards ? widget.columns : viewColumns)
        .where(_isSortable)
        .toList();
    if (cols.isEmpty) return;
    final box = context.findRenderObject() as RenderBox?;
    final overlay =
        Overlay.of(context).context.findRenderObject() as RenderBox?;
    if (box == null || overlay == null) return;
    final topLeft = box.localToGlobal(Offset.zero, ancestor: overlay);
    final current = sort;
    const none = '\u0000none';
    final chosen = await showMenu<String>(
      context: context,
      position: RelativeRect.fromRect(
        Rect.fromLTWH(
          topLeft.dx + DsGrid.cellPaddingX,
          topLeft.dy + _headerHeight,
          0,
          0,
        ),
        Offset.zero & overlay.size,
      ),
      // ↑ ↓ walk the columns on the web too ([ArrowMenu])
      items: [
        ArrowMenu<String>(
          entries: [
            PopupMenuItem<String>(
              enabled: false,
              height: 32,
              child: Text(
                _serverMode
                    ? 'Сортувати за…'
                    : 'Сортувати за… (Shift — наступним ключем)',
              ),
            ),
            for (final c in cols)
              PopupMenuItem<String>(
                value: _keyOf(c),
                height: 36,
                child: Row(
                  children: [
                    SizedBox(
                      width: 24,
                      child: switch (current?.keyOf(_keyOf(c))) {
                        final k? => GridSortArrow(
                          ascending: k.ascending,
                          rank: current!.rankOf(_keyOf(c)),
                        ),
                        null => null,
                      },
                    ),
                    Text(c.displayName),
                  ],
                ),
              ),
            if (current != null)
              const PopupMenuItem<String>(
                value: none,
                height: 36,
                child: Row(
                  children: [SizedBox(width: 24), Text('Типовий порядок')],
                ),
              ),
          ],
        ),
      ],
    );
    if (!mounted || chosen == null) return;
    focusNode.requestFocus();
    if (chosen == none) {
      _setSort(null);
    } else if (!_serverMode && HardwareKeyboard.instance.isShiftPressed) {
      // Shift+Enter or Shift+click: the next key, as Shift+click on the
      // header
      _setSort(GridSort.cycleAdded(current, chosen));
    } else if (current?.key == chosen) {
      // Choosing the first key again reverses its direction; the menu never
      // removes a sort key («Типовий порядок» does).
      _setSort(
        GridSort(chosen, ascending: !current!.ascending, then: current.then),
      );
    } else {
      _setSort(GridSort.cycle(current, chosen, single: _serverMode));
    }
  }

  // ---- copying -------------------------------------------------

  /// The current column (a position in [shownColumns]): the cell under the
  /// cursor is that of the selected row in it. ← → move it.
  int _col = 0;

  /// Whether the user has chosen a column (← →, a click on a cell, a range).
  /// Only then is a frame drawn around the cursor cell. Until then the list
  /// shows no cell frame, and Ctrl+C copies the cell of the first column with a
  /// name (not the icon of the state of a document).
  bool _colChosen = false;

  /// The range selected beyond the cursor (Shift+arrows, Shift+click, a
  /// drag of the mouse, Ctrl+A): what Ctrl+C copies.
  final _range = TableSelectionModel();

  /// A Shift+click on a cell: the press of the row that follows it does not
  /// select the row.
  bool _shiftPress = false;

  /// Column widths from the last layout (in [shownColumns] order).
  List<double> _widthsNow = const [];

  /// The width of the column at [index] of [shownColumns] in the last layout.
  double columnWidthOf(int index) =>
      index >= 0 && index < _widthsNow.length ? _widthsNow[index] : 0;

  /// The cursor column (a position in [shownColumns]).
  int get currentColumn => _colChosen ? _col : _firstNamedColumn;

  /// The first shown column with a name: the cursor column until the user
  /// chooses one.
  int get _firstNamedColumn {
    final cols = _copyColumns;
    for (var c = 0; c < cols.length; c++) {
      if (cols[c].label.isNotEmpty) return c;
    }
    return 0;
  }

  /// The selected range; `null` if there is only the cell under the cursor.
  TableSelection? get selection => _range.value;

  /// Tells the range selection which rows and columns are drawn now; over
  /// different rows it is dropped ([TableSelectionModel.draw]). Without
  /// [DenseTable.rowKey], a rebuilt row is the same row as long as its texts
  /// are the same.
  void _drawRange() {
    final rows = widget.rows;
    final order = _order;
    final rowKey = widget.rowKey;
    final columns = widget.columns;
    T at(int p) => rows[order == null ? p : order[p]];
    _range.draw(
      rowCount: rows.length,
      columns: [for (final c in viewColumns) c.key],
      rowAt: rowKey == null ? at : (p) => rowKey(at(p)),
      same: rowKey == null
          ? (a, b) =>
                a == b ||
                a is T &&
                    b is T &&
                    columns.every((c) => c.value(a) == c.value(b))
          : null,
    );
  }

  int get _columnCount => _cards ? widget.columns.length : shownColumns.length;

  /// The columns that copying addresses by position: those drawn now (all of
  /// them in card layout).
  List<GridColumn<T>> get _copyColumns =>
      _cards ? widget.columns : shownColumns;

  /// The cursor as a cell of the screen.
  TablePos get _cursor => (
    row: _positionOf(selected),
    col: _cards
        ? 0
        : currentColumn.clamp(0, math.max<int>(0, _columnCount - 1)),
  );

  /// The row positions of the range, or the cursor row.
  List<int> _rangeRows() =>
      _range.rangeOr(_cursor, widget.rows.length, _columnCount)?.rows ??
      const [];

  /// Whether copying whole rows includes the column: it needs a label or plain
  /// text (an icon column without a label, such as the state of a document, has
  /// nothing to paste).
  bool _copiesWhole(GridColumn<T> c) => c.label.isNotEmpty || c.builder == null;

  String _copyText(int position, int column) {
    final cols = _copyColumns;
    if (column < 0 || column >= cols.length) return '';
    final c = cols[column];
    final order = _order;
    final row = widget.rows[order == null ? position : order[position]];
    return copyCellText(
      c.value(row),
      kind: c.numeric ? CopyKind.number : CopyKind.text,
    );
  }

  /// Ctrl+C (Ctrl+Shift+C sets [headers]): copies the range, or the cell under
  /// the cursor, to the clipboard as TSV. Copying whole rows, or from cards,
  /// takes every column that has something to paste.
  Future<void> copySelection({bool headers = false}) async {
    final range = _range.rangeOr(_cursor, widget.rows.length, _columnCount);
    if (range == null) return;
    final whole = _cards || (_range.value?.wholeRows ?? false);
    await _copy(
      range.rows,
      whole ? _wholeColumns : range.columns,
      headers: headers,
      wholeRows: whole,
    );
  }

  /// The columns copied with whole rows: every one with something to paste
  /// ([_copiesWhole]).
  List<int> get _wholeColumns {
    final cols = _copyColumns;
    return [
      for (var c = 0; c < cols.length; c++)
        if (_copiesWhole(cols[c])) c,
    ];
  }

  /// «Копіювати рядок»: the rows at [positions] with every column.
  Future<void> copyRows(List<int> positions) =>
      _copy(positions, _wholeColumns, wholeRows: true);

  /// «Копіювати таблицю»: every row in screen order with a header line, the
  /// same result as Ctrl+A and then Ctrl+Shift+C. The selection does not
  /// change. A list that loads its rows by pages copies the rows loaded.
  Future<void> copyTable() async {
    if (widget.rows.isEmpty) return;
    await _copy(
      [for (var p = 0; p < widget.rows.length; p++) p],
      _wholeColumns,
      headers: true,
      wholeRows: true,
    );
  }

  Future<void> _copy(
    List<int> rows,
    List<int> columns, {
    bool headers = false,
    bool wholeRows = false,
  }) {
    final cols = _copyColumns;
    return copyTableText(
      context,
      tableTsv(
        rows: rows,
        columns: columns,
        cell: _copyText,
        header: headers ? (c) => cols[c].label : null,
      ),
      rows: rows.length,
      columns: columns.length,
      wholeRows: wholeRows,
    );
  }

  /// Handles Ctrl+C, Ctrl+Shift+C and Ctrl+A of the table; `null` for any other
  /// key.
  KeyEventResult? _selectionKey(FocusNode node, KeyEvent event) {
    final command = TableKeys.commandOf(event, context: context);
    if (command == null || !node.hasPrimaryFocus) return null;
    if (widget.rows.isEmpty) return KeyEventResult.ignored;
    switch (command) {
      case TableKeyCommand.copy:
        unawaited(copySelection());
      case TableKeyCommand.copyWithHeaders:
        unawaited(copySelection(headers: true));
      case TableKeyCommand.selectAll:
        setState(() => _range.all(widget.rows.length));
    }
    return KeyEventResult.handled;
  }

  /// Shift+arrows, Shift+Home / End and Shift+PgUp / PgDn move the far end of
  /// the range; the cursor stays where the range started. `null` for any other
  /// key (and for cards, which select no range).
  KeyEventResult? _extendKey(KeyEvent event) {
    if (!TableKeys.isExtend(event) || _cards || widget.rows.isEmpty) {
      return null;
    }
    final from = _cursor;
    final at = _range.value?.extent ?? from;
    final last = widget.rows.length - 1;
    final key = event.logicalKey;
    final to = switch (key) {
      LogicalKeyboardKey.arrowDown => (row: at.row + 1, col: at.col),
      LogicalKeyboardKey.arrowUp => (row: at.row - 1, col: at.col),
      LogicalKeyboardKey.pageDown => (row: at.row + _pageSize, col: at.col),
      LogicalKeyboardKey.pageUp => (row: at.row - _pageSize, col: at.col),
      LogicalKeyboardKey.home => (row: 0, col: at.col),
      LogicalKeyboardKey.end => (row: last, col: at.col),
      LogicalKeyboardKey.arrowLeft => (row: at.row, col: at.col - 1),
      _ => (row: at.row, col: at.col + 1),
    };
    final cell = (
      row: to.row.clamp(0, last),
      col: to.col.clamp(0, math.max<int>(0, _columnCount - 1)),
    );
    setState(() {
      _col = from.col;
      _colChosen = true;
      _range.extend(from, cell);
    });
    _revealPosition(cell.row);
    _ensureColumnVisible(cell.col);
    return KeyEventResult.handled;
  }

  /// Keeps the row at display position [p] in view.
  void _revealPosition(int p) {
    if (widget.rows.isEmpty) return;
    final order = _order;
    _ensureVisible(order == null ? p : order[p]);
  }

  /// A press on the cell at display position [p], column [c]: a mouse press
  /// with Shift extends the range to it; without Shift the column becomes
  /// current and a drag may start (the row is selected by the row's press,
  /// [_onRowPointerDown], which follows).
  void _onCellPointerDown(PointerDownEvent event, int p, int c) {
    if (!TableKeys.isMousePress(event)) return;
    if (TableKeys.shift && widget.rows.isNotEmpty) {
      _shiftPress = true;
      setState(() {
        final from = _cursor;
        _col = from.col;
        _colChosen = true;
        _range.extend(from, (row: p, col: c));
      });
      return;
    }
    setState(() {
      _col = c;
      _colChosen = true;
      _range.startDrag((row: p, col: c));
    });
  }

  void _onCellDragOver(int p, int c) {
    if (_range.dragTo((row: p, col: c))) setState(() {});
  }

  /// ← →: moves the cursor column; a table wider than its space scrolls to keep
  /// it in view. `false` if there is nowhere to move.
  bool _moveColumn(int direction, {bool smooth = true}) {
    final count = _columnCount;
    if (_cards || count < 2) {
      return _scrollHorizontally(direction, smooth: smooth);
    }
    final from = currentColumn;
    final next = (from + direction).clamp(0, count - 1);
    if (next == from && _colChosen) {
      return _scrollHorizontally(direction, smooth: smooth);
    }
    setState(() {
      _col = next;
      _colChosen = true;
    });
    _ensureColumnVisible(next);
    return true;
  }

  /// Scrolls a table wider than its place so that the column [c] is in
  /// view whole.
  void _ensureColumnVisible(int c) {
    if (!_hScroll.hasClients || c < 0 || c >= _widthsNow.length) return;
    final pos = _hScroll.position;
    if (pos.maxScrollExtent <= 0) return;
    var left = 0.0;
    for (var k = 0; k < c; k++) {
      left += _widthsNow[k];
    }
    final right = left + _widthsNow[c];
    final view = pos.viewportDimension;
    double? to;
    if (left < pos.pixels || right - left > view) {
      to = left;
    } else if (right > pos.pixels + view) {
      to = right - view;
    }
    if (to != null) _hScroll.jumpTo(to.clamp(0.0, pos.maxScrollExtent));
  }

  // ---- keys ------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final keyboard = HardwareKeyboard.instance;
    // The copying: Ctrl+C, Ctrl+Shift+C, Ctrl+A, Shift+arrows; a
    // move without Shift drops the range.
    if (_selectionKey(node, event) case final result?) return result;
    if (_extendKey(event) case final result?) return result;
    if (TableKeys.isMove(event) && _range.clear()) setState(() {});
    // Shift+F10 and the menu key open the menu of the row under the cursor, as
    // the right button does; in an empty table whose columns the user chooses,
    // they open the header menu.
    if (event is KeyDownEvent &&
        (key == LogicalKeyboardKey.contextMenu ||
            (key == LogicalKeyboardKey.f10 &&
                keyboard.isShiftPressed &&
                !keyboard.isControlPressed &&
                !keyboard.isAltPressed &&
                !keyboard.isMetaPressed))) {
      if (widget.rows.isNotEmpty) {
        _openMenu(selected, _menuPlaceOf(_positionOf(selected)));
        return KeyEventResult.handled;
      }
      if (_headerEntries().isNotEmpty) {
        openHeaderMenu(_menuPlaceOf(-1));
        return KeyEventResult.handled;
      }
    }
    if (key == LogicalKeyboardKey.f6 &&
        event is KeyDownEvent &&
        (keyboard.isControlPressed || keyboard.isAltPressed) &&
        widget.columns.any(_isSortable)) {
      _openSortMenu();
      return KeyEventResult.handled;
    }
    if ((keyboard.isControlPressed || keyboard.isAltPressed) &&
        (key == LogicalKeyboardKey.pageUp ||
            key == LogicalKeyboardKey.pageDown)) {
      // Ctrl+PgUp / Ctrl+PgDn and Alt+PgUp / Alt+PgDn switch the tabs
      // around the table (TabKeys).
      return KeyEventResult.ignored;
    }
    // Ctrl+↑ / Ctrl+↓ (⌘↑ / ⌘↓ on a Mac; Alt+↑ / Alt+↓) move a row in an
    // ordered list (the lists of the report builder): the page decides first,
    // and plain arrows still move the selection.
    if ((keyboard.isControlPressed ||
            AppCommands.primaryHeld ||
            keyboard.isAltPressed) &&
        (key == LogicalKeyboardKey.arrowUp ||
            key == LogicalKeyboardKey.arrowDown) &&
        widget.onKey?.call(event, selected) == KeyEventResult.handled) {
      return KeyEventResult.handled;
    }
    final hasRows = widget.rows.isNotEmpty;
    // A new press glides; the repeats of a held key jump immediately (from
    // where the glide was going), so the cursor never leaves the view.
    final glide = event is KeyDownEvent;
    if (hasRows) {
      final pos = _positionOf(selected);
      if (key == LogicalKeyboardKey.arrowDown) {
        _selectAt(pos + 1, smooth: glide);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.arrowUp) {
        _selectAt(pos - 1, smooth: glide);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.pageDown) {
        _selectAt(pos + _pageSize, smooth: glide);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.pageUp) {
        _selectAt(pos - _pageSize, smooth: glide);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.home) {
        _selectAt(0, smooth: glide);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.end) {
        _selectAt(widget.rows.length - 1, smooth: glide);
        return KeyEventResult.handled;
      }
      // F2 is «Змінити» where the page has it (a picker: the card of the
      // row): the page decides first.
      if (key == LogicalKeyboardKey.f2 &&
          widget.onKey?.call(event, selected) == KeyEventResult.handled) {
        return KeyEventResult.handled;
      }
      if ((key == LogicalKeyboardKey.enter ||
              key == LogicalKeyboardKey.numpadEnter ||
              key == LogicalKeyboardKey.f2) &&
          // Ctrl+Enter (⌘↵ on a Mac) belongs to the page: «Провести».
          !keyboard.isControlPressed &&
          !AppCommands.primaryHeld &&
          widget.onActivate != null) {
        _activate(selected);
        return KeyEventResult.handled;
      }
    }
    final host = widget.onKey?.call(event, selected) ?? KeyEventResult.ignored;
    if (host == KeyEventResult.ignored &&
        (key == LogicalKeyboardKey.arrowLeft ||
            key == LogicalKeyboardKey.arrowRight) &&
        !keyboard.isControlPressed &&
        !keyboard.isAltPressed &&
        _moveColumn(
          key == LogicalKeyboardKey.arrowRight ? 1 : -1,
          smooth: glide,
        )) {
      return KeyEventResult.handled;
    }
    return host;
  }

  /// How far ← → move a table wider than its place.
  static const horizontalStep = 96.0;

  /// ← → in a table wider than its space (without this the keyboard cannot
  /// reach the last columns of «Дія Сіті: відповідність вимогам» on 1440×900):
  /// the columns move by [horizontalStep]. `false` if the table fits, and the
  /// key passes on. With [smooth] `false` the move is immediate (a held key).
  bool _scrollHorizontally(int direction, {bool smooth = true}) {
    if (!_hScroll.hasClients) return false;
    final p = _hScroll.position;
    if (p.maxScrollExtent <= 0) return false;
    final at = _columnsTarget ?? p.pixels;
    _scrollTo(_hScroll, at + direction * horizontalStep, smooth: smooth);
    return true;
  }

  // ---- build -----------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    // One id names one column: the semantics of a cell, the user's column
    // choice and the column widths are keyed by it (GridColumn.id).
    assert(() {
      final ids = [for (final c in widget.columns) c.id];
      return ids.toSet().length == ids.length;
    }(), 'DenseTable: два стовпці з одним id');
    final style = GridStyle.of(context);
    _ensureOrder();
    _drawRange();
    final max = widget.maxVisibleRows;
    final bodyRows = max == null
        ? null
        : (widget.rows.isEmpty
              ? DsGrid.emptyStateRows
              : math.min(widget.rows.length, math.max(1, max)));
    // One focus node for both layouts: switching them keeps the keyboard
    // in the table.
    return withSemanticsId(
      widget._gridId,
      Focus(
        focusNode: focusNode,
        autofocus: widget.autofocus,
        onKeyEvent: _onKey,
        child: ListenableBuilder(
          listenable: layoutChoice,
          builder: (context, _) => ListenableBuilder(
            listenable: focusNode,
            builder: (context, _) {
              _resolveLayout(context);
              return _cards
                  ? _cardsView(context, style, bodyRows)
                  : _table(context, style, bodyRows);
            },
          ),
        ),
      ),
    );
  }

  /// Resolves the current layout from the choice and the window width. A layout
  /// switch keeps the selected row in view.
  void _resolveLayout(BuildContext context) {
    final width = MediaQuery.sizeOf(context).width;
    final cards = widget.fixedLayout
        ? resolveGridLayout(_defaultLayout, width) == GridLayout.cards
        : layoutChoice.resolve(width) == GridLayout.cards;
    if (cards != _cards && _laidOut) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && selected >= 0) _ensureVisible(selected);
      });
    }
    _cards = cards;
    _laidOut = true;
  }

  Widget _table(BuildContext context, GridStyle style, int? bodyRows) {
    return LayoutBuilder(
      builder: (context, constraints) {
        // The switch «Таблиця / Картки» has its own space right of the last
        // column ([layoutGutter]): the columns share what is left, so a narrow
        // last column keeps its width and its header (the switch does not take
        // the right side of «Методів» in «Модулі й простори» and cut it to
        // «Ме…»).
        final gutter = switchable ? layoutGutter : 0.0;
        final place = math.max(0.0, constraints.maxWidth - gutter);
        var columns = viewColumns;
        var widths = _layout(columns, constraints.maxWidth, gutter);
        var total = widths.fold<double>(0, (a, b) => a + b);
        if (total > place + _widthSlack) {
          // Too wide for the space: keep the essential columns in view.
          final ordered = essentialFirst(columns);
          if (!identical(ordered, columns)) {
            columns = ordered;
            widths = _layout(columns, constraints.maxWidth, gutter);
            total = widths.fold<double>(0, (a, b) => a + b);
          }
        }
        widths = trimSlack(widths, place, _widthSlack);
        total = widths.fold<double>(0, (a, b) => a + b);
        _shown = columns;
        _widthsNow = widths;
        // A label too wide for its column on one line wraps to two, and the
        // header is as tall as the lines of the actual text.
        _headerHeight = GridStyle.headerHeightOf(
          context,
          GridStyle.headerLines(context, [
            for (final c in columns) c.label,
          ], widths),
        );
        // Wider than the space by more than the rounding of the stretching
        // columns' shares, so a table that fits does not scroll.
        final wider = total > place + _widthSlack;
        final tableWidth = wider ? total : constraints.maxWidth;
        final viewWidth = wider ? place : constraints.maxWidth;
        // The space of the switch belongs to the header: in the rows below, a
        // last text column takes that space, so there is no empty strip on the
        // right (a sum stays under its label).
        final rowWidths =
            !wider && gutter > 0 && columns.isNotEmpty && !columns.last.numeric
            ? [...widths.take(widths.length - 1), widths.last + gutter]
            : widths;
        Widget table = SizedBox(
          width: tableWidth,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: bodyRows == null
                ? MainAxisSize.max
                : MainAxisSize.min,
            children: [
              // A press on the header (a sort, resizing a column) keeps the
              // keyboard in the table, as a press on a row does: the arrows,
              // Enter and Ctrl+C work right after sorting.
              if (widget.headerTakesKeyboard)
                tableHeaderKeyboard(
                  focus: focusNode,
                  child: _header(context, widths),
                )
              else
                _header(context, widths),
              if (bodyRows == null)
                Expanded(child: _body(context, rowWidths, style, viewWidth))
              else
                SizedBox(
                  height: DsGridSize.of(context).row * bodyRows,
                  child: _body(context, rowWidths, style, viewWidth),
                ),
            ],
          ),
        );
        if (wider) {
          // The thumb stays visible to show that the table is wider than the
          // window. The columns scroll to the left of the switch, never under
          // it, because a header half hidden under the button looks cut off.
          // The thumb has its own space under the rows; otherwise, on a table
          // only as tall as its rows, it would cover the last one.
          table = Stack(
            fit: StackFit.passthrough,
            children: [
              Padding(
                padding: EdgeInsetsDirectional.only(end: gutter),
                child: Scrollbar(
                  controller: _hScroll,
                  thumbVisibility: true,
                  child: SingleChildScrollView(
                    controller: _hScroll,
                    scrollDirection: Axis.horizontal,
                    padding: const EdgeInsets.only(bottom: DsGrid.thumbPlace),
                    child: table,
                  ),
                ),
              ),
              if (gutter > 0)
                PositionedDirectional(
                  top: 0,
                  bottom: 0,
                  end: 0,
                  width: gutter,
                  child: style.margin,
                ),
            ],
          );
        }
        // The footer (a totals line, «Показати ще») spans the visible width,
        // outside the horizontal scroll, so a table wider than its space does
        // not hide its buttons beyond the edge.
        if (widget.footer case final footer?) {
          table = Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: bodyRows == null
                ? MainAxisSize.max
                : MainAxisSize.min,
            children: [
              if (bodyRows == null) Expanded(child: table) else table,
              footer,
            ],
          );
        }
        table = _mouseTooltips(context, table);
        // The «Таблиця / Картки» switch is in the right corner of the header,
        // in its own space to the right of the columns, both for a table that
        // fits and for one that scrolls: it covers no header and stays in view.
        // The reload indicator also runs along the bottom of the header, over
        // the visible part.
        return Stack(
          fit: StackFit.passthrough,
          children: [
            table,
            if (switchable)
              PositionedDirectional(
                top: 0,
                end: 0,
                width: layoutGutter,
                height: _headerHeight,
                child: _headerCorner(context, style),
              ),
            _reloadLine(_headerHeight),
          ],
        );
      },
    );
  }

  /// Key of the reload line ([DenseTable.reloading]).
  static const reloadLineKey = Key('grid-reload-line');

  /// The reload line along the bottom edge of the header or of the card bar,
  /// [top] from the top of the table. It is painted over the line under the
  /// header and takes no room, so the rows do not move when it appears or
  /// disappears.
  Widget _reloadLine(double top) => Positioned(
    left: 0,
    right: 0,
    top: top - BusyBar.height,
    height: BusyBar.height,
    child: BusyBar(key: reloadLineKey, busy: widget.reloading, fade: true),
  );

  /// The switch «Таблиця / Картки» in the header corner, on the header's own
  /// background and bottom line.
  Widget _headerCorner(BuildContext context, GridStyle style) => DecoratedBox(
    decoration: style.headerDecoration,
    child: Center(child: _layoutToggle(context)),
  );

  /// The most a table may exceed its space through rounding in the shares of
  /// its stretching columns and still count as fitting.
  static const _widthSlack = 0.5;

  /// The space of the switch «Таблиця / Картки» right of the last column of a
  /// table that can be cards ([switchable]): a button-sized square, not taken
  /// from any column.
  static const layoutGutter = DsSize.control;

  /// This table's layout switch ([GridLayoutToggle]).
  Widget _layoutToggle(BuildContext context) => GridLayoutToggle(
    choice: layoutChoice,
    width: MediaQuery.sizeOf(context).width,
  );

  // ---- cards -------------------------------------------------------------

  RowCardSpec? _spec;
  List<GridColumn<T>>? _specColumns;

  /// What a card shows ([cardSpecOf]) for the current columns.
  RowCardSpec get cardSpec {
    if (!identical(_specColumns, widget.columns) || _spec == null) {
      _specColumns = widget.columns;
      _spec = cardSpecOf(widget.columns);
    }
    return _spec!;
  }

  /// The tooltips of the cells and headers are for the mouse only: a long press
  /// of a finger opens the row menu. The visibility widget is always there, so
  /// switching the input mode at a finger press does not rebuild the rows and
  /// lose the gesture in progress. A tooltip shows on hover only
  /// (`TooltipTriggerMode.manual`). So the first finger press on a truncated
  /// cell, made while still in the mouse mode, does not give its long press to
  /// the tooltip, which then disappears with the mode switch; the row menu
  /// opens instead (this matters because the space of the switch narrows the
  /// stretching columns, so a journal cell gets truncated and its long press
  /// would lose the menu).
  Widget _mouseTooltips(BuildContext context, Widget child) => TooltipTheme(
    data: TooltipTheme.of(context)
        .copyWith(triggerMode: TooltipTriggerMode.manual),
    child: TooltipVisibility(visible: !_touch(context), child: child),
  );

  /// The rows as collapsed cards under a bar with «Сортувати за…» and the
  /// switch of the layout.
  Widget _cardsView(BuildContext context, GridStyle style, int? bodyRows) {
    _shown = widget.columns;
    final list = _cardsList(context, style);
    return _mouseTooltips(
      context,
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: bodyRows == null ? MainAxisSize.max : MainAxisSize.min,
        children: [
          // The reload line along the bottom of the bar.
          if (!widget.fixedLayout)
            Stack(
              children: [
                _cardsBar(context, style),
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: BusyBar.height,
                  child: BusyBar(
                    key: reloadLineKey,
                    busy: widget.reloading,
                    fade: true,
                  ),
                ),
              ],
            ),
          if (bodyRows == null)
            Expanded(child: list)
          else
            SizedBox(height: RowCard.collapsedHeight * bodyRows, child: list),
          ?widget.footer,
        ],
      ),
    );
  }

  /// Key of «Сортувати за…» over the cards.
  static const cardsSortKey = Key('grid-cards-sort');

  /// The bar above the cards: sorting (what a header click does in the table,
  /// the menu of Ctrl+F6) and, at its end, «Таблиця / Картки».
  Widget _cardsBar(BuildContext context, GridStyle style) {
    final sortable = widget.columns.where(_isSortable).toList();
    final current = sort;
    final by = current == null
        ? null
        : sortable.where((c) => _keyOf(c) == current.key).firstOrNull;
    final gridId = widget._gridId;
    return Container(
      decoration: style.headerDecoration,
      padding: const EdgeInsets.symmetric(
        horizontal: DsGrid.cellPaddingX,
        vertical: DsSpace.xxs,
      ),
      child: Row(
        children: [
          // «Сортувати» at the start, the switch at the end of the bar
          if (sortable.isNotEmpty)
            Expanded(
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: withSemanticsId(
                  gridId == null ? null : '$gridId/header/sort',
                  TextButton.icon(
                    key: cardsSortKey,
                    onPressed: () => unawaited(_openSortMenu()),
                    icon: Icon(switch (current) {
                      null => DsIcons.sort,
                      final s when s.ascending => DsIcons.arrowUp,
                      _ => DsIcons.arrowDown,
                    }, size: DsSize.iconSm),
                    label: Text(
                      by == null ? 'Сортувати' : 'За «${by.displayName}»',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ),
              ),
            )
          else
            const Spacer(),
          _layoutToggle(context),
        ],
      ),
    );
  }

  /// The row state on its card: the cells of its state columns as the table
  /// draws them (such as the icon of a document's state).
  Widget? _statusOf(BuildContext context, RowCardSpec spec, T row) {
    if (spec.state.isEmpty) return null;
    final cells = [
      for (final c in spec.state)
        widget.columns[c].builder?.call(context, row) ??
            Text(widget.columns[c].value(row)),
    ];
    return cells.length == 1
        ? cells.single
        : Row(mainAxisSize: MainAxisSize.min, children: cells);
  }

  Widget _cardsList(BuildContext context, GridStyle style) {
    if (widget.rows.isEmpty) return _empty();
    final spec = cardSpec;
    final columns = widget.columns;
    final pictures = columns.where((c) => c.picture != null).firstOrNull;
    final focused = focusNode.hasFocus;
    final order = _order;
    final selectedIndex = selected;
    final gridId = widget._gridId;
    return Scrollbar(
      controller: _scroll,
      child: ListView.builder(
        controller: _scroll,
        itemExtent: RowCard.collapsedHeight,
        itemCount: widget.rows.length,
        itemBuilder: (context, p) {
          final i = order == null ? p : order[p];
          final row = widget.rows[i];
          return _rowGestures(
            context,
            i,
            // The mark «just changed» over the card (the card draws its own
            // fill and selection).
            AnimatedBuilder(
              animation: _markOf(row),
              builder: (context, card) => DecoratedBox(
                position: DecorationPosition.foreground,
                decoration: BoxDecoration(
                  color: style.markColor(_markOf(row).value),
                ),
                child: card,
              ),
              child: RowCard(
                spec: spec,
                valueOf: (c) => columns[c].value(row),
                picture: pictures?.picture?.call(row),
                status: _statusOf(context, spec, row),
                position: p,
                selected: i == selectedIndex,
                focused: focused,
                textStyle: widget.rowTextStyle?.call(context, row),
                semanticsId: gridId == null ? null : '$gridId/$p',
              ),
            ),
          );
        },
      ),
    );
  }

  /// The current header height: one line, or two when a label does not fit its
  /// column on one line ([GridStyle.headerHeightOf]).
  double _headerHeight = DsSize.gridHeader;

  /// The current header height (one line or two).
  double get headerHeight => _headerHeight;

  /// The columns as drawn now: [DenseTable.columns], or the ones the user
  /// chose, in their order ([viewColumns]); in a table wider than its space the
  /// essential ones come first ([essentialFirst]). The cards layout draws all
  /// of [DenseTable.columns].
  List<GridColumn<T>> _shown = const [];

  /// The columns of [DenseTable.columns] in the order they are drawn now.
  List<GridColumn<T>> get shownColumns =>
      _shown.isEmpty ? widget.columns : _shown;

  List<double> _layout(
    List<GridColumn<T>> columns,
    double available,
    double gutter,
  ) {
    // In a table with only measured columns they share the remaining room, so
    // there is no empty strip on the right.
    _keepMeasures();
    final words = columns.any((c) => c.role.words);
    final specs = [for (final c in columns) _specOf(c, words: words)];
    final place = math.max(0.0, available - gutter);
    return layoutColumnsWithGutter(
      widenToLabels(
        giveEmptyRoom(specs, [for (final c in columns) _emptyFloor(c)], place),
        [
          for (final c in columns)
            c.role != ColumnRole.mark && !_widths.containsKey(_widthKey(c))
                ? _oneLineWidths[c.label] ??= GridStyle.labelWidth(
                    context,
                    c.label,
                    oneLine: true,
                  )
                : 0,
        ],
        place,
      ),
      available,
      gutter,
      names: {
        for (final (i, c) in columns.indexed)
          if (c.role == ColumnRole.name) i,
      },
      labels: {
        for (final (i, c) in columns.indexed)
          i: c.role == ColumnRole.amount ? _floorOf(specs[i]) : _labelWidth(c),
      },
    );
  }

  /// The width of a column of numbers, which gives up none of it: a number is
  /// never cut.
  static double _floorOf(({double? width, int flex, double minWidth}) spec) =>
      spec.width ?? spec.minWidth;

  /// The least width that a measured column [c], empty in every row, may shrink
  /// to when it gives up room: its label in two lines ([giveEmptyRoom]). `null`
  /// if it has values or the user set its width.
  double? _emptyFloor(GridColumn<T> c) {
    if (!c.role.measured || _widths.containsKey(_widthKey(c))) return null;
    // 1 means empty in every row, 0 means it has a value (computed once per set
    // of rows)
    final empty = _rowsNow()['\u0001${c.id}'] ??=
        widget.rows.any((r) => c.value(r).isNotEmpty) ? 0 : 1;
    return empty == 1 ? _labelWidth(c) : null;
  }

  /// The width the layout gives [c] ([ColumnRole]): the user's own (a dragged
  /// edge), the width of a measured column (fixed while the table has [words]
  /// columns to take the rest), a mark, or a share of the rest.
  ({double? width, int flex, double minWidth}) _specOf(
    GridColumn<T> c, {
    required bool words,
  }) {
    if (_widths[_widthKey(c)] case final own?) {
      return (width: own, flex: c.flex, minWidth: 0);
    }
    return switch (c.role) {
      ColumnRole.text => (
        width: null,
        flex: c.flex,
        minWidth: math.max(DsGrid.textColumnMinWidth, _labelWidth(c)),
      ),
      // The text that identifies a row stays whole up to its readable words.
      ColumnRole.name => (
        width: null,
        flex: c.flex,
        minWidth: math.max(_labelWidth(c), _readable(c)),
      ),
      ColumnRole.mark => (
        width: DsGrid.markColumnWidth,
        flex: c.flex,
        minWidth: DsGrid.markColumnWidth,
      ),
      _ when words => (width: _measured(c), flex: c.flex, minWidth: 0),
      _ => (width: null, flex: 1, minWidth: _measured(c)),
    };
  }

  /// The widths of the measured columns ([ColumnRole.measured]) by
  /// [GridColumn.id], and of the labels by their text, valid for the columns
  /// and text scale they were measured with ([_measuredFor]); [_measuredRows]
  /// holds the rows. A measured width only grows while the table lives, so a
  /// list filtered while the user types, or loaded page by page, does not move
  /// its columns.
  final Map<String, double> _measuredWidths = {};
  final Map<String, double> _labelWidths = {};
  final Map<String, double> _oneLineWidths = {};
  final Map<String, double> _measuredNow = {};
  Object? _measuredFor;
  Object? _measuredRows;

  double _labelWidth(GridColumn<T> c) =>
      _labelWidths[c.label] ??= GridStyle.labelWidth(context, c.label);

  /// Forgets the measures taken for other columns or another scale of the
  /// text.
  void _keepMeasures() {
    final scope = (
      Object.hashAll([for (final c in widget.columns) c.id]),
      MediaQuery.textScalerOf(context),
    );
    if (_measuredFor == scope) return;
    _measuredFor = scope;
    _measuredWidths.clear();
    _labelWidths.clear();
    _oneLineWidths.clear();
  }

  /// The width of a measured column [c]: enough for its widest value, from the
  /// rows and [GridColumn.sample], in cell text, and for its label in two
  /// lines. The text is bold in a table whose rows have their own style
  /// ([DenseTable.rowTextStyle]: a row of totals or of a group is bold), and a
  /// state adds its badge. Values are measured once per set of rows, and only
  /// the longest ones of a column are laid out (with tabular figures a longer
  /// number is never narrower).
  double _measured(GridColumn<T> c) => _rowsNow()[c.id] ??= () {
    var w = _widest(c, sample: c.sample);
    if (c.role == ColumnRole.status && w > 0) {
      w += DsStatus.aroundLabel;
    }
    final now = math.max(w, _labelWidth(c));
    final kept = _measuredWidths[c.id] ?? 0;
    return _measuredWidths[c.id] = math.max(now, kept);
  }();

  /// The least width of a column a row is known by ([ColumnRole.name]):
  /// its widest value, but not wider than its readable words
  /// ([GridColumn.sample], else [DsGrid.readableName]). Grows only, as a
  /// measured width.
  double _readable(GridColumn<T> c) => _rowsNow()[c.id] ??= () {
    final words = c.sample ?? DsGrid.readableName;
    final readable = _labelWidths['\u0000$words'] ??= GridStyle.cellWidth(
      context,
      [words],
      emphasis: widget.rowTextStyle != null,
    );
    final now =
        math.min(_widest(c), readable) +
        (c.picture == null ? 0 : GridColumn._pictureRoom);
    final kept = _measuredWidths[c.id] ?? 0;
    return _measuredWidths[c.id] = math.max(now, kept);
  }();

  /// The widths measured for the current rows ([_measuredNow]) by
  /// [GridColumn.id]; cleared when the rows change.
  Map<String, double> _rowsNow() {
    final rows = (widget.rows, widget.rows.length);
    if (_measuredRows != rows) {
      _measuredRows = rows;
      _measuredNow.clear();
    }
    return _measuredNow;
  }

  /// The width, in cell text, of the widest value of [c] among the rows and
  /// [sample]. Values are measured once per set of rows ([_rowsNow]), and only
  /// the longest ones of a column are laid out (with tabular figures a longer
  /// number is never narrower).
  double _widest(GridColumn<T> c, {String? sample}) {
    final texts = <String>[?sample];
    var longest = 0;
    for (final r in widget.rows) {
      final t = c.value(r);
      if (t.length > longest) longest = t.length;
    }
    for (final r in widget.rows) {
      final t = c.value(r);
      if (t.length >= longest - 1) texts.add(t);
    }
    return GridStyle.cellWidth(
      context,
      texts,
      numeric: c.numeric,
      emphasis: c.strong || widget.rowTextStyle != null,
    );
  }

  Widget _header(BuildContext context, List<double> widths) {
    final current = sort;
    final style = GridStyle.of(context);
    // The right button on the header opens «Колонки…», «Сортувати за…» and
    // «Типові налаштування» (in a table whose columns the user chooses).
    return MenuClick(
      onMenu: choosesColumns ? openHeaderMenu : null,
      child: _headerRow(context, widths, current, style),
    );
  }

  Widget _headerRow(
    BuildContext context,
    List<double> widths,
    GridSort? current,
    GridStyle style,
  ) {
    return Container(
      height: _headerHeight,
      decoration: style.headerDecoration,
      foregroundDecoration: style.headerForeground(
        columns: GridStyle.columnEdges(widths),
      ),
      child: Row(
        children: [
          for (var i = 0; i < _shown.length; i++)
            SizedBox(
              width: widths[i],
              child: Stack(
                children: [
                  Positioned.fill(child: _headerCell(_shown[i], current)),
                  Positioned(
                    right: 0,
                    top: 0,
                    bottom: 0,
                    width: DsGrid.resizeHandleWidth,
                    child: _resizeHandle(_shown[i], widths[i]),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  // ---- the columns the user chooses ----------------------------

  /// Ids of the menu entries («Колонки…», «Типові налаштування», «Сортувати
  /// за…» of the header).
  static const columnsEntryId = 'table-columns';
  static const columnsDefaultsEntryId = 'table-columns-defaults';
  static const sortEntryId = 'table-sort';

  /// Whether the user chooses the columns of this table
  /// ([DenseTable.columnsPrefsId]).
  bool get choosesColumns => widget.columnsPrefsId != null;

  /// The user's choice; `null` means the default.
  ColumnView? _view;
  bool _viewRead = false;
  ProviderSubscription<Object?>? _viewSub;

  void _readView() {
    if (_viewRead) return;
    _viewRead = true;
    final id = widget.columnsPrefsId;
    if (id == null) return;
    final key = UiPrefKeys.columnView(id);
    _view = ColumnView.fromJson(_prefs?.get(key));
    try {
      // The value from the database may arrive after the table has started with
      // the browser cache (LayoutPrefs.restore), and «Колонки…» in another
      // place of the same table changes it.
      _viewSub = ProviderScope.containerOf(context, listen: false).listen(
        layoutPrefsProvider.select((m) => m[key]),
        (_, next) {
          if (!mounted) return;
          final view = ColumnView.fromJson(next);
          if (_sameView(view, _view)) return;
          _applyView(view);
        },
      );
    } on Object {
      // A bare widget test: the choice lives with the table.
    }
  }

  static bool _sameView(ColumnView? a, ColumnView? b) =>
      (a == null && b == null) ||
      (a != null &&
          b != null &&
          _sameList(a.order, b.order) &&
          a.hidden.length == b.hidden.length &&
          a.hidden.containsAll(b.hidden));

  static bool _sameList(List<String> a, List<String> b) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
  }

  /// The table's columns as [view] arranges them (`null` is the default), each
  /// marked as shown or not.
  List<ColumnChoice> _choicesOf(ColumnView? view) => ColumnView.apply(
    [for (final c in widget.columns) (key: c.key, label: c.displayName)],
    hiddenByDefault: {
      for (final c in widget.columns)
        if (c.hiddenByDefault) c.key,
    },
    view: view,
  );

  /// The columns the table shows: those the user chose, in that order
  /// ([DenseTable.columnsPrefsId]); otherwise [DenseTable.columns].
  List<GridColumn<T>> get viewColumns {
    if (!choosesColumns) return widget.columns;
    final byKey = {for (final c in widget.columns) c.key: c};
    final shown = [
      for (final c in _choicesOf(_view))
        if (c.shown) ?byKey[c.key],
    ];
    return shown.isEmpty ? widget.columns : shown;
  }

  /// The table's columns with the user's choice applied, for the chooser and a
  /// harness.
  List<ColumnChoice> get columnChoices => _choicesOf(_view);

  void _applyView(ColumnView? view) {
    setState(() {
      _view = view;
      // The positions of the columns moved: the cursor and the range of the
      // copying start over.
      _range.clear();
      _colChosen = false;
      _col = 0;
    });
  }

  /// Saves [view] for the user (`null` is the default view).
  void _setView(ColumnView? view) {
    _applyView(view);
    final id = widget.columnsPrefsId;
    if (id != null) _prefs?.set(UiPrefKeys.columnView(id), view?.toJson());
  }

  /// «Колонки…»: the user shows, hides and moves the columns.
  Future<void> openColumns() async {
    if (!choosesColumns) return;
    final defaults = _choicesOf(null);
    final result = await showColumnsDialog(
      context,
      columns: _choicesOf(_view),
      defaults: defaults,
    );
    if (!mounted) return;
    focusNode.requestFocus();
    if (result == null) return;
    final asDefault = _sameView(
      ColumnView.of(result.columns),
      ColumnView.of(defaults),
    );
    _setView(asDefault ? null : ColumnView.of(result.columns));
    if (result.reset) _resetWidths();
  }

  /// «Типові налаштування»: restores the columns of the table in their order,
  /// with their default widths.
  void resetColumns() {
    _setView(null);
    _resetWidths();
    focusNode.requestFocus();
  }

  void _resetWidths() {
    if (_widths.isEmpty) return;
    setState(_widths.clear);
    _saveWidths();
  }

  /// «Колонки…» and «Типові налаштування» for a menu of the table; none in
  /// the cards (a phone: the card of a row, no columns to choose).
  List<ActionMenuEntry> _columnEntries({bool dividerBefore = true}) =>
      !choosesColumns || _cards
      ? const []
      : [
          ActionMenuEntry(
            id: columnsEntryId,
            label: 'Колонки…',
            icon: DsIcons.columns,
            onPressed: () => unawaited(openColumns()),
            dividerBefore: dividerBefore,
          ),
          ActionMenuEntry(
            id: columnsDefaultsEntryId,
            label: 'Типові налаштування',
            icon: DsIcons.restore,
            onPressed: resetColumns,
          ),
        ];

  /// The header menu: the columns and sorting.
  List<ActionMenuEntry> _headerEntries() {
    final columns = _columnEntries(dividerBefore: false);
    if (columns.isEmpty) return const [];
    final sortKeys = AppCommands.byInput(context, keys: 'Ctrl+F6', touch: '');
    return [
      columns.first,
      if (widget.columns.any(_isSortable))
        ActionMenuEntry(
          id: sortEntryId,
          label: 'Сортувати за…',
          icon: DsIcons.sort,
          keys: sortKeys.isEmpty ? null : sortKeys,
          onPressed: () => unawaited(_openSortMenu()),
        ),
      ...columns.skip(1),
    ];
  }

  /// The menu of the header at [position] (global): the right button on
  /// the header, Shift+F10 in an empty table.
  void openHeaderMenu(Offset position) {
    final entries = _headerEntries();
    if (entries.isEmpty) return;
    focusNode.requestFocus();
    unawaited(showEntryMenu(context, position: position, entries: entries));
  }

  /// Where the menu of row [index] opens (global): under the row, as Shift+F10
  /// opens it. Used for a menu that a host opens for the row with its own key
  /// (Ins of «Пов'язані документи»).
  Offset menuPlaceOfRow(int index) =>
      _menuPlaceOf(widget.rows.isEmpty ? -1 : _positionOf(index));

  /// Where a menu opened from the keyboard appears: under the row at display
  /// [position] (in view), or under the header for `-1`.
  Offset _menuPlaceOf(int position) {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize) return Offset.zero;
    final scrolled = _scroll.hasClients ? _scroll.offset : 0.0;
    final top = _cards ? 0.0 : _headerHeight;
    final y = position < 0
        ? top
        : (top + (position + 1) * _rowExtent - scrolled).clamp(
            top,
            box.size.height,
          );
    return box.localToGlobal(Offset(DsGrid.cellPaddingX * 4, y));
  }

  // ---- column widths -------------------------------------------------

  /// Widths set by dragging the right edge of a header, by column key.
  /// Kept as `cols.<id>` ([_widthsIdOf]).
  final Map<String, double> _widths = {};
  bool _widthsRead = false;
  ProviderSubscription<Object?>? _widthsSub;

  String _widthKey(GridColumn<T> c) => c.id;

  /// The id under which the column widths are saved: [DenseTable.sortPrefsId],
  /// else [DenseTable.columnsPrefsId], else [DenseTable.semanticsId]. So a
  /// table whose order is not saved (the lines of a bank statement, the steps
  /// of the closing) keeps its widths like any other.
  String? get _widthsId => _widthsIdOf(widget);

  static String? _widthsIdOf(DenseTable<Object?> table) =>
      switch (table.sortPrefsId ?? table.columnsPrefsId ?? table.semanticsId) {
        final id? when id.startsWith('grid:') => id.substring(5),
        final id => id,
      };

  void _readWidths() {
    if (_widthsRead) return;
    _widthsRead = true;
    final id = _widthsId;
    if (id == null) return;
    final key = UiPrefKeys.columns(id);
    _takeWidths(_prefs?.get(key));
    try {
      // The value of the database may come after the table started with the
      // cache of the browser, as the choice of the columns ([_readView]).
      _widthsSub = ProviderScope.containerOf(context, listen: false).listen(
        layoutPrefsProvider.select((m) => m[key]),
        (_, next) {
          if (mounted) setState(() => _takeWidths(next));
        },
      );
    } on Object {
      // A bare widget test: the widths live with the table.
    }
  }

  void _takeWidths(Object? stored) {
    _widths.clear();
    if (stored is! Map) return;
    for (final e in stored.entries) {
      final w = e.value;
      if (e.key is String && w is num && w.isFinite && w > 0) {
        _widths[e.key as String] = w.toDouble();
      }
    }
  }

  void _saveWidths() {
    final id = _widthsId;
    if (id == null) return;
    _prefs?.set(
      UiPrefKeys.columns(id),
      _widths.isEmpty
          ? null
          : {for (final e in _widths.entries) e.key: e.value.roundToDouble()},
    );
  }

  /// Drag the right edge of a header to resize the column; a double click
  /// restores its default width.
  Widget _resizeHandle(GridColumn<T> c, double current) {
    final key = _widthKey(c);
    const min = DsGrid.markColumnWidth;
    return MouseRegion(
      cursor: SystemMouseCursors.resizeColumn,
      child: GestureDetector(
        key: ValueKey('colResize.$key'),
        behavior: HitTestBehavior.opaque,
        onHorizontalDragStart: (_) => _widths[key] = current,
        onHorizontalDragUpdate: (d) => setState(
          () => _widths[key] = math.max(
            min,
            (_widths[key] ?? current) + d.delta.dx,
          ),
        ),
        onHorizontalDragEnd: (_) => _saveWidths(),
        onDoubleTap: () {
          setState(() => _widths.remove(key));
          _saveWidths();
        },
      ),
    );
  }

  Widget _headerCell(GridColumn<T> c, GridSort? current) {
    final sortable = _isSortable(c);
    final key = sortable ? current?.keyOf(_keyOf(c)) : null;
    final content = GridHeaderLabel(
      c.label,
      maxLines: DsGrid.headerMaxLines,
      numeric: c.numeric,
      ascending: key?.ascending,
      rank: key == null ? null : current!.rankOf(_keyOf(c)),
    );
    if (!sortable) return content;
    // For the mouse only: in the semantics tree the header gives just its name.
    return Tooltip(
      message: _serverMode
          ? 'Сортувати за «${c.displayName}» (клацання — ↑/↓)'
          : 'Сортувати за «${c.displayName}» (клацання — ↑/↓'
                '${AppCommands.byInput(context, keys: ', Shift+клацання — наступним ключем', touch: '')})',
      excludeFromSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => _onHeaderTap(c),
          child: content,
        ),
      ),
    );
  }

  /// The empty state of a table: [DenseTable.emptyChild] or the message
  /// of [DenseTable.emptyText].
  Widget _empty() {
    if (widget.emptyChild case final child?) return Center(child: child);
    return EmptyState(message: widget.emptyText, dense: true);
  }

  /// The empty state in the middle of the visible part of the table
  /// ([viewWidth]), not of all its columns, so a table wider than its space
  /// keeps it in view while the columns scroll (otherwise «Історія затверджень»
  /// on a phone, 790 px of columns in 390 px, shows «Затверджені зв…» cut at
  /// the right edge).
  Widget _emptyInView(double viewWidth) {
    final empty = _empty();
    return ListenableBuilder(
      listenable: _hScroll,
      builder: (context, child) {
        final offset = _hScroll.hasClients ? _hScroll.offset : 0.0;
        return Align(
          alignment: Alignment.topLeft,
          child: Padding(
            padding: EdgeInsets.only(left: math.max(0, offset)),
            child: SizedBox(
              width: viewWidth,
              height: double.infinity,
              child: child,
            ),
          ),
        );
      },
      child: empty,
    );
  }

  Widget _body(
    BuildContext context,
    List<double> widths,
    GridStyle style,
    double viewWidth,
  ) {
    if (widget.rows.isEmpty) return _emptyInView(viewWidth);
    final focused = focusNode.hasFocus;
    final order = _order;
    final selectedIndex = selected;
    final gridId = widget._gridId;
    final edges = GridStyle.columnEdges(widths);
    final columns = _shown;
    // The cursor cell gets a frame only once the user has chosen a column.
    final cursorCol = _colChosen
        ? _col.clamp(0, math.max<int>(0, columns.length - 1))
        : -1;
    return Scrollbar(
      controller: _scroll,
      child: ListView.builder(
        controller: _scroll,
        itemExtent: DsGridSize.of(context).row,
        itemCount: widget.rows.length,
        itemBuilder: (context, p) {
          final i = order == null ? p : order[p];
          final row = widget.rows[i];
          final isSelected = i == selectedIndex;
          final bg = style.rowColor(selected: isSelected, focused: focused);
          final mark = style.rowForeground(
            selected: isSelected,
            focused: focused,
          );
          final rowStyle = widget.rowTextStyle?.call(context, row);
          return withSemanticsId(
            gridId == null ? null : '$gridId/$p',
            _rowGestures(
              context,
              i,
              AnimatedBuilder(
                animation: _markOf(row),
                builder: (context, cells) => Container(
                  decoration: style.rowBackground(
                    color: style.markedRowColor(bg, _markOf(row).value),
                    columns: edges,
                  ),
                  foregroundDecoration: mark,
                  child: cells,
                ),
                child: Row(
                  children: [
                    for (var c = 0; c < columns.length; c++)
                      withSemanticsId(
                        gridId == null ? null : '$gridId/$p/${columns[c].id}',
                        _selectable(
                          p,
                          c,
                          selected: _range.contains(p, c, columns.length),
                          cursor: isSelected && focused && c == cursorCol,
                          focused: focused,
                          style: style,
                          child: SizedBox(
                            width: widths[c],
                            child: Padding(
                              padding: DsGrid.cellPadding,
                              child: Align(
                                alignment: columns[c].numeric
                                    ? Alignment.centerRight
                                    : Alignment.centerLeft,
                                child:
                                    columns[c].builder?.call(context, row) ??
                                    _withPicture(
                                      columns[c].picture?.call(row),
                                      OverflowText(
                                        columns[c].value(row),
                                        tooltip: columns[c].tooltip?.call(row),
                                        style: style
                                            .cellText(
                                              numeric: columns[c].numeric,
                                            )
                                            .merge(rowStyle),
                                      ),
                                    ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          );
        },
      ),
    );
  }

  static Widget _withPicture(GlassIconData? picture, Widget text) =>
      picture == null
      ? text
      : Row(
          children: [
            GlassIcon(picture, size: GridColumn.pictureSize),
            const SizedBox(width: DsSpace.md),
            Expanded(child: text),
          ],
        );

  /// The cell at display position [p], column [c], with what copying needs: the
  /// fill of a [selected] range, the frame of the [cursor] cell (the column
  /// that ← → move), the press that sets the column or extends the range, and
  /// the mouse drag over it.
  Widget _selectable(
    int p,
    int c, {
    required bool selected,
    required bool cursor,
    required bool focused,
    required GridStyle style,
    required Widget child,
  }) => Listener(
    behavior: HitTestBehavior.translucent,
    onPointerDown: (event) => _onCellPointerDown(event, p, c),
    child: TableRangeMark(
      selected: selected,
      focused: focused,
      onDragOver: () => _onCellDragOver(p, c),
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          border: cursor && _columnCount > 1
              ? style.cellBorder(cursor: true)
              : null,
        ),
        child: child,
      ),
    ),
  );
}
