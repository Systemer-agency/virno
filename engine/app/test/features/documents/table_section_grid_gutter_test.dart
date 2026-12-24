// The «Таблиця / Картки» switch of a tabular section has its own space. If the
// label of the last column were only moved away from the switch in the right
// corner of the header, a narrow last column would lose 32 px and its header
// would be cut. So:
// * the columns share the width minus the switch's space: the narrow last
//   column keeps its width and its whole header, and the switch is to the right
//   of it, in the header;
// * in a section wider than the window, End puts the cursor on the last column,
//   and its header is whole, left of the switch.
//
// The tests are generic: a made-up table of the made-up type of the proof tests
// (`tasting_act`), no type of the program. The program's font is loaded,
// because whether a label is cut depends on the widths of its letters.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/table_section_grid.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../proof/proof_fixtures.dart';
import '../../support/fake_rpc.dart';
import '../../support/test_app.dart';

/// A table part whose last column is narrow (a count, as wide as its values and
/// its label: a measured column); [extra] columns make it wider than the
/// window.
JsonMap _bottlesTable({int extra = 0}) => {
  'name': 'bottles',
  'label': 'Пляшки',
  'fields': [
    fieldOf('variety', 'Сорт', 'REF', refType: varietyType, required: true),
    fieldOf('lot', 'Партія', 'PERIOD'),
    for (var i = 1; i <= extra; i++) fieldOf('extra$i', 'Ознака $i', 'STRING'),
    fieldOf('count', 'Пляшок', 'INT'),
  ],
};

FakeRpc _rpc({int extra = 0}) {
  final act = tastingAct();
  return proofRpc(
    meta: tastingMeta(
      tables: [
        _bottlesTable(extra: extra),
        marksTable(),
        costsTable(),
      ],
    ),
    act: {
      ...act,
      'tables': {
        ...asJsonMap(act['tables']),
        'bottles': [
          {
            'variety': merlotId,
            r'variety$': 'Мерло',
            'lot': '2025-09',
            'count': 3,
          },
        ],
      },
    },
  );
}

Future<void> _loadAppFont() async {
  final loader = FontLoader(AppTheme.fontFamily);
  for (final f in ['Regular', 'Medium', 'SemiBold', 'Bold']) {
    final bytes = File('assets/fonts/InterTight-$f.ttf').readAsBytesSync();
    loader.addFont(Future.value(ByteData.sublistView(bytes)));
  }
  await loader.load();
}

/// Checks that the switch is right of the header of [column], in the header
/// row.
void _expectRightOf(TableSectionGridHarness grid, String column, String at) {
  final last = grid.headerCellRect(column);
  final button = grid.layoutToggle.button.rect;
  final top = grid.rect.top;
  expect(button.left, greaterThanOrEqualTo(last.right - 0.5), reason: at);
  expect(button.top, greaterThanOrEqualTo(top - 0.5), reason: at);
  // In the header, as tall as its labels (one line or two).
  expect(
    button.bottom,
    lessThanOrEqualTo(top + grid.headerHeight + 0.5),
    reason: at,
  );
  expect(grid.headerLabel(column).isCut, isFalse, reason: at);
}

void main() {
  setUpAll(_loadAppFont);

  for (final window in const [Size(1280, 700), Size(1920, 1080)]) {
    final at = '${window.width.toInt()}×${window.height.toInt()}';

    testWidgets('$at: the narrow last column keeps its width and its '
        'header; the switch stands right of it', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.document(actId),
        window: window,
      );
      final grid = app.documentForm.table('bottles');
      expect(grid.showsCards, isFalse);
      expect(grid.layoutToggle, isShown);
      expect(grid.headerLabel('Сорт').isCut, isFalse, reason: at);
      _expectRightOf(grid, 'Пляшок', at);
      expect(
        grid.layoutToggle.button.rect.right,
        closeTo(grid.rect.right, 0.5),
        reason: at,
      );
      expect(TableSectionGridState.layoutGutter, DsSize.control);
    });
  }

  testWidgets('1280×700, a section wider than the window: End shows the '
      'last column with its whole header, left of the switch', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(extra: 14),
      location: AppRoutes.document(actId),
      window: const Size(1280, 700),
    );
    final grid = app.documentForm.table('bottles');
    expect(
      grid.headerCellRect('Пляшок').left,
      greaterThan(grid.rect.right),
      reason: 'the columns are wider than the window',
    );
    await grid.select(0, 'Партія');
    await grid.keys.end();
    expect(grid.currentColumn, 'Пляшок');
    _expectRightOf(grid, 'Пляшок', 'End');
  });
}
