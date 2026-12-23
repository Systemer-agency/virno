import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/entry_menu_button/entry_menu_button.dart';

import '../../../../harness_core/harness.dart';

/// `EntryMenuButton`: a button «label ▾» with the menu of its entries
/// under it («На підставі ▾» of a document form).
class EntryMenuButtonHarness extends Harness {
  EntryMenuButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<EntryMenuButtonHarness>(
    'кнопка з меню пунктів',
    _isButton,
    EntryMenuButtonHarness.new,
  );

  static bool _isButton(Widget w) => w is EntryMenuButton;

  /// The button itself.
  ButtonHarness get button => first(ButtonHarness.kind);

  String get label => button.label;

  @override
  bool get isEnabled => button.isEnabled;

  /// The tooltip: the label with its key, or the reason it is unavailable.
  String? get tooltip => button.tooltip;

  /// Clicks the button: the menu of the entries opens under it.
  Future<MenuHarness> openMenu() async {
    await button.tap();
    return MenuHarness(tester);
  }
}
