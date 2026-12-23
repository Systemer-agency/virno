import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/help/help_markdown.dart';
import 'package:oblik/features/help/help_search.dart';

/// The capability pages written by the app agent:
/// they parse, carry the front matter and the mandatory sections.
void main() {
  final dir = Directory('../docs/help');
  final pages = {
    '00-about.md': 'about',
    '02-main.md': 'main',
    '20-users.md': 'users',
  };

  for (final MapEntry(key: file, value: id) in pages.entries) {
    test('$file is a valid page', () {
      final raw = File('${dir.path}/$file').readAsStringSync();
      final doc = parseHelpDocument(id, raw);
      expect(doc.meta.id, id);
      expect(doc.meta.title, isNotEmpty);
      expect(doc.meta.keywords, isNotEmpty);
      final headings = [for (final h in doc.headings) h.text];
      expect(headings, contains('Як перевірити результат'));
      expect(headings, contains('Обмеження і спрощення'));
      // No absolute paths with a user name.
      expect(raw, isNot(contains('/home/')));
      expect(raw, isNot(contains(r'C:\Users')));
    });
  }

  test('documents of «Головне» have their anchors', () {
    final doc = parseHelpDocument(
      'main',
      File('${dir.path}/02-main.md').readAsStringSync(),
    );
    final anchors = {for (final h in doc.headings) h.anchor};
    expect(
      anchors,
      containsAll(['doc-opening_balance', 'doc-manual_operation', 'wizard']),
    );
    final search = HelpSearch([HelpSearchDoc.of(doc)]);
    expect(search.search('залишк 00').single.id, 'main');
  });
}
