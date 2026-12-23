import 'package:material_ui/material_ui.dart';

/// Colours of machine text by the role of a token («Кольори машинного тексту»):
/// the XML of a DPS form (`XmlViewer`) and the JSON of «Опис API» (`JsonTree`)
/// colour the same roles the same way. Every colour is a text role of the
/// theme's scheme, so it meets AA on a page surface, a viewer box and a table
/// stripe in every theme of the registry.
@immutable
final class DsSyntax {
  const DsSyntax._(this.scheme);

  /// The colours of [scheme].
  factory DsSyntax.of(ColorScheme scheme) => DsSyntax._(scheme);

  final ColorScheme scheme;

  /// A name: a key of JSON, a tag of XML.
  Color get name => scheme.primary;

  /// The name of an XML attribute.
  Color get attribute => scheme.tertiary;

  /// A string: a string value of JSON, the value of an attribute of XML.
  Color get string => scheme.secondary;

  /// A number, `true`, `false` and `null` of JSON.
  Color get literal => scheme.tertiary;

  /// What only shapes the text: brackets and counts of JSON, the index of
  /// an item, a comment of XML.
  Color get punctuation => scheme.onSurfaceVariant;

  /// The background of found text, like a highlighter on paper (the help search
  /// marks its hits the same way).
  Color get mark => scheme.tertiaryContainer;
}
