/// How tall the rows of the tables are («Щільність таблиць»): the choice of the
/// user, not of a theme.
library;

import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

/// The two densities of a table. The [name] is the code stored on this computer
/// (`ui.density`).
enum DsDensity {
  roomy(label: 'Звичайна', grid: DsGridSize.roomy),
  dense(label: 'Щільна', grid: DsGridSize.dense);

  const DsDensity({required this.label, required this.grid});

  /// Name in the interface.
  final String label;

  /// The heights of a grid in this density.
  final DsGridSize grid;

  /// The density of a computer that has chosen none.
  static const byDefault = roomy;

  /// The density stored as [name]; [byDefault] if nothing or something unknown
  /// is stored.
  static DsDensity parse(String? stored) =>
      values.where((v) => v.name == stored).firstOrNull ?? byDefault;
}

/// The heights of every grid in the chosen density. The theme installs one
/// instance (`AppTheme.build`); a grid reads it with [DsGridSize.of].
@immutable
class DsGridSize extends ThemeExtension<DsGridSize> {
  const DsGridSize({required this.row, required this.header});

  static const roomy = DsGridSize(
    row: DsSize.gridRow,
    header: DsSize.gridHeader,
  );

  static const dense = DsGridSize(
    row: DsSize.gridRowDense,
    header: DsSize.gridHeaderDense,
  );

  /// Height of a row.
  final double row;

  /// Height of a header row whose labels fit on one line.
  final double header;

  /// Upper tier of a two-tier header: the group label over its columns.
  double get groupHeader => row - DsSpace.sm;

  /// Height of a totals footer.
  double get footer => row + DsSpace.xs;

  /// Height of a grid that shows [rows] rows under its header, plus the footer
  /// when there is one: what `DenseTable.maxVisibleRows` lays out.
  double heightFor(int rows, {bool footer = false}) =>
      header + row * rows + (footer ? this.footer : 0);

  /// The heights of the current theme; «Звичайна» when a test builds a bare
  /// `ThemeData`.
  static DsGridSize of(BuildContext context) =>
      Theme.of(context).extension<DsGridSize>() ?? roomy;

  @override
  DsGridSize copyWith({double? row, double? header}) =>
      DsGridSize(row: row ?? this.row, header: header ?? this.header);

  @override
  DsGridSize lerp(DsGridSize? other, double t) =>
      t < 0.5 ? this : other ?? this;
}
