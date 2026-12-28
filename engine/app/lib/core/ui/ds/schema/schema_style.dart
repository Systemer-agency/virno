import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// Geometry of a schema shown as a tree of fields ([SchemaTree], «Дерево
/// схеми»): three columns (field, type and description) whose rows grow with
/// the text.
abstract final class DsSchema {
  /// Share of the width given to the name column, within its limits.
  static const double nameShare = 0.3;
  static const double nameMinWidth = 200;
  static const double nameMaxWidth = 420;

  /// Share of the width given to the type column, within its limits.
  static const double typeShare = 0.16;
  static const double typeMinWidth = 120;
  static const double typeMaxWidth = 240;

  /// A tree narrower than this stacks a row: the name and the type on one
  /// line, the description under them.
  static const double stackedBelow = 620;

  /// Indentation of one level.
  static const double indent = DsSpace.xl;

  /// The expand / collapse arrow of a row, and the room a leaf keeps for it.
  static const double toggle = DsSize.iconSm;

  /// Row padding: the text in every column starts on the same line.
  static const rowPadding = EdgeInsets.symmetric(
    horizontal: DsSpace.md,
    vertical: DsSpace.sm,
  );

  /// Gap between the columns of a row.
  static const double columnGap = DsSpace.lg;

  /// Gap between the lines of a description (title, text, rules, values).
  static const double lineGap = DsSpace.xxs;

  /// Values of an enumeration shown before «… ще N».
  static const int enumLimit = 24;

  /// Levels open when the tree is first shown: the roots and their fields.
  static const int openLevels = 2;

  /// Rows a PgUp / PgDn moves the cursor by.
  static const int pageRows = 10;

  /// The line under the tree about the row under the cursor: its path and what
  /// its named type is, in two lines of caption text.
  static const double footerHeight = 2 * DsLineHeight.body + 2 * DsSpace.sm;
}

/// Geometry of a JSON value shown as a tree ([JsonTree], «Дерево JSON»): one
/// line per node, so a response of thousands of lines is a lazy list that jumps
/// to any node immediately. The indentation, the arrow and the initially open
/// levels are those of [DsSchema].
abstract final class DsJsonTree {
  /// Height of a row: the row of a dense table.
  static const double rowHeight = DsSize.gridRowDense;

  /// The maximum width of the search field over the tree.
  static const double searchMaxWidth = 420;

  /// The line under the tree: the path of the node under the cursor and its
  /// value, in two lines of caption text.
  static const double footerHeight = DsSchema.footerHeight;
}
