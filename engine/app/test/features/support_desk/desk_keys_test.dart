// The keys of the support panel's own bar: the program does not hear of them,
// and no key it has heard of stays down for it.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/support_desk/desk_keys.dart';

const _enter = 0x70028;
const _shift = 0x700e1;

KeyData _key(KeyEventType type, [int physical = _enter]) => KeyData(
  timeStamp: Duration.zero,
  type: type,
  physical: physical,
  logical: physical,
  character: null,
  synthesized: false,
);

void main() {
  test('a key of the program passes: press, repeat, release', () {
    final keys = DeskKeys();
    for (final type in [
      KeyEventType.down,
      KeyEventType.repeat,
      KeyEventType.up,
    ]) {
      expect(keys.keeps(_key(type), inPanel: false), isFalse, reason: '$type');
    }
  });

  test('a key of the panel stays there: press, repeat, release', () {
    final keys = DeskKeys();
    for (final type in [
      KeyEventType.down,
      KeyEventType.repeat,
      KeyEventType.up,
    ]) {
      expect(keys.keeps(_key(type), inPanel: true), isTrue, reason: '$type');
    }
  });

  test('Enter that closes the panel: the program hears neither its repeat nor '
      'its release, but does hear the next one', () {
    final keys = DeskKeys()..keeps(_key(KeyEventType.down), inPanel: true);
    expect(keys.keeps(_key(KeyEventType.repeat), inPanel: false), isTrue);
    expect(keys.keeps(_key(KeyEventType.up), inPanel: false), isTrue);
    expect(keys.keeps(_key(KeyEventType.down), inPanel: false), isFalse);
    expect(keys.keeps(_key(KeyEventType.up), inPanel: false), isFalse);
  });

  test('a key held since the program is released there too', () {
    final keys = DeskKeys()
      ..keeps(_key(KeyEventType.down, _shift), inPanel: false);
    expect(keys.keeps(_key(KeyEventType.up, _shift), inPanel: true), isFalse);
  });

  test('a release lost outside the page does not hold the key back later', () {
    final keys = DeskKeys()..keeps(_key(KeyEventType.down), inPanel: true);
    expect(keys.keeps(_key(KeyEventType.down), inPanel: false), isFalse);
    expect(keys.keeps(_key(KeyEventType.up), inPanel: false), isFalse);
  });

  testWidgets('stands before the handler of the framework', (tester) async {
    final dispatcher = tester.binding.platformDispatcher;
    final framework = dispatcher.onKeyData;
    addTearDown(() => dispatcher.onKeyData = framework);
    final heard = <int>[];
    dispatcher.onKeyData = (data) {
      heard.add(data.physical);
      return true;
    };
    var inPanel = true;
    DeskKeys().install(dispatcher, () => inPanel);
    final filter = dispatcher.onKeyData!;
    expect(
      filter(_key(KeyEventType.down)),
      isFalse,
      reason: 'not handled: the browser acts on it',
    );
    expect(filter(_key(KeyEventType.up)), isFalse);
    expect(heard, [0, 0], reason: 'the empty data, never the key');
    heard.clear();
    inPanel = false;
    expect(filter(_key(KeyEventType.down)), isTrue);
    expect(heard, [_enter]);
  });
}
