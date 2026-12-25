import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/prepared_forms.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_focus_place.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/typed_ahead.dart';
import 'catalog_item_actions.dart' show historyShortcut;
import 'catalog_item_form.dart';

export 'catalog_item_data.dart' show applyChoiceChanges, SavedCatalogItemRoute;
export 'catalog_item_form.dart';

/// The address parameter of a new item in a subtyped catalog that gives its
/// subtype (`/catalogs/analytic_object/new?subtype=projects.project`).
const subtypeParam = 'subtype';

/// The card page of a catalog item (`/catalogs/<type>/<id>`, `…/new`): the
/// card ([CatalogItemForm]) with the values of a new item from the address.
class CatalogItemPage extends ConsumerWidget {
  const CatalogItemPage({
    super.key,
    required this.type,
    this.id,
    this.parent,
    this.group = false,
    this.copyOf,
    this.leaveKey,
    this.focus,
    this.draft,
    this.prepared,
    this.query = const <String, String>{},
  });

  final String type;

  /// The address query of a new item: `?counterparty=<id>` fills the
  /// «counterparty» field ([_prefillOf]). The route passes it in, so the card
  /// does not depend on the router state, which would rebuild it on every
  /// change of the address and of the page over it.
  final Map<String, String> query;

  /// The one-time key of the initial body of a new item
  /// ([CatalogItemForm.draft]).
  final String? draft;

  /// Set for the page of an item saved from a card opened with an initial body.
  final PreparedFormSession? prepared;

  /// `null` for a new item.
  final String? id;
  final String? parent;
  final bool group;

  /// A new item copies the item with this id (F9 in the list).
  final String? copyOf;

  /// The `pageKey` of the route that shows the card: its `onExit` asks the card
  /// before the side menu, Ctrl+K or a link takes it away ([LeaveGuards]).
  final LocalKey? leaveKey;

  /// Where the keyboard was in the card of a new item before its first save
  /// gave it this address ([CatalogItemForm.focus]).
  final FormFocusPlace? focus;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final meta = ref.watch(catalogTypeProvider(type));
    return AsyncView<CatalogTypeMeta?>(
      value: meta,
      onRetry: () => ref.invalidate(catalogTypesProvider),
      data: (m) {
        if (m == null) {
          _refuseDraft(ref, 'Сервер не містить довідника «$type»');
          return PageFrame(
            title: 'Довідник не знайдено',
            child: EmptyState(message: 'Сервер не містить довідника «$type»'),
          );
        }
        return CatalogItemForm(
          meta: m,
          id: id,
          parent: parent,
          group: group,
          copyOf: copyOf,
          leaveKey: leaveKey,
          focus: focus,
          draft: draft,
          prepared: prepared,
          prefill: id == null ? _prefillOf(m) : const {},
          // `?subtype=` of a new item of a subtyped catalog: an object of
          // the type the list of values was opened for
          subtype: id == null ? query[subtypeParam] : null,
        );
      },
    );
  }

  /// When a card with an initial body has no catalog to open, whoever supplied
  /// the body is told [reason] (only once, since the key is consumed).
  void _refuseDraft(WidgetRef ref, String reason) {
    final key = draft;
    if (key == null) return;
    final forms = ref.read(preparedFormsProvider);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final session = forms.claim(key, PreparedFormKind.catalogItem);
      session
        ?..report(PreparedFormRefused(reason))
        ..close();
    });
  }

  /// Values of a new item from the address: `?counterparty=<id>` fills the
  /// field «counterparty» («Створити договір» in the counterparty card).
  Map<String, String> _prefillOf(CatalogTypeMeta meta) {
    return {
      for (final f in meta.fields)
        // `draft` is the key of an initial body, not a field
        if (f.name != 'draft')
          if (query[f.name] case final v? when v.isNotEmpty) f.name: v,
    };
  }
}

/// A catalog item card as a page: «←» (Esc), the title with « *» for unsaved
/// changes, «Друк», «Історія змін» and the buttons of the card's actions
/// ([ActionButtons] for the [actions] ids) above its body.
///
/// The body sits in the card's own [scope], not a plain `Focus`: a click on a
/// checkbox (and saving) moves focus from a text field to the nearest enclosing
/// scope, and with this scope it stays below the card's keys.
class CatalogItemPageFrame extends StatelessWidget {
  const CatalogItemPageFrame({
    super.key,
    required this.title,
    required this.dirty,
    required this.scope,
    required this.onClose,
    required this.actions,
    required this.child,
    this.deletionMark = false,
    this.print,
    this.onHistory,
  });

  final String title;
  final bool dirty;
  final bool deletionMark;
  final FocusScopeNode scope;
  final VoidCallback onClose;

  /// The «Друк» button for the type's print forms; `null` if there are none.
  final Widget? print;

  /// «Історія змін» of a saved item (Ctrl+H); `null` if there is none.
  final VoidCallback? onHistory;

  /// Ids of the actions whose buttons the header shows.
  final List<String> actions;
  final Widget child;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
    child: FocusScope(
      node: scope,
      // The page does not autofocus while the user is typing in a module's
      // panel (`PageKeyboard`).
      autofocus: PageKeyboard.isWithPages(context),
      child: PageFrame(
        title: title,
        dirty: dirty,
        subtitle: deletionMark ? 'Позначено на вилучення' : null,
        fieldsFirst: true,
        onBack: onClose,
        actions: [
          ?print,
          if (onHistory case final history?)
            ToolbarIconButton(
              key: const Key('catalog-history-button'),
              tooltip: AppCommands.withKey(
                context,
                'Історія змін',
                historyShortcut,
              ),
              onPressed: history,
              icon: DsIcons.history,
            ),
          ActionButtons(only: actions),
        ],
        child: child,
      ),
    ),
  );
}
