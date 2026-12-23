import 'dart:ui' show Tristate;

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_error_note/form_error_note.dart';

import '../../../harness_core/harness.dart';

/// Drives `FormErrorNote`, the banner of the error from a form's last save: the
/// text, the lines no field shows, the «N помилок» counter and «Наступна
/// помилка».
class FormErrorNoteHarness extends Harness {
  FormErrorNoteHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FormErrorNoteHarness>(
    'банер помилок форми',
    _isNote,
    FormErrorNoteHarness.new,
  );

  static bool _isNote(Widget w) => w is FormErrorNote;

  /// The banner it draws.
  NoticeBannerHarness get notice => first(NoticeBannerHarness.kind);

  /// The text of the error.
  String get message => notice.message;

  /// The lines under it: the messages no field or cell shows.
  List<String> get details => notice.details;

  /// «3 помилки»; `null` if there is no counter (an error without field
  /// messages).
  String? get counter {
    final counter = keyed(FormErrorNote.counterKey).evaluate();
    if (counter.isEmpty) return null;
    return (counter.first.widget as StatusPill).label;
  }

  /// «Наступна помилка».
  ButtonHarness get nextButton =>
      byKey(ButtonHarness.kind, FormErrorNote.nextButtonKey);

  bool get hasNext => keyed(FormErrorNote.nextButtonKey).evaluate().isNotEmpty;

  Future<void> next() => nextButton.tap();

  /// The flash over the banner.
  DsAttentionFlashHarness get flash => first(DsAttentionFlashHarness.kind);

  /// «Закрити».
  Future<void> close() => notice.close();

  /// The banner's own semantics node (with `tester.ensureSemantics()`): what a
  /// screen reader announces when the banner appears and reads when it takes
  /// the focus.
  SemanticsData get _node => tester.getSemantics(root).getSemanticsData();

  /// The label of that node: the text, the lines and the counter.
  String get spoken => _node.label;

  /// That node's tooltip: it must not be the hint of a button inside.
  String get spokenTooltip => _node.tooltip;

  /// Whether that node is a live region (announced as it appears).
  bool get isLiveRegion => _node.flagsCollection.isLiveRegion;

  /// Whether that node has the focus of the semantics tree: the web page
  /// focuses its element, and a screen reader reads it.
  bool get hasSpokenFocus => _node.flagsCollection.isFocused == Tristate.isTrue;
}
