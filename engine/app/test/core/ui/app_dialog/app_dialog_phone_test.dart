// The dialog seam on a phone: every dialog and every card of the cascade fills
// the phone as a page, those of a client module too, without a line of the
// module for it. The module here is made up: it adds an entry to the «⋮» of
// every document form (`documentForm.add`), the entry opens a dialog of the
// module through `showAppDialog`, and the dialog opens a card through
// `showAppCard`. On a tablet the same dialog and card stay windows of the
// cascade.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _entryId = 'menu-test-rates';
const _entry = Key(_entryId);

/// The card the dialog of the module opens: a new rate.
class _RateCard extends StatelessWidget {
  const _RateCard();

  @override
  Widget build(BuildContext context) => AppCard(
    title: 'Ставка: створення',
    type: 'test_rate',
    onClose: () => Navigator.of(context).pop(),
    primary: DialogPrimary.button(
      key: const Key('rate-save'),
      onPressed: () => Navigator.of(context).pop('20 %'),
      label: const Text('Записати і закрити'),
    ),
    child: const Padding(
      padding: EdgeInsets.all(DsSpace.xl),
      child: TextField(decoration: InputDecoration(labelText: 'Ставка')),
    ),
  );
}

/// The dialog of the module: the rates; «Нова ставка» opens the card.
class _RatesDialog extends StatelessWidget {
  const _RatesDialog();

  @override
  Widget build(BuildContext context) => AppDialog(
    key: const Key('test-rates'),
    title: 'Ставки модуля',
    actions: [
      OutlinedButton(
        key: const Key('rate-new'),
        onPressed: () =>
            showAppCard<String>(context, builder: (_) => const _RateCard()),
        child: const Text('Нова ставка'),
      ),
    ],
    primary: DialogPrimary.button(
      key: const Key('rates-done'),
      onPressed: () => Navigator.of(context).pop(),
      label: const Text('Готово'),
    ),
    child: const Text('Ставок ще немає.'),
  );
}

final _module = ClientModule(
  'test_rates',
  label: 'Ставки',
  contributes: [
    documentForm.add(
      DocumentExtension(
        menu: (ctx) => [
          DocumentMenuEntry(
            id: _entryId,
            label: 'Ставки модуля',
            icon: DsIcons.percentDoc,
            onPressed: () => showAppDialog<void>(
              ctx.context,
              builder: (_) => const _RatesDialog(),
            ),
          ),
        ],
      ),
    ),
  ],
);

Future<TestApp> _open(WidgetTester tester, Size window) => pumpApp(
  tester,
  standardRpc()..onValue('doc.get', invoiceJson()),
  location: '/documents/$invoiceId',
  modules: [_module],
  window: window,
);

void main() {
  testWidgets('a phone: the dialog of a module and the card it opens are '
      'pages, the path in the header, «Назад» goes back level by level', (
    tester,
  ) async {
    final app = await _open(tester, WindowSize.phone);
    final form = app.documentForm;
    final page = form.title;
    await form.moreAction(_entry);

    final dialog = app.screen.dialog;
    expect(dialog.isPage, isTrue);
    expect(dialog.title, 'Ставки модуля');
    expect(dialog.dismissButton.look, ButtonLook.icon);
    await app.screen.button(const Key('rate-new')).tap();

    final card = app.screen.appCard;
    expect(card.isPage, isTrue);
    expect(card.path, '$page › Ставка: створення');
    expect(card.header, endsWith('Ставка: створення'));
    expect(app.screen.button(const Key('rate-save')), isShown);

    // «Назад» of the card: back to the dialog of the module.
    await card.backButton.tap();
    expect(app.screen.appCards, isEmpty);
    expect(app.screen.dialog.isPage, isTrue);
    // «Назад» of the dialog: back to the form.
    await app.screen.dialog.dismissButton.tap();
    expect(app.screen.has(AppDialogHarness.kind), isFalse);
    expect(form.mainButton, isShown);
  });

  testWidgets('a tablet: the same dialog and card stay windows of the '
      'cascade', (tester) async {
    final app = await _open(tester, WindowSize.tabletLandscape);
    await app.documentForm.moreAction(_entry);
    final dialog = app.screen.dialog;
    expect(dialog.isPage, isFalse);
    expect(dialog.frameRect.width, DialogSize.medium.maxWidth);
    expect(dialog.dismissButton.label, 'Скасувати');
    await app.screen.button(const Key('rate-new')).tap();
    final card = app.screen.appCard;
    expect(card.isPage, isFalse);
    expect(card.cancelButton, isShown);
    expect(card.closeButton, isShown);
  });
}
