// Tests `DsMessageField`, the field of a message in a conversation: Enter
// sends, Shift+Enter does not, a longer text makes the field higher up to its
// limit, and what is too long is not taken.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  Future<DsMessageFieldHarness> pump(
    WidgetTester tester, {
    VoidCallback? onSend,
    int? longest,
    bool frameless = false,
  }) async {
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: DsMessageField(
          key: const Key('message'),
          id: 'message',
          hint: 'Запитайте',
          controller: controller,
          longest: longest,
          frameless: frameless,
          onSend: onSend ?? () {},
        ),
      ),
    );
    return screen.byKey(DsMessageFieldHarness.kind, const Key('message'));
  }

  testWidgets('Enter sends, Shift+Enter does not', (tester) async {
    var sent = 0;
    final field = await pump(tester, onSend: () => sent++);
    expect(field.hint, 'Запитайте');
    await field.write('Як провести документ?');
    expect(field.writes, isTrue);
    await field.enter(shift: true);
    expect(sent, 0);
    await field.enter();
    expect(sent, 1);
    expect(field.text, 'Як провести документ?');
  });

  testWidgets('the field grows with the text, but not without end', (
    tester,
  ) async {
    final field = await pump(tester);
    final one = field.size.height;
    await field.write('перший\nдругий\nтретій');
    final three = field.size.height;
    expect(three, greaterThan(one));
    await field.write(
      List.filled(DsMessageField.mostLines, 'рядок').join('\n'),
    );
    final most = field.size.height;
    await field.write(List.filled(40, 'рядок').join('\n'));
    expect(field.size.height, most);
  });

  testWidgets('what is longer than the limit is not taken', (tester) async {
    final field = await pump(tester, longest: 5);
    await field.write('1234567');
    expect(field.text, '12345');
  });

  testWidgets('without a frame it is the frame of its holder', (tester) async {
    final framed = (await pump(tester)).size.height;
    final bare = (await pump(tester, frameless: true)).size.height;
    expect(bare, lessThan(framed));
  });
}
