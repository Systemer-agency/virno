import 'package:material_ui/material_ui.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../tokens/ds_tokens.dart';

/// Geometry of a page body («Сторінки й
/// вкладки»): one gutter for lists, forms, settings and dashboards alike.
abstract final class DsPage {
  /// Gutter of a page body: between the window edge (or the title bar) and
  /// the content, which starts under the title of the page. Lists, forms,
  /// settings and reports use the same one.
  static const double gutter = DsSpace.xl;

  /// Padding of a page body: the [gutter] at the sides and below, and a small gap
  /// under the title, whose line has room of its own. `PageFrame(padded: true)`,
  /// or `ListView(padding: DsPage.body)` for a scrolling body.
  static const EdgeInsets body = EdgeInsets.fromLTRB(
    gutter,
    DsSpace.xs,
    gutter,
    gutter,
  );

  /// Gap between the cards, panels and blocks of a page body.
  static const double gap = DsSpace.lg;

  /// Gap between two sheets with titles of their own: the title belongs to the
  /// sheet under it, not to the one over it.
  static const double blockGap = DsSpace.xl;

  /// Padding of a toolbar row (filters, search) under the title bar.
  static const EdgeInsets toolbar = EdgeInsets.fromLTRB(
    gutter,
    DsSpace.xs,
    gutter,
    0,
  );

  /// Padding of a toolbar row inside a sheet, over the list of the sheet.
  static const EdgeInsets sheetToolbar = EdgeInsets.all(DsSpace.lg);

  /// Height of the title bar of a page.
  static const double titleBarHeight = 56;

  /// Padding of the title bar of a page.
  static const EdgeInsets titleBarPadding = EdgeInsets.symmetric(
    horizontal: DsSpace.xl,
    vertical: DsSpace.sm,
  );

  /// Readable width of a settings card or a form card in a wide window.
  static const double cardMaxWidth = 760;
}

/// Geometry of the workplace of a section («Робоче місце розділу»): the
/// «Створити» cards, the «Потребує уваги» tiles, the «Усе в розділі» index.
abstract final class DsWorkspace {
  // --- «Створити» (a grid of compact cells, not cards nor a row) ---

  /// The minimum height of a «Створити» cell in a wider window: an icon, a name
  /// of up to [actionGridLines] lines and the key. It is denser than a card and
  /// squarer than a toolbar button (not one long row). A name that needs more
  /// room (with larger text) makes its row taller.
  static const double actionHeight = 44;

  /// The minimum width of a «Створити» cell. The grid has as many equal-width
  /// columns as fit (`auto-fill`, as [signalLineMinWidth]), and fewer when a
  /// displayed name would not fit whole in [actionGridLines] lines (in
  /// [actionRowLines] if all the cells then stand in one row).
  static const double actionTileMinWidth = 168;

  /// Rows of «Створити» cells in a wider window; what does not fit goes behind
  /// «Ще N ▾» in the last cell.
  static const int actionRows = 2;

  /// Lines the name of a «Створити» cell takes before «…» (on a phone and a
  /// wider window alike).
  static const int actionGridLines = 2;

  /// Lines of the names when a third one keeps every cell in one row: five long
  /// names side by side, not four and one alone under them.
  static const int actionRowLines = 3;

  /// Buttons «Створити» in the grid of a phone before «Ще N» (two rows of
  /// two).
  static const int actionGridShown = 4;

  /// Width of the ring around a focused button «Створити».
  static const double focusRing = 2;

  /// The least width of the key cap of a button «Створити».
  static const double keyCap = 18;

  /// How strong the edge of a key cap is against the text of its button.
  static const double keyCapEdge = 0.28;

  /// How strong the fill of a key cap is against the text of its button.
  static const double keyCapFill = 0.07;

  // --- «Потребує уваги» ---------------------------------------------------

  /// The minimum width of a line: the sheet has as many columns of lines as fit,
  /// all equally wide.
  static const double signalLineMinWidth = 340;

  /// The minimum height of a line: the number, the name and a sentence under it.
  /// A longer name or sentence makes the line taller.
  static const double signalLineHeight = 48;

  /// Lines the name of a line takes before «…» (it is whole in the label read
  /// aloud and in «що рахує»).
  static const int signalLabelLines = 2;

  /// Lines the sentence takes before «…» (it is whole in its tooltip).
  static const int signalTextLines = 2;

  /// Rows of the sheet shown before «Ще N».
  static const int signalRows = 2;

  /// Rows of a phone shown before «Ще N».
  static const int signalsPhone = 4;

  /// The least width of the block of the tone with the number, so that names start
  /// at the same position beside one-digit and three-digit numbers.
  static const double signalNumberMin = 24;

  /// The height of that block: the tone is a small block, not a fill of the line.
  static const double signalNumberBlock = 28;

  // --- the title bar ------------------------------------------------------

  /// Side of the section icon before the section name.
  static const double sectionBadge = 26;

  /// Width of the section search field in the title bar.
  static const double searchWidth = 340;

  // --- «Усе в розділі» ----------------------------------------------------

  /// The page body width from which the index stands at the start of the page, as
  /// the contents of the section; in a narrower body it goes below.
  static const double sideFrom = 900;

  /// The contents take this fraction of the body …
  static const double sideFraction = 1 / 4;

  /// … but never narrower …
  static const double sideMinWidth = 256;

  /// … nor wider.
  static const double sideMaxWidth = 340;

  /// The least width of a column of groups of the index: the columns
  /// follow the width alone, never the number of the entries («"Усе
  /// в розділі" часом дві колонки займає, часом одну»).
  static const double indexGroupMinWidth = 240;

  /// Gap between the columns of groups.
  static const double indexColumnGap = DsSpace.xxl;

  /// The most columns of groups.
  static const int indexMaxColumns = 4;

  /// Height of an entry of the index (the mouse and the keyboard).
  static const double indexRow = 28;

  /// Padding of the index card.
  static const double indexPadding = DsSpace.lg;

  /// Gap between the groups of a column of the index.
  static const double indexGroupGap = DsSpace.lg;

  /// Columns of groups of the index [width] wide: by the width alone.
  static int indexColumns(double width) =>
      ((width + indexColumnGap) / (indexGroupMinWidth + indexColumnGap))
          .floor()
          .clamp(1, indexMaxColumns);

  /// Width of the search results of a section, under its field.
  static const double searchResultsWidth = 520;

  /// Rows of «Нещодавні» kept in a window too low for them: then the main
  /// column scrolls.
  static const int recentMinRows = 5;

  /// Rows of height «Нещодавні» keep with fewer documents (the line of an
  /// empty table fits).
  static const int recentEmptyRows = 3;

  /// The most rows of «Нещодавні» over the index under them (a tablet, a
  /// narrow window): the table is as high as its rows, the rest is in the
  /// journal.
  static const int recentBelowRows = 10;

  /// The least height of «Нещодавні»: its title, the header of the table
  /// and [recentMinRows] rows.
  static const double recentMinHeight =
      DsSize.touchTarget + DsSize.gridHeader + recentMinRows * DsSize.gridRow;

  /// Gap between the blocks of the main column.
  static const double blockGap = DsSpace.xl;

  /// Gap between the title of a block and its content.
  static const double titleGap = DsSpace.md;

  // --- a phone and a tablet --------

  /// The minimum number of «Нещодавні» rows on a tablet held upright, where the
  /// index goes below them: the table takes the rest of the first screen, but
  /// never fewer rows than this.
  static const int recentTabletMinRows = 6;

  /// The least height of «Нещодавні» on a tablet held upright.
  static const double recentTabletMinHeight =
      DsSize.touchTarget +
      DsSize.gridHeader +
      recentTabletMinRows * DsSize.gridRow;

  /// The latest documents a phone shows as cards.
  static const int recentPhoneCards = 5;

  /// Height of a row that a finger opens on a phone (a signal, an action of the
  /// «Створити» sheet, a search result). It is above [DsSize.touchTarget] and
  /// fits two lines of text.
  static const double touchRow = 56;

  /// Height of the floating button «Створити» of a phone (Material 3
  /// extended FAB) and the side of its circle when it is folded.
  static const double fabHeight = 56;

  /// Gap between the floating button and the edges of the page (the safe
  /// area of the window is already outside the page, `WindowFrame`).
  static const double fabMargin = DsSpace.xl;

  /// Room left below the last block of a phone page, so the floating button
  /// never covers it.
  static const double fabClearance = fabHeight + 2 * fabMargin;

  /// The badge of a number shows at most four digits («1 234»); a larger
  /// number reads «9 999+».
  static const int signalCountMax = 9999;

  /// How much of the index under «Нещодавні» shows at the bottom of the first
  /// screen of a tablet held upright: the gap, the padding of its card and the
  /// title «Усе в розділі», so a touch user sees there is more below the table.
  static const double indexPeek =
      DsWorkspace.blockGap + DsSpace.xl + DsSize.touchTarget;
}
