/// Design tokens of the client: the only place where sizes are defined.
///
/// The theme (`core/theme/app_theme.dart`) and the design-system components
/// (`core/ui/ds/`) read their numbers from here; features never set their own
/// font size, padding or control height. The scale is deliberately small, for a
/// dense accounting workstation in the spirit of BAS/1С.
///
/// Colours belong to the themes (`ds/themes/`); the only raw colours here are
/// those of the paper sheet ([DsPaper]), which no theme changes. Screens take
/// colours from the `ColorScheme` (with `StatusTone` for meaning,
/// `ds_tone.dart`) and `DsColors`.
library;

import 'dart:ui' show Color, FontFeature, FontWeight, Size;

import 'package:flutter/animation.dart' show Curve, Cubic, FlippedCurve;
import 'package:flutter/widgets.dart' show BuildContext, MediaQuery;

/// Spacing scale: paddings, gaps between controls, insets.
abstract final class DsSpace {
  static const double xxs = 2;
  static const double xs = 4;
  static const double sm = 6;
  static const double md = 8;
  static const double lg = 12;
  static const double xl = 16;
  static const double xxl = 24;
}

/// Corner radii of the default theme «virno». A radius is a token of
/// the theme (`DsShape.of(context).radiusControl` …): screens and components
/// take it from there, so another theme can change it. These constants are
/// the values of «virno» (`DsShape.virno`) and the thin [bar], which no theme
/// changes; the architecture test `theme_tokens_test.dart` allows only
/// [bar] outside the design system's tokens and the theme.
abstract final class DsRadius {
  /// Thin bars: the grip of a divider, a progress bar.
  static const double bar = 1;

  /// A small mark: a key cap, a status label, a counter, a tooltip.
  static const double mark = 8;

  /// Buttons, fields, entries of the side panel, small tiles.
  static const double control = 16;

  /// Tiles: cards, panels, tables.
  static const double card = 26;

  /// Dialogs.
  static const double dialog = 30;

  /// The coloured sheet of a section beside the menu.
  static const double page = 34;
}

/// Widths of a line.
abstract final class DsLine {
  /// Between rows and around a sheet.
  static const double rule = 1;

  /// Above a total, around what is chosen and around a focused field, always ink.
  static const double block = 2;

  /// The ring of the keyboard focus around a button.
  static const double focus = 3;
}

/// Font sizes. Everything a user types or reads in a form is [body].
abstract final class DsFontSize {
  /// Counters and badges in a tight box (menu counters, status badges).
  static const double small = 12;

  /// Captions, helper and error text under fields, grid headers.
  static const double caption = 13;

  /// Body text, field text (typed, read-only and reference display alike).
  static const double body = 14;

  /// Long reading: articles of the built-in help («Можливості програми»).
  static const double reading = 15;

  /// Block and dialog titles.
  static const double title = 17;

  /// Page titles in a low window, which has no room to spare.
  static const double headlineLow = 20;

  /// Page titles.
  static const double headline = 26;

  /// The one figure or sentence a page is about: an amount of the dashboard.
  static const double display = 34;
}

/// Font weights, the three of the brand book and no other: text is [regular], a
/// label or a total is [strong], a heading and the figure a block is about is
/// [heading].
abstract final class DsFontWeight {
  static const regular = FontWeight.w400;
  static const strong = FontWeight.w600;
  static const heading = FontWeight.w700;
}

/// Font families and figure features.
abstract final class DsFont {
  /// The font of the text in every theme: «Virno Sans», cut out of Onest, the
  /// font of the brand book (pubspec.yaml). Its line metrics
  /// are those of Liberation Sans and its figures are of one width, so a line of
  /// text and a column of amounts take the same room as in the print forms.
  static const text = 'Virno Sans';

  /// The font of a page title and of a large amount ([DsFontSize.headline] and
  /// larger): «Virno Display», cut out of Unbounded, the second font of the brand
  /// book. It has one weight, [DsFontWeight.heading].
  static const display = 'Virno Display';

  /// The font of what [text] lacks (italics, a character outside its subset),
  /// also the font of the print forms: Liberation Sans.
  static const fallback = 'Liberation Sans';

  /// The tracking of [display], a share of the font size: its wide letters stand
  /// close.
  static const double tight = -0.045;

  /// Machine text: XML, JSON, codes of a file, hashes.
  static const mono = 'monospace';

  /// Figures of equal width: numeric columns, totals, amounts.
  static const tabularFigures = [FontFeature.tabularFigures()];
}

/// Line heights in logical pixels. A fixed line box keeps a field's height
/// independent of the font's own ascent/descent, so a `TextField` and an
/// `InputDecorator` with a `Text` child come out identical.
abstract final class DsLineHeight {
  static const double body = 20;

  /// A caption and the helper or error text under a field.
  static const double caption = 18;

  /// A page title.
  static const double headline = 32;

  /// The figure a page is about.
  static const double display = 40;
}

/// Control and icon sizes.
abstract final class DsSize {
  /// Height of the box of every single-line form field (text, number, date,
  /// period, reference, account, choice, read-only display, search) and of a
  /// checkbox field. The name of a field stands over its box ([fieldLabel]).
  static const double control = 40;

  /// Row of a grid (lists, document tables, reports); also the box of an
  /// inline grid cell editor. This is «Звичайна» of «Щільність таблиць», the
  /// default; a grid reads the chosen height from the theme (`DsGridSize`).
  static const double gridRow = 36;

  /// Header row of a grid, «Звичайна».
  static const double gridHeader = 38;

  /// Row and header of «Щільна»: more rows in sight.
  static const double gridRowDense = 28;
  static const double gridHeaderDense = 30;

  /// Square of a button inside a field (calendar, «…», clear).
  static const double fieldButton = 24;

  /// Icon inside a field: search prefix, the glyph of a field button.
  static const double fieldIcon = 18;

  /// Arrow of a choice (dropdown) field.
  static const double dropdownIcon = 20;

  /// The explanation of the variant under the cursor at the bottom of an
  /// open choice list (`DsDropdownField.optionHint`): three lines of a
  /// caption with the gaps around them.
  static const double dropdownHint = 3 * DsLineHeight.body + 2 * DsSpace.sm;

  /// Height of every button (filled, outlined, text, icon, split,
  /// segmented): the same as a field, so buttons and fields of one toolbar
  /// line up.
  static const double button = control;

  /// Height of a button in a row of commands (`ActionBar`: the title bar of a
  /// page, the line over a list): that of every button, so a command and the
  /// box of a field beside it are one line.
  static const double barButton = button;

  /// The side of a button where the chrome takes too much of the window: the
  /// title bar of a page in a low window, and a narrow top bar.
  static const double compactButton = 34;

  /// Narrowest text button: «OK» does not shrink to a sliver.
  static const double buttonMinWidth = 64;

  /// Square of a dense icon button inside a grid row or a panel header.
  static const double iconButtonDense = fieldButton;

  /// The minimum square for a finger press (Material: 48 dp,
  /// `kMinInteractiveDimension`). An icon button that asks for it
  /// (`ToolbarIconButton.touchTarget`) takes it in touch mode; the mouse keeps
  /// the dense sizes above.
  static const double touchTarget = 48;

  /// The room of the name over the box of a field: its line and the gap under
  /// it. Material counts it the same way (4 + the size of the name).
  static const double fieldLabel = 4 + DsFontSize.caption;

  /// Height of a tab of a `TabBar`.
  static const double tab = 40;

  /// A tile of the bar over the page (the organization, the month, the search),
  /// and a smaller one in a narrow window.
  static const double barTile = 46;
  static const double barTileDense = 40;

  /// The same in a low window ([DsBreakpoint.isLowWindow]), which a mouse works.
  static const double barTileLow = 36;

  /// The bar over the page with the room over its tiles.
  static const double topBar = 64;

  /// The same bar in a low window ([DsBreakpoint.isLowWindow]).
  static const double topBarLow = 46;

  /// The bar at the bottom of a phone (`PhoneBar`).
  static const double phoneBar = 76;

  /// Widest tooltip: a long reason wraps instead of crossing the window.
  static const double tooltipMaxWidth = 420;

  /// Height of the small preview of a screenshot (the bug report dialog).
  static const double screenshotPreview = 140;

  /// Side of the block of the accent behind a pictogram (`IconMark`).
  static const double iconMark = 26;

  /// The mark of an empty state: the one icon of an empty space.
  static const double iconMarkLg = 52;

  /// Icon sizes. [iconMd] is the icon of every button and menu entry.
  static const double iconSm = 16;
  static const double iconMd = 18;
  static const double iconLg = 24;

  /// The icon of a block, before its title.
  static const double iconTitle = 20;

  /// Large pictogram of an empty state or a warning dialog.
  static const double iconXl = 32;
}

/// Geometry of a form laid out on the field grid (`core/ui/form_grid`, «Сітка
/// форми»).
///
/// A form is columns of groups; a column is a row of equal **tracks**, and a
/// field spans whole tracks, so every field edge of a column lies on one of a
/// few vertical lines. The numbers:
///
/// * [track]: the narrowest track; a date with its calendar button, an amount
///   «1 234 567,89», a 10-digit code and a label of 26 characters fit into one;
/// * a column of groups is at least [columnTracks] tracks ([columnMinWidth] =
///   496 px, the column of a two-column form of BAS/1С on a laptop): S is a
///   third of it, M two thirds;
/// * the form gets as many columns as fit, up to [maxColumns]: two from 1016 px
///   of form width, three from 1536, four from 2056 (a window of 1280, 1920 and
///   2560 px with the side menu open); a wider window makes the columns wider,
///   so they get more tracks, not wider fields;
/// * below [columnMinWidth] the form is **narrow**: one column of 2 tracks
///   (from 332 px) or of 1, and a span wider than the column takes the whole
///   row.
abstract final class DsForm {
  /// Narrowest track of the grid.
  static const double track = 160;

  /// Tracks of a column of groups in a form of several columns (the least
  /// number of tracks a column of a wide form has).
  static const int columnTracks = 3;

  /// Field spans in tracks: S for a date, a number, a short code, a time; M for
  /// a reference, a choice, a checkbox, a string. A multi-line text takes the
  /// whole row of its column.
  static const int spanS = 1;
  static const int spanM = 2;

  /// Gap between the fields of a row and between the rows of a group. The name
  /// of a field stands over its box but is part of the field, so the rows need
  /// no room for labels between them.
  static const double gap = DsSpace.md;

  /// Gap between the columns of groups.
  static const double columnGap = DsSpace.xxl;

  /// Gap between the groups of a column.
  static const double groupGap = DsSpace.xl;

  /// Most columns of groups, however wide the window is.
  static const int maxColumns = 4;

  /// Narrowest column of groups; a form narrower than it is narrow.
  static const double columnMinWidth =
      columnTracks * track + (columnTracks - 1) * gap;

  /// Height of the title row of a group (the title and the gap under it).
  static const double groupTitle = DsLineHeight.body + DsSpace.md;

  /// The width of a field that its label cannot use: for a label, the paddings;
  /// for a checkbox field, the box and its gap. A field is widened until its
  /// label fits beside them.
  static const double labelChrome = 24;
  static const double checkboxChrome = 44;

  /// What the first button inside a field takes from the label besides
  /// [labelChrome] (the button stands in place of the padding), and what every
  /// further one takes. The name stands over the box, but Material keeps it
  /// between the buttons of the box, so they take from it too.
  static const double labelButton =
      DsSize.fieldButton + DsSpace.xs - DsSpace.md;
  static const double labelNextButton = DsSize.fieldButton;

  /// The room a vertical scroll view of fields keeps above its first row: the
  /// thick outline of a field with the keyboard must not be clipped («Діалоги» і
  /// «Форми»).
  static const double labelRoom = DsSpace.xs;

  /// Scale of a field label relative to the label style of the theme (the
  /// style Material draws a label above the value with).
  static const double floatingLabelScale = 0.75;

  /// The average width of a character in a floating label and a checkbox label,
  /// used to estimate a label that is not measured (the layout rules in tests);
  /// a capital letter counts as [capitalChars] characters.
  static const double labelChar = 6.2;
  static const double checkboxChar = 7.3;
  static const double capitalChars = 1.3;

  /// Least height the table parts of a form keep when its fields are
  /// taller than the window: the tabs, the grid header and five rows.
  static const double tableMinHeight =
      DsSize.tab + DsSize.gridHeader + 5 * DsSize.gridRow + DsSpace.xl;

  /// [tableMinHeight] with a grid header [header] and rows [row] high (the
  /// dense table parts of a low window).
  static double tableMinHeightFor({
    required double header,
    required double row,
  }) => DsSize.tab + header + 5 * row + DsSpace.xl;

  /// The number of rows of a form's main table that a low window (1280×700)
  /// keeps in view (at least 8 rows): the header of the form scrolls above
  /// them, and the panel under the form takes what is left.
  static const int tableBudgetRows = 8;

  /// Height of the footer of a document form (the comment and the totals,
  /// `FormBody.footer`): one control and its paddings.
  static const double footerInSight =
      DsSize.fieldLabel + DsSize.control + DsSpace.md + DsSpace.lg + DsSpace.xs;

  /// The same in a low window, where the label of the comment stands beside its
  /// box and the divider of the panel gives the space below.
  static const double footerInSightLow = DsSize.control + DsSpace.lg;

  /// Minimum height of the panel under the fields of a catalog card (its
  /// divider `split.catalogCard.<type>`, `SplitPane.minSecond`): the tabs, two
  /// rows of controls (the period and the buttons of «Проводки», the title of a
  /// report or of «Договори»), the grid header, three rows and the totals row,
  /// with the padding of the table. With a share of 0.3 a low window (1280×700)
  /// and a phone would leave the panel only its tabs and the header of the
  /// table. A window too low for both the panel and the fields collapses the
  /// panel.
  static const double panelInSight =
      DsSize.tab +
      2 * (DsSize.fieldLabel + DsSize.control + DsSpace.lg) +
      2 * DsSize.gridHeader +
      3 * DsSize.gridRow +
      2 * DsSpace.lg +
      DsSpace.xl;

  /// The same on a phone, where the bar at the bottom takes its height from the
  /// page: the table of the panel scrolls sooner, and the panel stays in sight.
  static const double panelInSightPhone = panelInSight - DsSize.phoneBar;

  /// Minimum height of a side panel of a catalog card without tabs: a title
  /// with its button, the grid header and three rows (the status of «Дія Сіті»
  /// of an organization, `CatalogExtension.sideMin`). [panelInSight] would keep
  /// such a panel half empty and leave the fields of the card about 290 px at
  /// 1280×700 (the table of the КВЕД under it).
  static const double statusPanelInSight =
      DsSize.control +
      DsSpace.lg +
      DsSize.gridHeader +
      3 * DsSize.gridRow +
      DsSpace.xl;

  /// Height of a document's table parts kept in view when the document header
  /// is taller than the window allows, for table parts of at most [rows] rows of
  /// height [row], under a grid [header] of that height (one line by default):
  /// the tabs (with
  /// «Додати рядок»), the grid header and the rows plus room for the next one,
  /// up to [tableBudgetRows]. That is one row for an empty table, two for a
  /// table with one row (the document header gets more room while the table is
  /// short) and eight for a long one. Without [roomForNext] a short table gets
  /// only its rows (at least one): a document that takes no more rows. The
  /// header scrolls above them (`FormBody.restInSight`).
  static double tableInSightFor(
    int rows, {
    double header = DsSize.gridHeader,
    double row = DsSize.gridRow,
    bool roomForNext = true,
  }) =>
      // The gap under the tabs, and the margins and frame of the table part
      // card.
      DsSize.tab +
      DsSpace.xl +
      header +
      (roomForNext ? rows + 1 : rows).clamp(1, tableBudgetRows) * row;
}

/// Window widths (logical pixels) at which a screen lays itself out for a phone
/// or a narrow tablet, following the window size classes of Material 3: compact
/// below [phone], medium from [phone] to [narrowTablet], expanded from there (a
/// tablet held in landscape, every desktop window). These numbers are defined
/// only here; the desktop widths where a screen changes (the side menu at 1100,
/// the title of a page at 1366, the top bar at 1440) stay with their
/// components.
abstract final class DsBreakpoint {
  /// A window narrower than this is a phone (Material 3 «compact»: 390 px
  /// held upright).
  static const double phone = 600;

  /// A window narrower than this and not a phone is a narrow tablet
  /// (Material 3 «medium»: 820 px held upright).
  static const double narrowTablet = 840;

  /// A phone: the window is narrower than [phone].
  static bool isPhone(double width) => width < phone;

  /// A phone or a narrow tablet: the window is narrower than
  /// [narrowTablet].
  static bool isNarrow(double width) => width < narrowTablet;

  /// A window lower than this is a phone held in landscape: the compact height
  /// class of Material 3 (< 480 dp; a phone on its side is 390–430 high). The
  /// desktop minimum (1280×700) is above it.
  static const double compactHeight = 480;

  /// A window lower than this, such as a laptop's browser, has no room for
  /// [DsForm.tableBudgetRows] rows of «Звичайна» density under the header of a
  /// document: its table parts are then dense.
  static const double lowHeight = 800;

  /// Whether the window is that of a phone, held either way: narrower than
  /// [phone] or lower than [compactHeight]. Then the shell hides its side menu
  /// under «☰», a title bar keeps one line of buttons (`ActionFold`), and
  /// dialogs and cards fill the window as pages (`DsDialog.fillsScreen`).
  static bool isCompactWindow(Size window) =>
      isPhone(window.width) || window.height < compactHeight;

  /// Whether [window] is low and not a phone's, like a laptop's browser: a
  /// document and a full-size dialog give the height of their chrome to their
  /// content. A phone keeps the sizes of a finger.
  static bool isLowWindow(Size window) =>
      window.height < lowHeight && !isCompactWindow(window);

  /// Whether [window] is that of a phone held sideways: the bars over and under
  /// its page are lower.
  static bool isPhoneAside(Size window) => window.height < compactHeight;
}

/// Opacities that are not colours of a theme.
abstract final class DsOpacity {
  /// The white of a quiet button on the colour of a section.
  static const double onGround = 0.66;

  /// A line on the colour of a section.
  static const double lineOnGround = 0.28;

  /// The white of a tile on the green of a work that is done.
  static const double glassOnDone = 0.3;

  /// The scrim under a layer over the page (the drawer «☰», a side panel of a
  /// module over the page): `ColorScheme.scrim` at this opacity once the layer
  /// is fully in (Material 3: 32 %).
  static const double scrim = 0.32;

  /// The barrier under a dialog: a little deeper than under a drawer, so that
  /// the white sheet of the dialog stands apart from the white cards of the
  /// page.
  static const double dialogScrim = 0.42;

  /// The ink of what does not answer now (the arrow of a locked list), over the
  /// colour it stands on (Material 3: 38 %).
  static const double disabled = 0.38;
}

/// Durations of the reactions and motion of the interface.
///
/// The rule: motion is **light and short**. A motion lasts long enough for the
/// eye to follow where a thing came from and where it went, and not a moment
/// longer, because the accountant sees it hundreds of times a day; it never
/// delays the next action: input continues during it and no typed key is lost.
/// Every motion fits 150–300 ms (the longer the way, the longer the motion); an
/// element that leaves takes less time than one that comes in. The one exception
/// is the check mark ([check]), the signature of the product. With system
/// animations off every motion takes no time: a widget takes a duration through
/// [DsMotion.of]. The curves are in [DsMotion]; nothing outside the design
/// system writes its own motion duration or curve
/// (`test/architecture/motion_style_test.dart`).
abstract final class DsDuration {
  /// Hover time before a tooltip appears. It applies through the theme to every
  /// tooltip of the program; no tooltip sets its own wait
  /// (`test/architecture/hover_style_test.dart`). Hover feedback is as small as
  /// possible (DsHover): a tooltip appears only for a resting mouse, not a
  /// passing one, and only where a thing is unclear without it (an icon without
  /// a label, a cut text).
  static const tooltipWait = Duration(milliseconds: 700);

  /// The page of an object (a document, a card of a catalog) opens over the page
  /// it was opened from: it is uncovered from its left edge to its right one
  /// (`PageWipeTransitionsBuilder`), as the check mark is written, and its
  /// content does not move. The content of the object is built when the page has
  /// come in (`PageEntrance`), so every millisecond here is waited for at every
  /// opening.
  static const pageOpen = Duration(milliseconds: 200);

  /// The page of an object going back: the mirror of [pageOpen], shorter, as
  /// for anything that leaves.
  static const pageClose = Duration(milliseconds: 150);

  /// A side panel of a module (`ShellDockArea`) comes in from the right edge,
  /// beside or over the page, and takes the whole window on a phone. The panel
  /// travels, so it takes longer than a page ([pageOpen]), with
  /// [DsMotion.dockCurve].
  static const dockOpen = Duration(milliseconds: 280);

  /// The side panel going back to the right edge, with
  /// [DsMotion.dockReverseCurve].
  static const dockClose = Duration(milliseconds: 220);

  /// A card or a section opening: its content unfolds below its title (the card
  /// of a table row, an expandable card, a group of a form). An on-screen
  /// change of size, with [DsMotion.standard].
  static const expand = Duration(milliseconds: 220);

  /// A card or a section folds back to its title: shorter than [expand], with
  /// [DsMotion.standard].
  static const collapse = Duration(milliseconds: 180);

  /// A row or a card appearing where it was added (a new row of a table, a new
  /// card): it grows from nothing and becomes visible ([DsMotion.enter]). Long
  /// enough to see that something was added.
  static const itemIn = Duration(milliseconds: 220);

  /// A row or a card being removed: it fades and folds away ([DsMotion.exit])
  /// before its neighbour moves up or opens, so the removal is seen as a
  /// separate event.
  static const itemOut = Duration(milliseconds: 180);

  /// The content of a page becoming visible when it is first shown
  /// (`DsEnter`, [DsMotion.enter]): a page does not flash in, and nothing on it
  /// moves. The content is laid out, readable and clickable from the first
  /// frame, so it delays nothing.
  static const blockIn = Duration(milliseconds: 150);

  /// A dialog appears over the screen (a desktop or a tablet window): a
  /// short way, it scales up a little and becomes visible
  /// ([DsMotion.enter]).
  static const dialogOpen = Duration(milliseconds: 200);

  /// A dialog closing: shorter than [dialogOpen] ([DsMotion.exit]).
  static const dialogClose = Duration(milliseconds: 150);

  /// A dialog that fills the window of a phone (`DsDialog.fillsScreen`) and a
  /// bottom sheet (`AppSheet`) slide up from the bottom edge over the whole
  /// height of the window, so they take as long as a side panel ([dockOpen]),
  /// with [DsMotion.sheetCurve].
  static const sheetOpen = dockOpen;

  /// The dialog of a phone and a bottom sheet slide back down: as a side panel
  /// going back ([dockClose]).
  static const sheetClose = dockClose;

  /// A banner appears above the content (the working period, «Оновити
  /// програму», a note over a form): the content under it moves down, as a
  /// section opening ([expand]).
  static const bannerIn = expand;

  /// A banner going away while the content moves back up ([collapse]).
  static const bannerOut = collapse;

  /// The side menu of a phone (the drawer «☰», `ShellDrawer`) slides in from
  /// the left edge over the page. The way is short (the 200 px of the menu), so
  /// it takes as long as an opening section ([expand]), with
  /// [DsMotion.standard]; its scrim comes with it.
  static const drawerOpen = expand;

  /// The drawer slides back to the left edge: shorter ([collapse]), with
  /// [DsMotion.standardReverse].
  static const drawerClose = collapse;

  /// The side menu changing between its panel of icons and its panel with
  /// labels (the window crosses 1100 px, a dock opens beside the page): the
  /// width animates like a section opening and folding ([expand]), with
  /// [DsMotion.standard].
  static const navResize = expand;

  /// The mark of the selected section sliding to another entry of the side menu:
  /// a way of a few entries, as long as a side panel ([DsMotion.standard]).
  static const navSelect = dockOpen;

  /// The check mark appearing, from its left end to its right one, as a hand
  /// writes it ([DsMotion.check]): the signature motion of the product, the one
  /// thing that takes its time. It answers an action (a document posted, a
  /// payment checked, a month closed) or completes the logo once.
  static const check = Duration(milliseconds: 420);

  /// The avatar of the assistant changing its expression, with
  /// [DsMotion.standard].
  static const avatarMood = expand;

  /// The avatar closes its eyes and opens them again.
  static const avatarBlink = Duration(milliseconds: 240);

  /// One breath of the avatar; a glance aside and a blink fall within it.
  static const avatarBreath = Duration(milliseconds: 3200);

  /// The avatar lies still after a breath, as people do, so the window rests
  /// too.
  static const avatarPause = Duration(milliseconds: 1400);

  /// The pause when nothing has happened for a while, and between the blinks of
  /// an avatar too small for its breath to be seen.
  static const avatarLongPause = Duration(seconds: 7);

  /// The avatar raises its hand, waves twice and puts it down: once, when its
  /// panel opens.
  static const avatarWave = Duration(milliseconds: 2600);

  /// The avatar speaks: once, when an answer comes.
  static const avatarTalk = Duration(milliseconds: 2200);

  /// The avatar shakes its head: once, when something went wrong.
  static const avatarShake = Duration(milliseconds: 700);

  /// One turn of the ring round the avatar while the assistant works on an
  /// answer: the one motion that repeats without a rest.
  static const avatarWork = Duration(milliseconds: 2400);

  /// The «just changed» mark appearing on a row, a field or a block (after a
  /// save, after a copy): quick, so it is noticed immediately (short3).
  static const highlightIn = Duration(milliseconds: 150);

  /// How long the «just changed» mark stays before it fades.
  static const highlightHold = Duration(milliseconds: 1500);

  /// The «just changed» mark fading: slowly, so the eye notices where it was
  /// (long3).
  static const highlightFade = Duration(milliseconds: 550);

  /// A smooth scroll to a target (`Scrollable.ensureVisible`,
  /// `ScrollController.animateTo`): a field with an error, a heading of the
  /// help, a step of the month closing. With [DsMotion.standard].
  static const scroll = Duration(milliseconds: 300);

  /// Tabs switch: the index tab moves to the shown one ([DsMotion.standard]); the
  /// content changes at once.
  static const tab = Duration(milliseconds: 180);

  /// A quiet sign of work over data that stays on screen fades in and out
  /// (`BusyBar(fade: true)`, a list reloading), with [DsMotion.standard]. The
  /// data itself never waits: it replaces the previous content immediately
  /// (`DsDataSwitcher`).
  static const dataIn = Duration(milliseconds: 180);

  /// Not a motion: how long a load may take before its indicator appears (the
  /// spinner of a page or a block, «…» in place of a value; `DsLoadingDelay`,
  /// `LoadingIndicator`, `CompactLoading`). Data that arrives sooner fills the
  /// empty place immediately, as if it had always been there, so no spinner or
  /// skeleton flashes on every click. 400 ms is the Doherty threshold: a faster
  /// response feels immediate and needs no indicator, while past it the user
  /// needs to see that the work continues. The local server responds in tens of
  /// milliseconds; a large database or a server on a Raspberry Pi can take
  /// longer, and then the indicator appears.
  static const loadingDelay = Duration(milliseconds: 400);

  /// Not a motion: how long a search field waits for the next letter before it
  /// searches (the search of a list, a picker, the help, the API description).
  /// One pause for every search of a screen.
  static const searchDebounce = Duration(milliseconds: 250);

  /// Not a motion: how long the suggestions under a reference field wait for
  /// the next letter (`RefSuggest`). Shorter than [searchDebounce], because the
  /// list sits right under the field the accountant types into and follows the
  /// typing.
  static const suggestDebounce = Duration(milliseconds: 120);
}

/// Motion of the interface: the curves of every motion and how the page of an
/// object comes in and goes back ([DsDuration.pageOpen],
/// [DsDuration.pageClose]). A page moves only by offset: no page is ever drawn
/// see-through.
///
/// The curves are those of Material 3 (`Easing` of Flutter's material library),
/// written out here so that the tokens stay below that library. An animation
/// that runs **back** from 1 to 0 (`reverseCurve` of a `CurvedAnimation`,
/// `switchOutCurve` of an `AnimatedSwitcher`, a `controller.reverse()`) reads
/// its curve back to front: use [pageReverseCurve] or [exitReverse] there, not
/// [exit].
abstract final class DsMotion {
  /// The standard curve of Material 3 (`Easing.standard`), for a thing that
  /// starts and ends on screen: a card opening, a scroll to a target, a tab. It
  /// starts from rest without a jerk and comes to rest softly over the second
  /// half.
  static const Curve standard = Cubic(0.2, 0.0, 0.0, 1.0);

  /// The curve of a small element coming in (`Easing.emphasizedDecelerate`): a
  /// dialog, a banner, a new row, the «just changed» mark. It appears
  /// immediately and settles softly. Not for a page: over the whole width it
  /// would jump some 40 % of the window in the first frame.
  static const Curve enter = Cubic(0.05, 0.7, 0.1, 1.0);

  /// The curve of the check mark ([DsDuration.check]), from the brand book: a
  /// quick stroke that slows down at the end of the long arm.
  static const Curve check = Cubic(0.2, 0.8, 0.2, 1.0);

  /// The curve of a leaving element, for an animation that runs forward
  /// (`Easing.emphasizedAccelerate`), such as an implicit animation of a size
  /// or an opacity to zero: it starts gently and gathers speed.
  static const Curve exit = Cubic(0.3, 0.0, 0.8, 0.15);

  /// [exit] for an animation that runs back from 1 to 0 (`reverseCurve`,
  /// `switchOutCurve`): the same motion in time.
  static const Curve exitReverse = FlippedCurve(exit);

  /// [standard] for an animation that runs back from 1 to 0
  /// (`reverseCurve`, `controller.reverse()`): a pane folding back to its
  /// header starts gently and comes to rest softly, as it opened.
  static const Curve standardReverse = FlippedCurve(standard);

  /// The curve of a page opening: its edge starts gently and comes to rest softly
  /// at the right edge of the page. Gentler at the start than [standard]: a page
  /// opens in [DsDuration.pageOpen], and [standard] would cover a tenth of the
  /// window in the first frame of so short a time.
  static const Curve pageCurve = Cubic(0.35, 0.0, 0.1, 1.0);

  /// The curve of a page going back, for the reverse run of its animation:
  /// [pageCurve] mirrored in time, so going back also starts gently.
  static const Curve pageReverseCurve = FlippedCurve(pageCurve);

  /// The curve of a side panel coming in ([DsDuration.dockOpen]): [standard],
  /// as for a page. It starts from rest and settles softly, covering half of
  /// the way at about a fifth of the time, not in the first frames. Not
  /// [enter]: on a panel of 360–420 px it would cover half of the way in the
  /// first 24 ms of 380 and leave a long tail that no eye follows.
  static const Curve dockCurve = standard;

  /// The curve of a side panel going back, for the reverse run of its
  /// animation: the mirror of [dockCurve] in time, as a page going back.
  static const Curve dockReverseCurve = FlippedCurve(dockCurve);

  /// The curve of a page on a phone or a bottom sheet sliding up
  /// ([DsDuration.sheetOpen]): [standard], as for a page, since the way is the
  /// height of the window.
  static const Curve sheetCurve = standard;

  /// The curve of a page of a phone or a bottom sheet sliding back down,
  /// for the reverse run of its animation: the mirror of [sheetCurve] in
  /// time.
  static const Curve sheetReverseCurve = FlippedCurve(sheetCurve);

  /// Whether the system asks for no animations (`MediaQuery.disableAnimations`:
  /// the system's «reduce motion», the accessibility settings of a phone). Then
  /// every motion takes no time: a thing is in its new place immediately.
  static bool reduced(BuildContext context) =>
      MediaQuery.maybeDisableAnimationsOf(context) ?? false;

  /// The [duration] of a motion, or [Duration.zero] when the system asks for no
  /// animations ([reduced]). Every animation of the interface takes its
  /// duration through this:
  /// `AnimatedContainer(duration: DsMotion.of(context, DsDuration.expand))`,
  /// `Scrollable.ensureVisible(…, duration: DsMotion.of(context,
  /// DsDuration.scroll))`.
  static Duration of(BuildContext context, Duration duration) =>
      reduced(context) ? Duration.zero : duration;
}

/// Colours of the character that is the face of the assistant
/// (`HelperAvatar`): those of a drawing, so the character is the same person in
/// every theme. The disc behind it and the edges of its cardigan have the colours
/// of the open section.
abstract final class DsCharacter {
  static const skin = Color(0xFFF4C9A6);
  static const skinLight = Color(0xFFFCDDC1);
  static const skinShade = Color(0xFFE0A57F);
  static const skinLine = Color(0xFFC07F5C);
  static const blush = Color(0xFFF08C78);
  static const lips = Color(0xFF9C4437);
  static const mouth = Color(0xFF6B2326);
  static const tongue = Color(0xFFE27D74);
  static const hair = Color(0xFF38261E);
  static const hairLight = Color(0xFF6B4936);
  static const hairShine = Color(0xFF93694D);
  static const iris = Color(0xFF6E4A2C);
  static const eyeShade = Color(0xFFD5DDD6);
  static const ink = Color(0xFF17201A);
  static const white = Color(0xFFFFFFFF);
  static const jacket = Color(0xFF1F2D26);
  static const jacketLight = Color(0xFF43594D);
  static const sleeve = Color(0xFF2A3A32);
  static const sleeveLight = Color(0xFF566F62);
  static const shirtShade = Color(0xFFD3DECF);
  static const lamp = Color(0xFFFFD05C);
  static const lampShade = Color(0xFF7A4D00);

  /// The dot beside the face: at work, has news, has no connection.
  static const busy = Color(0xFFFFD05C);
  static const news = Color(0xFFE5484D);
  static const offline = Color(0xFF9AA39C);
}

/// Colours of a paper sheet previewed on screen (report print preview): black
/// ink on white in every theme, like the printed page.
abstract final class DsPaper {
  static const sheet = Color(0xFFFFFFFF);

  /// The edge of the sheet on the ground of the preview.
  static const edge = Color(0xFFCBCBCB);
  static const ink = Color(0xFF000000);
  static const inkMuted = Color(0xFF333333);
  static const rule = Color(0xFF555555);
  static const headBackground = Color(0xFFE8E8E8);
  static const groupBackground = Color(0xFFF3F3F3);

  /// Text of the sheet and its title.
  static const double fontSize = 11;
  static const double titleFontSize = 16;
}
