import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/section_tiles/section_tiles.dart';

import '../../../harness_core/harness.dart';

/// `SectionTiles`: «Розділи» of a phone.
class SectionTilesHarness extends Harness {
  SectionTilesHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionTilesHarness>(
    'плитки розділів',
    _isTiles,
    SectionTilesHarness.new,
  );

  static bool _isTiles(Widget w) => w is SectionTiles;

  /// The tile of section [code].
  WidgetHarness tile(String code) =>
      byKey(WidgetHarness.kind, Key('nav-$code'));

  GlassIconHarness pictureOf(String code) =>
      tile(code).first(GlassIconHarness.kind);

  /// The colour of the tile of section [code].
  Color? colorOf(String code) {
    Color? found;
    tile(code).element.visitAncestorElements((e) {
      if (e.widget case Material(:final color?)) {
        found = color;
        return false;
      }
      return true;
    });
    return found;
  }

  ButtonHarness get logout =>
      byKey(ButtonHarness.kind, const Key('nav-logout'));
}
