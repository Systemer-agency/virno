import 'package:material_ui/material_ui.dart';

import '../../../theme/app_theme.dart' show AppTheme;
import 'ds_sections.dart';

/// What a page lies on: the colour of its section and the theme of the white
/// sheets on it. It is in a theme only between a [DsPageGround] and the sheets.
@immutable
class DsGround extends ThemeExtension<DsGround> {
  const DsGround({required this.sheet, required this.section});

  final ThemeData sheet;
  final DsSection section;

  @override
  DsGround copyWith() => this;

  @override
  DsGround lerp(covariant DsGround? other, double t) =>
      t < 0.5 ? this : other ?? this;
}

/// The page of a section: everything under it is drawn for the colour of
/// [section] (`AppTheme.ground`), until a sheet brings the theme of white back
/// ([DsSheetGround]).
class DsPageGround extends StatelessWidget {
  const DsPageGround({super.key, required this.section, required this.child});

  final DsSectionKind section;
  final Widget child;

  @override
  Widget build(BuildContext context) => Theme(
    data: AppTheme.ground(DsSheetGround.themeOf(context), section),
    child: child,
  );
}

/// A white sheet on the page of a section: a card, a table, a dialog. Inside it
/// the fields, the quiet buttons and the quiet text are those of white again.
/// Outside a section it changes nothing.
class DsSheetGround extends StatelessWidget {
  const DsSheetGround({super.key, required this.child});

  final Widget child;

  /// The theme of a white sheet at [context].
  static ThemeData themeOf(BuildContext context) {
    final theme = Theme.of(context);
    return theme.extension<DsGround>()?.sheet ?? theme;
  }

  @override
  Widget build(BuildContext context) {
    final sheet = Theme.of(context).extension<DsGround>()?.sheet;
    return sheet == null ? child : Theme(data: sheet, child: child);
  }
}

/// A white tile of a page with [DsSheetGround] inside: the `Card` of the client.
class DsCard extends StatelessWidget {
  const DsCard({
    super.key,
    this.color,
    this.shape,
    this.margin,
    this.clipBehavior,
    this.borderOnForeground = true,
    this.semanticContainer = true,
    this.child,
  });

  final Color? color;
  final ShapeBorder? shape;
  final EdgeInsetsGeometry? margin;
  final Clip? clipBehavior;
  final bool borderOnForeground;
  final bool semanticContainer;
  final Widget? child;

  @override
  Widget build(BuildContext context) => DsSheetGround(
    child: Card(
      color: color,
      shape: shape,
      margin: margin,
      clipBehavior: clipBehavior,
      borderOnForeground: borderOnForeground,
      semanticContainer: semanticContainer,
      child: child,
    ),
  );
}
