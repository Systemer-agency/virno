// Drives «Ввести на підставі» of a document form: the submenu of «⋮» with the
// entries of `doc.basedOnOption.list`, and the dialogs an entry may open over
// the source (unavailable, a duplicate, «не проведено», a rejection of
// `doc.new`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// The submenu «Ввести на підставі» of a document form.
extension BasedOnFormActions on DocumentFormHarness {
  /// «На підставі ▾» in the title bar, the form's only such button
  /// (`action:doc-based-on-button`).
  EntryMenuButtonHarness get basedOnButton =>
      first(EntryMenuButtonHarness.kind);

  /// Whether the title bar has «На підставі ▾».
  bool get hasBasedOnButton => has(EntryMenuButtonHarness.kind);

  /// «На підставі ▾» clicked: the menu of the kinds under it.
  Future<BasedOnMenuHarness> openBasedOnButton() async {
    await basedOnButton.openMenu();
    return BasedOnMenuHarness(tester);
  }

  /// Opens the same menu with Alt+B, wherever the keyboard is in the form.
  Future<BasedOnMenuHarness> openBasedOnByKey() async {
    await keys.basedOn();
    return BasedOnMenuHarness(tester);
  }

  /// «⋮» → «Ввести на підставі»: the submenu with the entries is open.
  Future<BasedOnMenuHarness> openBasedOn() async {
    final menu = await openMore();
    await menu.choose(const Key('doc-based-on'));
    return BasedOnMenuHarness(tester);
  }
}

/// The open menu of «⋮» with the submenu «Ввести на підставі».
class BasedOnMenuHarness extends MenuHarness {
  BasedOnMenuHarness(super.tester);

  /// «Ввести на підставі» (the submenu entry of «⋮»).
  ButtonHarness get submenu => item(const Key('doc-based-on'));

  /// The menu entry for the document kind [type] (`based-on-<type>`).
  ButtonHarness option(String type) => item(Key('based-on-$type'));

  /// Whether the entry [type] looks unavailable (ⓘ before its label).
  bool isMarkedUnavailable(String type) =>
      option(type).inside(find.byIcon(Icons.info_outline)).evaluate().length ==
      1;

  /// How many ⓘ marks of unavailable entries the screen shows.
  int get unavailableMarks =>
      inside(find.byIcon(Icons.info_outline)).evaluate().length;

  /// Clicks the entry [type].
  Future<void> chooseOption(String type) => option(type).tap();
}

/// A dialog of an entry of «Ввести на підставі» (on the screen, over the
/// source document): its main and secondary buttons by their keys.
class BasedOnDialogHarness extends AppDialogHarness {
  BasedOnDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BasedOnDialogHarness>(
    'діалог «Ввести на підставі»',
    _isDialog,
    BasedOnDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Відкрити <номер>» of the document [id] already entered.
  ButtonHarness openButton(String id) =>
      screen.button(Key('based-on-open-$id'));

  /// «Створити «<альтернатива>»» (main) or «Створити ще одну» (secondary)
  /// of an unavailable entry.
  ButtonHarness get alternativeButton =>
      screen.button(const Key('based-on-alternative'));

  /// «Створити ще одну» of a duplicate.
  ButtonHarness get createAnotherButton =>
      screen.button(const Key('based-on-create-another'));

  /// «Закрити» (`based-on-close`).
  ButtonHarness get closeDismissButton =>
      screen.button(const Key('based-on-close'));
}

/// The dialogs of «Ввести на підставі» on the screen.
extension BasedOnDialogs on ScreenHarness {
  /// Why the entry cannot be entered, with the right document instead.
  BasedOnDialogHarness get basedOnUnavailable =>
      byKey(BasedOnDialogHarness.kind, const Key('based-on-unavailable'));

  /// «… вже введено»: the document of this kind already entered.
  BasedOnDialogHarness get basedOnDuplicate =>
      byKey(BasedOnDialogHarness.kind, const Key('based-on-duplicate'));

  /// The refusal of `doc.new` over the source.
  BasedOnDialogHarness get basedOnError =>
      byKey(BasedOnDialogHarness.kind, const Key('based-on-error'));

  /// «Документ не проведено»: post the source first.
  ConfirmDialogHarness get basedOnNeedsPost =>
      byKey(ConfirmDialogHarness.kind, const Key('based-on-needs-post'));

  /// «Провести і створити» of [basedOnNeedsPost].
  ButtonHarness get basedOnPostAndCreateButton =>
      button(const Key('based-on-post-and-create'));

  /// «Повернутися до документа-підстави» of a new document the server
  /// refused.
  ButtonHarness get backToSourceButton => button(const Key('back-to-source'));
}
