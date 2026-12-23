// Tests `SectionTitle`, the heading of a page section: the minor variant uses a
// lighter role, and commands sit at its right.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('a title and a minor title, each with its role', (tester) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 600,
        child: Column(
          children: [
            SectionTitle(
              'Реквізити',
              key: const Key('major'),
              trailing: [
                TextButton(onPressed: () {}, child: const Text('Змінити')),
              ],
            ),
            const SectionTitle.minor('Таблиця', key: Key('minor')),
          ],
        ),
      ),
    );
    final major = screen.byKey(SectionTitleHarness.kind, const Key('major'));
    final minor = screen.byKey(SectionTitleHarness.kind, const Key('minor'));
    expect((major.text, major.isMinor), ('Реквізити', false));
    expect((minor.text, minor.isMinor), ('Таблиця', true));
    expect(
      [for (final b in major.all(ButtonHarness.kind)) b.label],
      ['Змінити'],
    );
    // The two roles look different.
    expect(major.style, isNot(minor.style));
  });

  // On a phone a title cut with «…» loses words («Склад звітності: мале
  // підприємст…»), so there it wraps; on wider screens it keeps its line limit
  // and «…».
  const long = 'Склад звітності: мале підприємство, фінансова звітність за рік';
  for (final (window, phone) in [
    (WindowSize.phone, true),
    (WindowSize.tablet, false),
  ]) {
    testWidgets('a long title on ${window.width.toInt()} px '
        '${phone ? 'wraps' : 'keeps one line with «…»'}', (tester) async {
      final screen = await pumpComponent(
        tester,
        const SizedBox(
          width: 300,
          child: Column(
            children: [
              SectionTitle(long, key: Key('plain')),
              SectionTitle(
                long,
                key: Key('icon'),
                icon: Icons.description_outlined,
              ),
            ],
          ),
        ),
        window: window,
      );
      for (final key in const [Key('plain'), Key('icon')]) {
        final title = screen.byKey(SectionTitleHarness.kind, key);
        expect(title.isCut, !phone, reason: '$key');
        if (phone) {
          expect(title.textHeight, greaterThan(30), reason: '$key');
        }
      }
    });
  }
}
