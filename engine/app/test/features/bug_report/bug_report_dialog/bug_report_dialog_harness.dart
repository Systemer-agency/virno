// Harness of «Повідомити про проблему» (`BugReportDialog`): the fields, the
// screenshot and its preview, «Що буде надіслано», «Надіслати», the result
// with «Відкрити» and the error; the shortcut Ctrl+Shift+B and the button of
// the top bar.
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bug_report/bug_report_dialog/bug_report_dialog.dart';

import '../../../harness_core/harness.dart';

class BugReportDialogHarness extends AppDialogHarness {
  BugReportDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BugReportDialogHarness>(
    'повідомлення про проблему',
    _isDialog,
    BugReportDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is BugReportDialog;

  /// «Що сталося *».
  FieldHarness get titleField => field('title');

  /// «Опис».
  FieldHarness get descriptionField => field('description');

  /// «Контакт для відповіді» (the server of reports of the program only).
  FieldHarness get contactField => field('contact');

  /// «Додати знімок екрана».
  DsCheckboxHarness get screenshot => field('screenshot').checkbox;

  /// «Додати технічний журнал».
  DsCheckboxHarness get journal => field('journal').checkbox;

  /// «Додати дані з бази».
  DsCheckboxHarness get data => field('data').checkbox;

  /// «Переглянути технічний журнал» (an expansion tile).
  WidgetHarness get journalView =>
      byKey(WidgetHarness.kind, const Key('bug-report-journal'));

  /// The JSON under [journalView]: exactly what is sent as `context`.
  WidgetHarness get journalText =>
      byKey(WidgetHarness.kind, const Key('bug-report-journal-text'));

  /// The text of [journalText].
  String get journalJson => journalText.widgetAs<SelectableText>().data ?? '';

  /// «Зберегти у файл» (the server of reports of the program only).
  ButtonHarness get fileButton => button(const Key('bug-report-file'));

  /// Where the file went, in the result of «Зберегти у файл».
  WidgetHarness get savedTo =>
      byKey(WidgetHarness.kind, const Key('bug-report-saved'));

  /// A click on the screenshot row (as the user clicks the row).
  Future<void> toggleScreenshot() => screenshot.tap();

  WidgetHarness get preview =>
      byKey(WidgetHarness.kind, const Key('bug-report-preview'));

  /// The preview as a picture with marks.
  MarkedImageHarness get previewImage =>
      byKey(MarkedImageHarness.kind, const Key('bug-report-preview'));

  /// «Позначити на знімку» / «Змінити позначки (N)».
  ButtonHarness get markupButton => button(const Key('bug-report-markup'));

  /// Opens the mark editor (a click on «Позначити на знімку»).
  Future<void> openMarkup() => markupButton.tap();

  /// Opens the editor by a click on the preview.
  Future<void> openMarkupFromPreview() => preview.tap();

  /// «Що буде надіслано» (an expansion tile).
  WidgetHarness get details =>
      byKey(WidgetHarness.kind, const Key('bug-report-details'));

  /// The list of collected context under [details].
  WidgetHarness get summary =>
      byKey(WidgetHarness.kind, const Key('bug-report-summary'));

  /// Opens «Що буде надіслано» (a click on its title).
  Future<void> openDetails() => details.tap();

  ButtonHarness get sendButton => button(const Key('bug-report-save'));

  Future<void> send() => sendButton.tap();

  /// Presses «Надіслати» when marks are burned into the screenshot: the engine
  /// encodes the PNG outside the fake clock of the test, so frames are pumped
  /// while it runs, until the button stops spinning.
  Future<void> sendBurningMarks() async {
    await sendButton.tapWithoutSettle();
    await tester.pump();
    for (var i = 0; i < 200 && sendButton.exists && sendButton.isBusy; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
    await settle();
  }

  /// «Відкрити» for the issue in the result.
  ButtonHarness get openButton => button(const Key('bug-report-open'));

  /// The banner of a failed send (the banner of the form dialog).
  ErrorBannerHarness get error => first(ErrorBannerHarness.kind);

  /// «Готово» of the result.
  ButtonHarness get doneButton => button(const Key('bug-report-done'));

  /// «Від імені: …»: the GitHub account the issue is filed under.
  WidgetHarness get author =>
      byKey(WidgetHarness.kind, const Key('bug-report-author'));

  /// «Причина: …» of a report that waits in the queue.
  WidgetHarness get reason =>
      byKey(WidgetHarness.kind, const Key('bug-report-reason'));
}

extension BugReportLookup on Harness {
  /// The report dialog on the screen.
  BugReportDialogHarness get bugReportDialog =>
      first(BugReportDialogHarness.kind);

  /// «Повідомити про проблему» of the top bar.
  ToolbarIconButtonHarness get bugReportButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('bug-report-button'));

  /// «Повідомити про проблему» over the barrier of an open dialog.
  ToolbarIconButtonHarness get dialogBugReportButton => byKey(
    ToolbarIconButtonHarness.kind,
    const Key('dialog-bug-report-button'),
  );

  /// How brightly «Повідомити про проблему» over an overlay is lit: 0 means
  /// under the dimming like the rest of the page (the dimmed button of the top
  /// bar shows through), 1 means lit under the mouse.
  double get dialogBugReportLight => byKey(
    WidgetHarness.kind,
    const Key('dialog-bug-report-veil'),
  ).widgetAs<AnimatedOpacity>().opacity;

  /// How many «Повідомити про проблему» buttons a screen reader hears now
  /// (nodes of the semantics tree whose label or tooltip says it; the button of
  /// the top bar under a dialog's barrier is not in the tree). 0 while
  /// semantics are off.
  int get bugReportButtonsHeard {
    var heard = 0;
    bool visit(SemanticsNode node) {
      if (node.label.contains('Повідомити про проблему') ||
          node.tooltip.contains('Повідомити про проблему')) {
        heard++;
      }
      node.visitChildren(visit);
      return true;
    }

    for (final view in RendererBinding.instance.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      if (root != null) visit(root);
    }
    return heard;
  }

  /// How many Material `Dialog`s are open (the palette, the report).
  int get materialDialogCount => count(WidgetHarness.ofType<Dialog>());
}

extension BugReportKeys on HarnessKeyboard {
  /// Presses Ctrl+Shift+B, «Повідомити про проблему».
  Future<void> bugReport() => ctrlShift(LogicalKeyboardKey.keyB);
}
