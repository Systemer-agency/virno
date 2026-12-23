// Harness of «Що зміниться після перезакриття» (`ClosingImpactView`): the
// changed lines of the trial balance, the entries of the steps, the VAT
// declaration and the later months, or a note that nothing changes.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/closing/closing_impact_view/closing_impact_view.dart';

import '../../../harness_core/harness.dart';

class ClosingImpactViewHarness extends Harness {
  ClosingImpactViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClosingImpactViewHarness>(
    'що зміниться після перезакриття',
    _isView,
    ClosingImpactViewHarness.new,
  );

  static bool _isView(Widget w) => w is ClosingImpactView;

  /// The changed lines of the trial balance: «Рахунок», «Назва», «Сальдо
  /// до», «Сальдо після», «Різниця», «Оборот Дт, різниця», «Оборот Кт,
  /// різниця».
  SimpleTableHarness get trialBalance =>
      byKey(SimpleTableHarness.kind, const Key('closing-impact-tb'));

  /// The changed closing entries: «Крок закриття», «Дт», «Кт», «Було»,
  /// «Стане», «Різниця».
  SimpleTableHarness get steps =>
      byKey(SimpleTableHarness.kind, const Key('closing-impact-steps'));

  /// The changed lines of the VAT declaration.
  SimpleTableHarness get vat =>
      byKey(SimpleTableHarness.kind, const Key('closing-impact-vat'));

  /// «Кроки закриття дадуть той самий результат».
  WidgetHarness get stepsUnchanged =>
      byKey(WidgetHarness.kind, const Key('closing-impact-steps-none'));

  /// «Без змін» under «Декларація з ПДВ».
  WidgetHarness get vatUnchanged =>
      byKey(WidgetHarness.kind, const Key('closing-impact-vat-none'));

  /// «Чому потрібне перезакриття: …»: the norms the month used whose versions
  /// changed, and a change of its other data.
  WidgetHarness get reasons =>
      byKey(WidgetHarness.kind, const Key('closing-impact-reasons'));

  /// «Перезакриття нічого не змінить…».
  WidgetHarness get unchanged =>
      byKey(WidgetHarness.kind, const Key('closing-impact-unchanged'));

  /// «Перезакриття зачепить і наступні закриті місяці: …».
  WidgetHarness get later =>
      byKey(WidgetHarness.kind, const Key('closing-impact-later'));

  /// The error of a re-closing that would fail.
  WidgetHarness get failed =>
      byKey(WidgetHarness.kind, const Key('closing-impact-failed'));

  /// «Перевірити документи»: the trial repost of the month's documents.
  BusyButtonHarness get repostRun =>
      byKey(BusyButtonHarness.kind, const Key('closing-impact-repost-run'));

  /// The documents that would change after a repost: «Документ», «Дата»,
  /// «Що зміниться».
  SimpleTableHarness get repost =>
      byKey(SimpleTableHarness.kind, const Key('closing-impact-repost'));

  /// «Перепроведення нічого не змінить…».
  WidgetHarness get repostNone =>
      byKey(WidgetHarness.kind, const Key('closing-impact-repost-none'));

  /// «Не перепровелися: …»: the documents that the trial repost rejected.
  WidgetHarness get repostRefused =>
      byKey(WidgetHarness.kind, const Key('closing-impact-repost-refused'));

  /// The error of the trial repost itself.
  WidgetHarness get repostError =>
      byKey(WidgetHarness.kind, const Key('closing-impact-repost-error'));

  /// The scroll view of the impact.
  ScrollController get _scroll =>
      first(WidgetHarness.ofType<SingleChildScrollView>())
          .widgetAs<SingleChildScrollView>()
          .controller!;

  /// How far the impact is scrolled down.
  double get offset => _scroll.offset;

  /// The furthest it can be scrolled.
  double get maxOffset => _scroll.position.maxScrollExtent;

  /// A table scrolls sideways inside the view (a narrow box: a dialog, a
  /// small window).
  bool get tablesScrollSideways =>
      all(WidgetHarness.ofType<SingleChildScrollView>()).any(
        (h) =>
            h.widgetAs<SingleChildScrollView>().scrollDirection ==
            Axis.horizontal,
      );

  /// The width of the trial balance itself.
  double get trialBalanceWidth => trialBalance.size.width;
}
