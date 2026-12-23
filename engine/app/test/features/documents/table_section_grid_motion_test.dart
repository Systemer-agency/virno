// Tests that the cards of a tabular section show what happens to the rows:
// * Del: the removed card folds away in place, and only then the card that took
//   its place opens;
// * Ins: the new card grows in at its place, then opens;
// * the keys never wait for an animation: a key that edits the current row
//   opens its card immediately;
// * with system animations off, everything is in place immediately.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  });

/// Opens the goods of the invoice as cards, with two rows and the cursor on the
/// first.
Future<TableSectionGridHarness> _open(WidgetTester tester) async {
  final app = await pumpApp(
    tester,
    _rpc(),
    location: '/documents/$invoiceId',
    window: const Size(1280, 900),
    store: const {
      'session.period': '2026-03',
      'ui.gridLayout.table.goods': 'cards',
    },
  );
  final goods = app.documentForm.table('goods');
  expect(goods.showsCards, isTrue);
  await goods.expandCard(0);
  await goods.insertRow();
  expect(goods.rowCount, 2);
  await goods.keys.arrowUp();
  expect(goods.currentCell.$1, 0);
  expect(goods.card(0).isExpanded, isTrue);
  return goods;
}

void main() {
  testWidgets('Del: the removed card folds away, then the card that took its '
      'place opens', (tester) async {
    final goods = await _open(tester);
    await goods.keys.send(LogicalKeyboardKey.delete);
    await goods.pump();
    // The row is gone immediately, and the cursor is on the row that took its
    // place.
    expect(goods.rowCount, 1);
    expect(goods.currentCell.$1, 0);
    // Its card folds away; the next one waits.
    expect(goods.leavingCard.exists, isTrue);
    expect(goods.cardExpandedNow(0), isFalse);
    await goods.pump(const Duration(milliseconds: 120));
    expect(goods.leavingCard.isMoving, isTrue);
    expect(goods.leavingCard.presence, lessThan(1));
    await goods.settle();
    expect(goods.leavingCard.exists, isFalse);
    expect(goods.card(0).isExpanded, isTrue);
  });

  testWidgets('a key right after Del edits the current row: its card opens '
      'at once', (tester) async {
    final goods = await _open(tester);
    await goods.keys.send(LogicalKeyboardKey.delete);
    await goods.keys.send(LogicalKeyboardKey.keyC);
    await goods.pump();
    expect(goods.isEditing, isTrue);
    expect(goods.cardExpandedNow(0), isTrue);
    await goods.settle();
    expect(goods.isEditing, isTrue);
  });

  testWidgets('Ins: the new card grows in at its place, then it opens', (
    tester,
  ) async {
    final goods = await _open(tester);
    await goods.keys.send(LogicalKeyboardKey.insert);
    await goods.pump();
    expect(goods.rowCount, 3);
    expect(goods.currentCell.$1, 1);
    expect(goods.cardMotion(1).isMoving, isTrue);
    expect(goods.cardExpandedNow(1), isFalse);
    await goods.settle();
    expect(goods.cardMotion(1).presence, 1);
    expect(goods.card(1).isExpanded, isTrue);
  });

  testWidgets('without the animations of the system a removed card is gone '
      'and the next one open at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final goods = await _open(tester);
    await goods.keys.send(LogicalKeyboardKey.delete);
    await goods.pump();
    await goods.pump();
    expect(goods.leavingCard.exists, isFalse);
    expect(goods.cardExpandedNow(0), isTrue);
    expect(goods.card(0).isExpanded, isTrue);
  });
}
