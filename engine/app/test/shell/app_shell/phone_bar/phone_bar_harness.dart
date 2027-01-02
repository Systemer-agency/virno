import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/phone_bar/phone_bar.dart';

import '../../../harness_core/harness.dart';

/// `PhoneBar`: the bar under the page of a phone.
class PhoneBarHarness extends Harness {
  PhoneBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PhoneBarHarness>(
    'панель телефона',
    _isBar,
    PhoneBarHarness.new,
  );

  static bool _isBar(Widget w) => w is PhoneBar;

  ButtonHarness _entry(String id) => byKey(ButtonHarness.kind, Key(id));

  ButtonHarness get desk => _entry('phone-desk');
  ButtonHarness get sections => _entry('nav-menu');
  ButtonHarness get journal => _entry('phone-journal');
  ButtonHarness get search => _entry('palette-button');

  /// «+»; absent for a user who only reads.
  ButtonHarness get create => _entry('phone-create');

  /// The entries with a name, in order.
  List<String> get labels => [
    for (final entry in [desk, sections, journal, search]) entry.label,
  ];

  /// The entry marked as open now.
  PhonePlace? get place => widgetAs<PhoneBar>().place;

  /// The colour under the entry [button]: that of the section when it is open.
  Color? fillOf(ButtonHarness button) => tester
      .widgetList<Material>(
        find.ancestor(
          of: find.byWidget(button.element.widget),
          matching: find.byType(Material),
        ),
      )
      .first
      .color;
}
