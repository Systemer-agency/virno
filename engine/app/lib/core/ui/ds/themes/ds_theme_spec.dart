import 'package:material_ui/material_ui.dart';

import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';

/// A client theme as data: its colour scheme, the colours of meaning
/// ([DsTones]), the roles beyond the scheme ([DsColors]) and its shape
/// ([DsShape]). `AppTheme.build` makes a `ThemeData` from it; no code of the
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
    required this.shape,
    this.headingFont = DsFont.text,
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
  final DsShape shape;

  /// The font of the headings (page, section and dialog titles, the display
  /// figures): [DsFont.text] in every theme except the identity one («chek
  /// chek», [DsFont.brand]). Body text, fields, buttons, grids and amounts use
  /// Liberation Sans in every theme: the tabular figures of Inter Tight are
  /// 8–14 % wider, and an amount must never be cut in a column measured for
  /// another font. The font of the identity carries the line metrics of
  /// Liberation Sans, so a title line has the same height in every theme.
  final String headingFont;

  /// The name is the word of the logo: the list of themes draws it as the
  /// logo in one line (`BrandWordmark`), not as text; a screen reader still
  /// hears [label] («chekchek»).
  final bool labelAsWordmark;

  Brightness get brightness => scheme.brightness;
}
