import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_sections.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tone.dart';

/// A client theme as data: its colour scheme, the colours of meaning
/// ([DsTones]), the roles beyond the scheme ([DsColors]), the colours of the
/// sections ([DsSections]) and its shape ([DsShape]). `AppTheme.build` makes a `ThemeData` from it; no code of the
/// client asks which theme is active.
///
/// Every part and every role of a part is required: a theme that lacks one does
/// not compile. Each theme is a `const` value in its own file in `ds/themes/`;
/// the registry is [DsThemes.all] (`ds_themes.dart`).
@immutable
class DsThemeSpec {
  const DsThemeSpec({
    required this.code,
    required this.label,
    this.formerLabels = const [],
    required this.description,
    required this.scheme,
    required this.tones,
    required this.colors,
    required this.sections,
    required this.shape,
    this.labelAsWordmark = false,
  });

  /// The code kept in the local store of this computer (`ui.theme`), also the
  /// name of the `AppThemeVariant`: in English, like every identifier.
  final String code;

  /// The name in the interface.
  final String label;

  /// Former names of the theme (the dark one was called «Вечорниці»): Ctrl+K
  /// still finds the theme by them. The local store keeps the code, not a name,
  /// so renaming a theme loses nobody's choice.
  final List<String> formerLabels;

  /// The words that find the theme: its name and its former names, in
  /// lower case.
  List<String> get searchWords => [
    for (final n in [label, ...formerLabels]) n.toLowerCase(),
  ];

  /// One sentence about the look, under the theme switch.
  final String description;

  final ColorScheme scheme;
  final DsTones tones;
  final DsColors colors;

  /// The colour of every section ([DsSections]).
  final DsSections sections;
  final DsShape shape;

  /// The name is the word of the logo: the list of themes draws it as the
  /// logo in one line (`BrandWordmark`), not as text; a screen reader still
  /// hears [label] («virno»).
  final bool labelAsWordmark;

  Brightness get brightness => scheme.brightness;
}
