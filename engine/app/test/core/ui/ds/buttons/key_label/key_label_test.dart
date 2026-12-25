// Tests `KeyLabel`: the key at the end of a label steps back, words in brackets
// do not, and the whole label is still one text.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  const labels = {
    'Створити (Ins)': '(Ins)',
    'Оновити (Ctrl+Shift+F5)': '(Ctrl+Shift+F5)',
    'Провести і закрити (Ctrl+Enter)': '(Ctrl+Enter)',
    'Пояснення (F8)': '(F8)',
    'Позначити на вилучення (Del)': '(Del)',
    'Записати (⌘+S)': '(⌘+S)',
    'Записати (⌘S)': '(⌘S)',
    'Створити (⌥=)': '(⌥=)',
    'Записати': '',
    'Імпорт вхідних ПН і РК (XML)': '',
    'Файли (2)': '',
    'Зареєстровано покупцем (симуляція) (F9)': '(F9)',
  };

  for (final MapEntry(key: label, value: key) in labels.entries) {
    testWidgets('«$label»', (tester) async {
      final screen = await pumpComponent(tester, KeyLabel(label));
      final shown = screen.first(KeyLabelHarness.kind);
      expect(shown.label, label);
      expect(shown.steppedBack, key);
    });
  }
}
