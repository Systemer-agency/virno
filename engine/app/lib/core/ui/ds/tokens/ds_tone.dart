import 'package:material_ui/material_ui.dart';

import '../themes/ds_themes.dart';

/// The meaning of a status, a banner, a badge or a figure: the only way screens
/// colour something by what it says.
///
/// A tone has three colours ([StatusToneColors]): the colour of text or an icon
/// on a plain surface, a container for a banner or a pill, and the text on that
/// container. The same tone looks the same on every screen; each theme provides
/// its own colours (in every theme green is «done», red is «error», amber is
/// «attention»).
enum StatusTone {
  /// Done, accepted, posted, in balance.
  success,

  /// Needs attention but does not block: a deadline is near, a check found
  /// remarks.
  warning,

  /// Failed, rejected, blocks the work.
  error,

  /// A neutral explanation or a hint.
  info,

  /// No particular meaning: a draft, an empty value, «не застосовується».
  neutral,

  /// Waiting for something outside: sent, in processing, not yet answered.
  pending,
}

/// The colours of meaning that a theme provides beyond its [ColorScheme]:
/// «success» and «warning» with their containers, and the star of a favourite
/// report. Error, info, neutral and pending come from the scheme.
///
/// They are data of the theme (`DsThemeSpec.tones`), not chosen by the
/// brightness of the scheme: each dark theme provides its own green.
@immutable
class DsTones extends ThemeExtension<DsTones> {
  const DsTones({
    required this.success,
    required this.successContainer,
    required this.onSuccessContainer,
    required this.warning,
    required this.warningContainer,
    required this.onWarningContainer,
    required this.favourite,
  });

  final Color success;
  final Color successContainer;
  final Color onSuccessContainer;
  final Color warning;
  final Color warningContainer;
  final Color onWarningContainer;

  /// The star of a favourite report.
  final Color favourite;

  /// The tones of the theme whose scheme is [scheme]. [StatusToneColors] is
  /// read from a `ColorScheme`, and every scheme of the client belongs to one
  /// theme of the registry ([DsThemes.all]). A scheme that belongs to no theme
  /// (a test with a bare `ThemeData`) gets the tones of the default «virno»,
  /// just as `DsColors.of` does for its roles.
  static DsTones forScheme(ColorScheme scheme) {
    // `ThemeData` keeps a copy of the scheme: the tones are remembered by the
    // object, so a grid of many cells compares the schemes once.
    return _known[scheme] ??=
        _made[scheme] ??
        DsThemes.all.where((t) => t.scheme == scheme).firstOrNull?.tones ??
        DsThemes.virno.tones;
  }

  static final _known = Expando<DsTones>();

  /// The tones of a [scheme] made out of a theme's own one: the colours of a
  /// section on its page (`AppTheme.ground`).
  /// Found by its value, as `Theme.of` gives a copy of the scheme.
  static void keep(ColorScheme scheme, DsTones tones) => _made[scheme] = tones;

  static final _made = <ColorScheme, DsTones>{};

  @override
  DsTones copyWith({
    Color? success,
    Color? successContainer,
    Color? onSuccessContainer,
    Color? warning,
    Color? warningContainer,
    Color? onWarningContainer,
    Color? favourite,
  }) => DsTones(
    success: success ?? this.success,
    successContainer: successContainer ?? this.successContainer,
    onSuccessContainer: onSuccessContainer ?? this.onSuccessContainer,
    warning: warning ?? this.warning,
    warningContainer: warningContainer ?? this.warningContainer,
    onWarningContainer: onWarningContainer ?? this.onWarningContainer,
    favourite: favourite ?? this.favourite,
  );

  @override
  DsTones lerp(covariant DsTones? other, double t) {
    if (other == null) return this;
    return t < 0.5 ? this : other;
  }
}

/// Colours of a [StatusTone] in the current scheme.
extension StatusToneColors on ColorScheme {
  DsTones get _tones => DsTones.forScheme(this);

  /// Text or an icon of [tone] on a plain surface.
  Color toneColor(StatusTone tone) => switch (tone) {
    StatusTone.success => _tones.success,
    StatusTone.warning => _tones.warning,
    StatusTone.error => error,
    StatusTone.info => primary,
    StatusTone.neutral => onSurfaceVariant,
    StatusTone.pending => tertiary,
  };

  /// Background of a banner or a pill of [tone].
  Color toneContainer(StatusTone tone) => switch (tone) {
    StatusTone.success => _tones.successContainer,
    StatusTone.warning => _tones.warningContainer,
    StatusTone.error => errorContainer,
    StatusTone.info => primaryContainer,
    StatusTone.neutral => surfaceContainerHighest,
    StatusTone.pending => tertiaryContainer,
  };

  /// Text and icons on [toneContainer].
  Color onToneContainer(StatusTone tone) => switch (tone) {
    StatusTone.success => _tones.onSuccessContainer,
    StatusTone.warning => _tones.onWarningContainer,
    StatusTone.error => onErrorContainer,
    StatusTone.info => onPrimaryContainer,
    StatusTone.neutral => onSurfaceVariant,
    StatusTone.pending => onTertiaryContainer,
  };

  /// The star of a favourite report.
  Color get favourite => _tones.favourite;
}
