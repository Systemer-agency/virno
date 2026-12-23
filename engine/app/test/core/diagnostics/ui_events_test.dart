// The general hook for interface events (`core/diagnostics/ui_events.dart`):
// nothing happens when nobody follows; a follower sees a command with the
// user's last press (a key and its combination, within two seconds), the
// rejections of forms and the errors; the address the page was opened with is
// the first one reported.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/diagnostics/ui_events.dart';
import 'package:oblik/core/rpc/user_input.dart';
import 'package:oblik/core/validation/validation_errors.dart';

import '../rpc/user_input_harness.dart';

void main() {
  test('the first address the page was opened with stays', () {
    final ui = UiEvents(clock: UserInputClock())
      ..noteLanding(Uri.parse('https://example.com/?base=a'))
      ..noteLanding(Uri.parse('https://example.com/'));
    expect(ui.landing, Uri.parse('https://example.com/?base=a'));
  });

  testWidgets('a command with the last press; the refusals and the errors', (
    tester,
  ) async {
    var now = DateTime(2026, 12, 20, 9);
    final clock = UserInputClock(now: () => now)..install();
    addTearDown(clock.uninstall);
    final ui = UiEvents(clock: clock);
    final person = UserInputHarness(tester);
    await person.pumpWindow();

    // Nobody follows: there is nothing to see and nothing is kept.
    ui.command('post');

    final seen = <UiEvent>[];
    final sub = ui.events.listen(seen.add);
    addTearDown(sub.cancel);
    await person.pressCombo(LogicalKeyboardKey.enter, control: true);
    ui.command('post');
    // A command no press made recently (a timer of the program).
    now = now.add(const Duration(minutes: 1));
    ui
      ..command('refresh')
      ..refusal('doc.post', const [
        ValidationError(path: ['header', 'counterparty'], message: 'x'),
      ])
      ..error('flutter', type: 'StateError', stack: '#0 main');

    expect(seen, hasLength(4));
    final post = seen[0] as UiCommand;
    expect(
      (post.action, post.via, post.key),
      ('post', InputVia.key, 'Ctrl+Enter'),
    );
    final refresh = seen[1] as UiCommand;
    expect((refresh.via, refresh.key), (null, null));
    final refusal = seen[2] as UiRefusal;
    expect(refusal.method, 'doc.post');
    expect(refusal.errors.single.path, ['header', 'counterparty']);
    final error = seen[3] as UiError;
    expect((error.kind, error.type), ('flutter', 'StateError'));
  });
}
