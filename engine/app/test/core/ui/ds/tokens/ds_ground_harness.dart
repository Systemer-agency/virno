import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// What is drawn on a ground of the page: the theme under it, as its parts
/// read it.
abstract class GroundHarness extends Harness {
  GroundHarness(super.tester, super.root, super.description);

  /// The place inside the ground: its `Text` (the grounds are shown in tests with one).
  BuildContext get inner => first(WidgetHarness.ofType<Text>()).element;

  ThemeData get theme => Theme.of(inner);
  ColorScheme get scheme => theme.colorScheme;
  DsColors get colors => DsColors.of(inner);

  /// The colour the page has here.
  Color get page => theme.scaffoldBackgroundColor;

  /// The colour under a field.
  Color? get fieldFill => theme.inputDecorationTheme.fillColor;

  /// The section a part in here belongs to.
  DsSectionKind get section => DsSectionScope.of(inner);
}

/// `DsPageGround`: the page of a section.
class DsPageGroundHarness extends GroundHarness {
  DsPageGroundHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsPageGroundHarness>(
    'сторінка розділу',
    _isGround,
    DsPageGroundHarness.new,
  );

  static bool _isGround(Widget w) => w is DsPageGround;
}

/// `DsSectionScope`: which section is open.
class DsSectionScopeHarness extends GroundHarness {
  DsSectionScopeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsSectionScopeHarness>(
    'розділ',
    _isScope,
    DsSectionScopeHarness.new,
  );

  static bool _isScope(Widget w) => w is DsSectionScope;

  /// The colour that marks the section on a white sheet, and its quiet one.
  Color get mark => DsSectionScope.markOf(inner);
  Color get tint => DsSectionScope.tintOf(inner);
}

/// `DsSheetGround`: a white sheet on the page of a section.
class DsSheetGroundHarness extends GroundHarness {
  DsSheetGroundHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsSheetGroundHarness>(
    'білий аркуш',
    _isSheet,
    DsSheetGroundHarness.new,
  );

  static bool _isSheet(Widget w) => w is DsSheetGround;
}

/// `DsCard`: the white card of a page.
class DsCardHarness extends GroundHarness {
  DsCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsCardHarness>(
    'картка',
    _isCard,
    DsCardHarness.new,
  );

  static bool _isCard(Widget w) => w is DsCard;

  Color? get fill =>
      first(WidgetHarness.ofType<Material>()).widgetAs<Material>().color;
}

/// `DsBandCard`: a card on the colour of a section.
class DsBandCardHarness extends GroundHarness {
  DsBandCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsBandCardHarness>(
    'картка в кольорі розділу',
    _isCard,
    DsBandCardHarness.new,
  );

  static bool _isCard(Widget w) => w is DsBandCard;

  Color? get fill =>
      first(WidgetHarness.ofType<Material>()).widgetAs<Material>().color;
}

/// `DsDoneGround`: the green ground of a finished work.
class DsDoneGroundHarness extends GroundHarness {
  DsDoneGroundHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsDoneGroundHarness>(
    'завершена робота',
    _isDone,
    DsDoneGroundHarness.new,
  );

  static bool _isDone(Widget w) => w is DsDoneGround;
}
