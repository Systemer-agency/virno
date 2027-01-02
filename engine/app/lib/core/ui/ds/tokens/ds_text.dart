import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

/// Text roles: the styles that screens give to a `Text`.
///
/// Every role is the theme's text style with one meaning added, so a screen
/// never sets its own font size, family or figure style:
/// `Text(note, style: DsText.muted(context))`. Combine a role with a colour of
/// meaning by `copyWith(color: scheme.toneColor(...))`, and with the modifiers
/// of [DsTextStyleRoles] (`DsText.caption(context).strong`).
abstract final class DsText {
  static TextTheme _theme(BuildContext context) => Theme.of(context).textTheme;

  /// Body text (14 px): the default of `Text`, named for composition.
  static TextStyle body(BuildContext context) =>
      _theme(context).bodyMedium ?? const TextStyle(fontSize: DsFontSize.body);

  /// Caption (13 px): a note under a block, a secondary line of a row.
  static TextStyle caption(BuildContext context) =>
      _theme(context).bodySmall ??
      const TextStyle(fontSize: DsFontSize.caption);

  /// Body text that steps back: explanations, «немає даних», counts.
  static TextStyle muted(BuildContext context) =>
      body(context)
          .copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);

  /// Caption that steps back.
  static TextStyle captionMuted(BuildContext context) =>
      caption(context)
          .copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);

  /// Body text that stands out: a total, a key value, a default entry.
  static TextStyle strong(BuildContext context) => body(context).strong;

  /// Machine text (XML, JSON, file codes): monospace at caption size.
  static TextStyle mono(BuildContext context) =>
      caption(context).copyWith(fontFamily: DsFont.mono);

  /// Counter or badge text in a tight box.
  static TextStyle badge(BuildContext context) => caption(context).copyWith(
    fontSize: DsFontSize.small,
    fontWeight: DsFontWeight.strong,
    height: 1,
  );

  /// Section and dialog title (17 px).
  static TextStyle title(BuildContext context) =>
      _theme(context).titleMedium ??
      const TextStyle(fontSize: DsFontSize.title);

  /// A sentence at the head of a card, the title of a page in a narrow window
  /// (26 px).
  static TextStyle headline(BuildContext context) =>
      _theme(context).titleLarge ??
      const TextStyle(fontSize: DsFontSize.headline);

  /// The title of a page in a low window (20 px).
  static TextStyle headlineLow(BuildContext context) =>
      headline(context).copyWith(
        fontSize: DsFontSize.headlineLow,
        height: 24 / DsFontSize.headlineLow,
        letterSpacing: DsFontSize.headlineLow * DsFont.tight,
      );

  /// The title of a page in a wide window (34 px).
  static TextStyle page(BuildContext context) => headline(context).copyWith(
    fontSize: DsFontSize.display,
    height: 38 / DsFontSize.display,
    letterSpacing: DsFontSize.display * DsFont.tight,
  );

  /// The one figure a card is about (34 px): strong tabular figures.
  static TextStyle display(BuildContext context) => headline(context).copyWith(
    fontSize: DsFontSize.display,
    fontWeight: DsFontWeight.strong,
    height: 1.2,
    letterSpacing: DsFontSize.display * DsFont.tight,
    fontFeatures: DsFont.tabularFigures,
  );
}

/// Modifiers of a text role.
extension DsTextStyleRoles on TextStyle {
  /// The same text, strong ([DsFontWeight.strong]).
  TextStyle get strong => copyWith(fontWeight: DsFontWeight.strong);

  /// The same text with tabular figures ([DsFont.tabularFigures]).
  TextStyle get tabular => copyWith(fontFeatures: DsFont.tabularFigures);
}
