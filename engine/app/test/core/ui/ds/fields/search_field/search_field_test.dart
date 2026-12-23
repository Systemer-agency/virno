// Tests `DsSearchField`, the search of a list: the typed text reaches the list,
// and «Очистити» empties the field.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('typing searches; «Очистити» clears', (tester) async {
    String? searched;
    var cleared = 0;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: DsSearchField(
          key: const Key('search'),
          label: 'Пошук',
          hint: 'Код або назва',
          onChanged: (v) => searched = v,
          onClear: () => cleared++,
        ),
      ),
    );
    final search = screen.byKey(DsSearchFieldHarness.kind, const Key('search'));
    expect(
      (search.label, search.hint, search.text),
      ('Пошук', 'Код або назва', ''),
    );
    await search.search('альф');
    expect(search.text, 'альф');
    expect(searched, 'альф');
    await search.clear();
    expect(cleared, 1);
  });

  testWidgets('Ctrl+F in the scope takes the keyboard to the search with '
      'its text selected', (tester) async {
    final search = FocusNode();
    final list = FocusNode();
    final controller = TextEditingController(text: 'каса');
    addTearDown(search.dispose);
    addTearDown(list.dispose);
    addTearDown(controller.dispose);
    final screen = await pumpComponent(
      tester,
      DsFindScope(
        search: search,
        controller: controller,
        child: SizedBox(
          width: 300,
          child: Column(
            children: [
              DsSearchField(
                key: const Key('search'),
                controller: controller,
                focusNode: search,
                list: list,
              ),
              Focus(focusNode: list, autofocus: true, child: const Text('x')),
            ],
          ),
        ),
      ),
    );
    final field = screen.byKey(DsSearchFieldHarness.kind, const Key('search'));
    expect(field.hasFocus, isFalse);
    await screen.first(DsFindScopeHarness.kind).find();
    expect(field.hasFocus, isTrue);
    expect(
      controller.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );
  });

  testWidgets(
    'Ctrl+F and the letters at once: every letter replaces the query (web, «обор» became «» or «бор»)',
    (tester) async {
      // The browser's text input is not the search's yet.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final search = FocusNode();
      final list = FocusNode();
      final controller = TextEditingController(text: 'каса');
      addTearDown(search.dispose);
      addTearDown(list.dispose);
      addTearDown(controller.dispose);
      String? searched;
      final screen = await pumpComponent(
        tester,
        DsFindScope(
          search: search,
          controller: controller,
          child: SizedBox(
            width: 300,
            child: Column(
              children: [
                DsSearchField(
                  key: const Key('search'),
                  controller: controller,
                  focusNode: search,
                  list: list,
                  onChanged: (v) => searched = v,
                ),
                Focus(focusNode: list, autofocus: true, child: const Text('x')),
              ],
            ),
          ),
        ),
      );
      final field = screen.byKey(
        DsSearchFieldHarness.kind,
        const Key('search'),
      );
      await screen.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'обор');
      expect(field.hasFocus, isTrue);
      expect(field.text, 'обор');
      // The user changes the text, and the list searches for it.
      expect(searched, 'обор');
    },
  );
}
