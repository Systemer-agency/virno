// Drives a section page (`SectionPage`), the workplace of the section (the
// search, «Створити», «Потребує уваги», «Нещодавні», the «Усе в розділі»
// index), and also what the tests of a processor page need beyond
// `ProcessorHarness`.
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/recent_documents.dart';
import 'package:oblik/features/sections/section_page/section_page.dart';

import '../../../harness_core/harness.dart';
import 'attention_block/attention_block_harness.dart';
import 'create_sheet/create_sheet_harness.dart';
import 'recent_block/recent_block_harness.dart';
import 'section_bar/section_bar_harness.dart';
import 'section_index/section_index_harness.dart';
import 'section_search/section_search_harness.dart';
import 'workspace_actions/workspace_actions_harness.dart';

export 'attention_block/attention_block_harness.dart';
export 'create_sheet/create_sheet_harness.dart';
export 'recent_block/recent_block_harness.dart';
export 'section_bar/section_bar_harness.dart';
export 'section_index/section_index_harness.dart';
export 'section_search/section_search_harness.dart';
export 'workspace_actions/workspace_actions_harness.dart';

class SectionPageHarness extends Harness {
  SectionPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionPageHarness>(
    'розділ',
    _isPage,
    SectionPageHarness.new,
  );

  static bool _isPage(Widget w) => w is SectionPage;

  PageFrameHarness get frame => first(PageFrameHarness.kind);

  /// The line under the title: what the area is about (the subtitle of
  /// the title bar).
  String? get summary => frame.subtitle;

  /// The section icon in its accent-coloured square before the title.
  WidgetHarness get sectionMark =>
      byKey(WidgetHarness.kind, const Key('ws-section-mark'));

  /// «Оновити» of the title bar (Ctrl+Shift+F5).
  ToolbarIconButtonHarness get refreshButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('ws-refresh'));

  SectionSearchFieldHarness get search => first(SectionSearchFieldHarness.kind);

  SectionSearchResultsHarness get results =>
      first(SectionSearchResultsHarness.kind);

  WorkspaceActionsHarness get actions => first(WorkspaceActionsHarness.kind);

  AttentionBlockHarness get attention => first(AttentionBlockHarness.kind);

  RecentBlockHarness get recentBlock => first(RecentBlockHarness.kind);

  SectionIndexHarness get index => first(SectionIndexHarness.kind);

  /// The index of the section shown on the page of this one («Довідники» on
  /// «Адміністрування»).
  SectionIndexHarness get annexIndex => all(SectionIndexHarness.kind).last;

  /// The row «Усе в розділі» under the title of a section with journals.
  SectionBarHarness get bar => first(SectionBarHarness.kind);

  /// The index of the section, opened from its row where it has one.
  Future<SectionIndexHarness> openIndex() async {
    if (bar.exists) await bar.open();
    return index;
  }

  /// The floating button «Створити» of a phone.
  FloatingActionHarness get createButton => first(FloatingActionHarness.kind);

  /// The sheet «Створити» the floating button opened (over the page).
  CreateSheetHarness get createSheet =>
      ScreenHarness(tester).first(CreateSheetHarness.kind);

  /// «ⓘ» next to the title on a phone, which shows the line of the area.
  ToolbarIconButtonHarness get aboutButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('ws-about-button'));

  /// A finger moves the page by [by] from the middle of «Потребує уваги»
  /// (negative `dy` scrolls the page down), in steps of a frame each, as a hand
  /// moves, and lifts without a fling. Pulling the page down at the top
  /// refreshes it.
  Future<void> swipe(Offset by) async {
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(
        attention.center,
        kind: PointerDeviceKind.touch,
      );
      const steps = 20;
      for (var i = 0; i < steps; i++) {
        await finger.moveBy(by / steps.toDouble());
        await tester.pump(const Duration(milliseconds: 16));
      }
      await tester.pump(const Duration(milliseconds: 200));
      await finger.up();
    });
    await settle();
  }

  /// The block that has the keyboard: `search`, `actions` («Створити»),
  /// `attention` («Потребує уваги»), `recent` («Нещодавні»), `index` («Усе в
  /// розділі»); `null` if none of them does (the shell, the title bar).
  String? get focusedBlock {
    if (search.field.hasFocus) return 'search';
    if (bar.exists && bar.toggle.hasFocus) return 'bar';
    if (actions.exists && actions.hasFocus) return 'actions';
    if (attention.exists && attention.hasFocus) return 'attention';
    if (recentBlock.exists && recentBlock.hasFocus) return 'recent';
    if (index.exists && index.hasFocus) return 'index';
    return null;
  }

  /// The page texts cut across a line: a paragraph shorter than its own lines
  /// (a parent gave it less height than they need). A text that ends with «…»
  /// after its last allowed line is not cut across.
  List<String> get textsCutAcross => [
    for (final e
        in find
            .descendant(of: root, matching: find.byType(RichText))
            .evaluate())
      // The labels of the plain buttons of the theme (a fixed height, one line)
      // are not looked at: the test font draws them taller than the fonts of
      // the client.
      if (e.findAncestorWidgetOfExactType<TextButton>() == null)
        if (e.renderObject case final RenderParagraph p
            when p.hasSize &&
                p.size.width > 0 &&
                p.size.height + 0.5 < p.getMaxIntrinsicHeight(p.size.width))
          p.text.toPlainText(),
  ];

  /// The rectangles of the blocks from the top that are on the page:
  /// «Створити», «Потребує уваги», «Нещодавні», «Усе в розділі».
  List<Rect> get blockRects => [
    if (actions.exists) actions.rect,
    if (attention.exists) attention.rect,
    if (recentBlock.exists) recentBlock.rect,
    if (index.exists) index.rect,
  ];

  /// The key legend under «Нещодавні».
  WidgetHarness get legend => byKey(WidgetHarness.kind, const Key('ws-legend'));

  /// «Спершу створіть організацію».
  EmptyStateHarness get noOrganization =>
      byKey(EmptyStateHarness.kind, const Key('ws-no-org'));

  /// The titles of the blocks from the top: «Створити» (or «Відкрити»),
  /// «Потребує уваги»,
  /// «Нещодавні», «Усе в розділі».
  List<String> get blockTitles => [
    for (final t in all(SectionTitleHarness.kind))
      if (!t.isMinor &&
          const [
            'Створити',
            'Відкрити',
            'Потребує уваги',
            'Нещодавні',
            'Усе в розділі',
          ].contains(t.text))
        t.text,
  ];

  /// The item [code] of kind [itemKind] (`processor`, `report`, …) of the
  /// index (key `section-item-<kind>-<code>`).
  WidgetHarness item(String itemKind, String code) =>
      byKey(WidgetHarness.kind, Key('section-item-$itemKind-$code'));

  /// The star «в обране» of the report [code] in its row (key
  /// `section-fav-<code>`).
  ToolbarIconButtonHarness star(String code) =>
      byKey(ToolbarIconButtonHarness.kind, Key('section-fav-$code'));

  /// Opens the item with a click (on a phone its group unfolds first).
  Future<void> openItem(String itemKind, String code) async {
    await index.reveal(itemKind, code);
    await item(itemKind, code).tap();
  }

  /// «Нещодавні».
  SectionTitleHarness get recentTitle =>
      byKey(SectionTitleHarness.kind, const Key('ws-recent-title'));

  /// The table of the section's latest documents.
  DenseTableHarness get recent =>
      first(WidgetHarness.ofType<RecentDocumentsTable>())
          .first(DenseTableHarness.kind);
}

/// Focus checks of a processor page.
extension ProcessorFocus on ProcessorHarness {
  /// The label of the outlined button that has the focus («До розділу
  /// (Esc)» of the title bar), `null` when the focus is elsewhere.
  String? get focusedOutlinedButton {
    for (final b in all(ButtonHarness.kind)) {
      if (b.look == ButtonLook.outlined && b.hasFocus) return b.label;
    }
    return null;
  }
}
