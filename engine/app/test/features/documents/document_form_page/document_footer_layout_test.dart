// The footer of a document form puts «Коментар» and the totals in one row.
// Totals that do not fit beside the comment wrap onto a second line, and the
// comment keeps at least 30 % of the width (the totals of a document in a
// currency take two lines, not three; without the minimum, a payroll at 1100
// leaves the comment ≈ 190 px).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// A document with as many totals as a payroll shows (accrued, the taxes,
/// ЄСВ, to pay out).
FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', {
    ...invoiceJson(),
    'totals': {
      'amount': '80838.68',
      'vat': '0.00',
      'total': '80838.68',
      'pdfo': '14550.96',
      'militaryLevy': '4041.94',
      'esv': '17784.50',
      'payout': '62245.78',
    },
  });

void main() {
  testWidgets('without totals «Коментар» ends where the fields above it do', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc()
        ..onValue('doc.get', {...invoiceJson(), 'totals': <String, Object?>{}}),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    expect(
      form.comment.rect.right,
      moreOrLessEquals(form.table().rect.right, epsilon: 1),
    );
  });

  for (final width in [1600.0, 1100.0, 860.0]) {
    testWidgets('at $width px «Коментар» keeps 30 % of the footer, every '
        'total is shown', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      tester.view.physicalSize = Size(width, 900);
      await app.screen.settle();
      // The test font (Ahem) is wider than the real one: the top bar of the
      // shell overflows below 1280 here, not in the browser.
      tester.takeException();
      final form = app.documentForm;
      final comment = form.comment.rect;
      final total = form.totalBox('total').rect;
      // The footer runs from the left edge of the comment to the right
      // edge of the totals.
      final footer = total.right - comment.left;
      expect(comment.width, greaterThanOrEqualTo(footer * 0.3 - 1));
      expect(form.total('total'), isNotEmpty);
      expect(form.total('payout'), isNotEmpty);
      expect(comment.right, lessThan(total.right));
    });
  }
}
