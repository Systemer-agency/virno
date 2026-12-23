import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/catalog_card.dart';
import '../../../core/ui/ds/ds.dart';
import '../catalog_item_page/catalog_item_actions.dart';
import '../catalog_item_page/catalog_item_page.dart';

/// A catalog item card in a dialog over the form: a new item created from a
/// picker («Створити», Ins) or the chosen one (Ctrl+Shift+F4 in a reference
/// field).
///
/// The card ([CatalogItemForm] in embedded mode) is the content of an `AppCard`
/// opened with `showAppCard`: cards stack as a cascade with the path in the
/// header. A new item opens as the quick card, and «Усі реквізити» (Alt+A)
/// shows the rest; an existing one opens in full. Ctrl+Enter saves and closes,
/// Ctrl+S saves and stays (the item is then being edited), Esc closes and asks
/// about unsaved changes as the card page does. A new item starts from
/// `catalog.new` with [org] (the form's organization), [choice] (the field's
/// strict conditions) and [initialName] (the typed text).
///
/// Returns the last item saved in the card (after Ctrl+Enter, or after Ctrl+S
/// and then Esc), or `null` if nothing was saved. Dialogs stack: a picker of
/// the card opens over it, and its «Створити» opens another card. When the page
/// under them changes, each card with unsaved changes asks first, then all of
/// them close. A click beside the card does not discard what was typed in it.
Future<CatalogItem?> showCatalogItemDialog(
  BuildContext context, {
  required String type,
  String? id,
  String? org,
  ChoiceRequest? choice,
  String? initialName,
  bool isGroup = false,
  String? subtype,
}) => showAppCard<CatalogItem>(
  context,
  builder: (_) => CatalogItemDialog(
    // The card is found by this key; the `AppCard` under it has it too.
    key: ValueKey('catalog-dialog:$type'),
    type: type,
    id: id,
    org: org,
    choice: choice,
    initialName: initialName,
    isGroup: isGroup,
    subtype: subtype,
  ),
);

/// [CatalogCardOpener] of [catalogCardOpenerProvider]: the pickers and
/// reference fields of `core/ui` open cards through it.
Future<CatalogItem?> openCatalogCard(
  BuildContext context,
  CatalogCardRequest request,
) => showCatalogItemDialog(
  context,
  type: request.type,
  id: request.id,
  org: request.org,
  choice: request.choice,
  initialName: request.initialName,
  isGroup: request.isGroup,
  subtype: request.subtype,
);

/// Content of [showCatalogItemDialog]; self-contained: the type's metadata
/// and the data come from providers.
class CatalogItemDialog extends ConsumerWidget {
  const CatalogItemDialog({
    super.key,
    required this.type,
    this.id,
    this.org,
    this.choice,
    this.initialName,
    this.isGroup = false,
    this.subtype,
  });

  final String type;
  final String? id;
  final String? org;
  final ChoiceRequest? choice;
  final String? initialName;
  final bool isGroup;

  /// The subtype of a new item in a subtyped catalog.
  final String? subtype;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // The form is the content of an `AppCard`, so it knows its title and
    // whether it is the quick card or the full one. Until the metadata arrives
    // (as a rule, the field or picker that opened the card has already read
    // it), the card waits in its own container.
    final meta = ref.watch(catalogTypeProvider(type));
    if (meta.value case final m?) {
      return CatalogItemForm(
        meta: m,
        id: id,
        group: isGroup,
        org: org,
        choice: choice,
        initialName: initialName,
        subtype: subtype,
        onClose: (item) => Navigator.of(context).pop(item),
      );
    }
    return AppCard(
      key: ValueKey('catalog-dialog:$type'),
      type: type,
      title: 'Довідник',
      onClose: () => Navigator.of(context).pop(),
      child: SizedBox(
        height: DialogSize.minHeight / 2,
        child: AsyncView<CatalogTypeMeta?>(
          value: meta,
          onRetry: () => ref.invalidate(catalogTypesProvider),
          data: (m) =>
              EmptyState(message: 'Сервер не містить довідника «$type»'),
        ),
      ),
    );
  }
}

/// A card opened from a field, as the content of an [AppCard]: it tells the
/// container what it is ([title], unsaved changes) and how much room it wants
/// ([size]: the quick card, the full one, a table part to fill), and provides
/// its buttons: «Друк» and «Записати і закрити ▾» (with «Записати» in its menu)
/// from the card's actions. The cascade, the path and the single scrim belong
/// to the container (`showAppCard`). Its keys: Ctrl+S, Ctrl+Enter, Esc, Ctrl+H,
/// Ctrl+P.
class CatalogItemCardFrame extends StatelessWidget {
  const CatalogItemCardFrame({
    super.key,
    required this.type,
    required this.title,
    required this.dirty,
    required this.size,
    required this.scope,
    required this.onClose,
    required this.child,
    this.print,
  });

  final String type;
  final String title;
  final bool dirty;
  final CardSize size;
  final FocusScopeNode scope;
  final VoidCallback onClose;
  final Widget? print;
  final Widget child;

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: false,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop) onClose();
    },
    child: CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
      child: FocusScope(
        node: scope,
        autofocus: true,
        child: AppCard(
          key: ValueKey('catalog-dialog:$type'),
          type: type,
          title: title,
          changed: dirty,
          size: size,
          onClose: onClose,
          cancelKey: const Key('catalog-cancel'),
          actions: [?print],
          // «Записати і закрити ▾» with «Записати» in its menu. It is a
          // separate group, placed by the order of the card's row:
          // `ActionButtons` orders itself after everything
          // (`NumericFocusOrder(infinity)`), which would put it after
          // «Скасувати». «Записати і закрити» is the host's: Ctrl+Enter is its
          // key.
          primary: DialogPrimary.hostActions(
            buttons: FocusTraversalGroup(
              child: ActionButtons(only: [CatalogItemActionIds.saveAndClose]),
            ),
          ),
          child: child,
        ),
      ),
    ),
  );
}
