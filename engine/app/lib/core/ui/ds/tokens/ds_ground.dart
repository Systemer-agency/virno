import 'package:material_ui/material_ui.dart';

import '../../../theme/app_theme.dart' show AppTheme;
import 'ds_sections.dart';
import 'ds_shape.dart';

/// What a page lies on: the colour of its section and the theme of the white
/// sheets on it. It is in a theme only between a [DsPageGround] and the sheets.
@immutable
class DsGround extends ThemeExtension<DsGround> {
  const DsGround({required this.sheet, required this.section});

  final ThemeData sheet;
  final DsSection section;

  /// [theme] with [extension] in it and in the theme of the sheets on it: what a
  /// part of a page chooses (the height of the rows) holds on its white cards too.
  /// The same [theme] and [extension] give the same theme, so that a part that is
  /// built again does not build what is in it.
  static ThemeData themeWith(
    ThemeData theme,
    ThemeExtension<dynamic> extension,
  ) {
    if (_lastWith case (final of, final put, final result)?
        when identical(put, extension) &&
            (identical(of, theme) || of == theme)) {
      return result;
    }
    final result = _themeWith(theme, extension);
    _lastWith = (theme, extension, result);
    return result;
  }

  static (ThemeData, ThemeExtension<dynamic>, ThemeData)? _lastWith;

  static ThemeData _themeWith(
    ThemeData theme,
    ThemeExtension<dynamic> extension,
  ) {
    ThemeData put(ThemeData theme, [ThemeExtension<dynamic>? ground]) => theme
        .copyWith(extensions: [...theme.extensions.values, extension, ?ground]);
    final ground = theme.extension<DsGround>();
    return put(
      theme,
      ground == null
          ? null
          : DsGround(sheet: put(ground.sheet), section: ground.section),
    );
  }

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
  Widget build(BuildContext context) => DsSectionScope(
    section: section,
    child: Theme(
      data: AppTheme.ground(DsSheetGround.themeOf(context), section),
      child: child,
    ),
  );
}

/// Which section is open, for what follows its colour and is not on its page: a
/// white sheet, the window of the helper.
class DsSectionScope extends InheritedWidget {
  const DsSectionScope({
    super.key,
    required this.section,
    required super.child,
  });

  final DsSectionKind section;

  /// The section around [context]; outside all of them the desk.
  static DsSectionKind of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<DsSectionScope>()?.section ??
      DsSectionKind.desk;

  /// Its colours in the theme of [context]; `null` in a theme without any.
  static DsSection? colorsOf(BuildContext context) =>
      DsSections.maybeOf(context)?.of(of(context));

  /// The colour of the section for a bubble or a head on a white sheet. A theme
  /// with one white look for every section marks them as it marks a chosen row.
  static Color markOf(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final band = colorsOf(context)?.band;
    return band == null || band == scheme.surface
        ? scheme.primaryContainer
        : band;
  }

  /// The quiet ground of the section on a white sheet, as [markOf].
  static Color tintOf(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tint = colorsOf(context)?.tint;
    return tint == null || tint == scheme.surface
        ? scheme.primaryContainer
        : tint;
  }

  @override
  bool updateShouldNotify(DsSectionScope old) => section != old.section;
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

/// A card on the colour of [section]: what it holds is drawn for that colour
/// ([DsPageGround]). In a theme with one white look for every section it is a
/// white card like the others.
class DsBandCard extends StatelessWidget {
  const DsBandCard({super.key, required this.section, required this.child});

  final DsSectionKind section;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final sheet = DsSheetGround.themeOf(context);
    final band = sheet.extension<DsSections>()?.of(section).band;
    if (band == null || band == sheet.colorScheme.surface) {
      return DsCard(
        margin: EdgeInsets.zero,
        clipBehavior: Clip.antiAlias,
        child: child,
      );
    }
    return DsPageGround(
      section: section,
      child: Material(
        color: band,
        shape: DsShape.ofTheme(sheet).tile(sheet.colorScheme),
        clipBehavior: Clip.antiAlias,
        child: child,
      ),
    );
  }
}

/// The ground of a work that is done: green, with ink on it and a white check
/// mark ([AppTheme.done]).
class DsDoneGround extends StatelessWidget {
  const DsDoneGround({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Theme(data: AppTheme.done(DsSheetGround.themeOf(context)), child: child);
}
