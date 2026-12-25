import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_status.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child, {ThemeData? theme}) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 900, child: child),
        ),
      ),
    ),
  );
}

void main() {
  group('StatusBadge', () {
    testWidgets('a badge is a picture and a label, or the picture alone', (
      tester,
    ) async {
      await _pump(
        tester,
        const Column(
          children: [
            StatusBadge(
              key: Key('full'),
              tone: StatusTone.success,
              icon: DsIcons.check,
              label: 'Проведено',
            ),
            StatusBadge(
              key: Key('icon'),
              tone: StatusTone.success,
              icon: DsIcons.check,
              label: 'Проведено',
              iconOnly: true,
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final full = screen.byKey(StatusBadgeHarness.kind, const Key('full'));
      final iconOnly = screen.byKey(StatusBadgeHarness.kind, const Key('icon'));
      final scheme = full.colorScheme;
      final success = scheme.toneColor(StatusTone.success);
      expect(screen.ownStyleOf('Проведено')?.color, success);
      expect(screen, showsText('Проведено'), reason: 'one label');
      // «Проведено» is the check mark, in its own green.
      final mark = iconOnly.glyph.check!;
      expect(mark.color, DsColors.virno.check);
      expect(mark.size, const Size.square(DsStatus.icon));
      expect(mark.widgetAs<CheckMark>().semanticLabel, 'Проведено');
      expect(iconOnly.countOfType<Tooltip>(), 1);
    });

    testWidgets('a narrow badge cuts its label on one line, wraps it on '
        'the lines it is given (UX6)', (tester) async {
      await _pump(
        tester,
        const Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            SizedBox(
              width: 190,
              child: StatusBadge(
                key: Key('one'),
                tone: StatusTone.warning,
                icon: DsIcons.syncProblem,
                label: 'Потребує перезакриття',
              ),
            ),
            SizedBox(
              width: 190,
              child: StatusBadge(
                key: Key('two'),
                tone: StatusTone.warning,
                icon: DsIcons.syncProblem,
                label: 'Потребує перезакриття',
                maxLines: 2,
              ),
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final one = screen.byKey(StatusBadgeHarness.kind, const Key('one'));
      final two = screen.byKey(StatusBadgeHarness.kind, const Key('two'));
      expect(one.maxLines, 1);
      expect(one.labelCut, isTrue);
      expect(two.maxLines, 2);
      expect(two.labelCut, isFalse);
    });

    testWidgets('document status: posted success, draft neutral, mark error', (
      tester,
    ) async {
      await _pump(
        tester,
        const Column(
          children: [
            DocStatusBadge(key: Key('posted'), status: DocStatus.posted),
            DocStatusBadge(key: Key('draft'), status: DocStatus.draft),
            DocStatusBadge(
              key: Key('marked'),
              status: DocStatus.draft,
              deletionMark: true,
              iconOnly: true,
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      StatusBadgeHarness badge(Key key) =>
          screen.byKey(StatusBadgeHarness.kind, key);
      final scheme = badge(const Key('draft')).colorScheme;
      Color? iconColor(Key key) => badge(key).color;
      expect(iconColor(const Key('posted')), DsColors.virno.check);
      expect(
        iconColor(const Key('draft')),
        scheme.toneColor(StatusTone.neutral),
      );
      expect(iconColor(const Key('draft')), isNot(scheme.error));
      expect(
        iconColor(const Key('marked')),
        scheme.toneColor(StatusTone.error),
      );
      expect(screen, hidesText(deletionMarkLabel), reason: 'icon only');
      expect(screen, showsTooltip(deletionMarkLabel));
    });
  });
}
