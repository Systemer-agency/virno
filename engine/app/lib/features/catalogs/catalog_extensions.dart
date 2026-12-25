import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/session.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/validation/validation_errors.dart';
import '../../shell/routes.dart';
import 'catalog_item_page/counterparty_contracts_panel.dart';
import 'catalog_item_page/party_documents_panel.dart';
import '../../core/ui/column_policy.dart';

/// What an extension of a catalog card sees of the card
/// ([CatalogExtension]).
class CatalogFormContext {
  const CatalogFormContext({
    required this.context,
    required this.ref,
    required this.meta,
    required this.item,
    required this.org,
    required this.dirty,
    required this.onError,
    this.preparedKey,
  });

  final BuildContext context;
  final WidgetRef ref;
  final CatalogTypeMeta meta;

  /// The key of the initial body the card was opened with
  /// (`TargetOpener.openCatalogItem`; also on the page of the item saved from
  /// it); `null` for an ordinary card. An extension may use it to mark such a
  /// card.
  final String? preparedKey;

  /// The card was opened with an initial body ([preparedKey]).
  bool get prepared => preparedKey != null;

  /// The item as the card currently holds it.
  final CatalogItem item;

  /// The item's organization (its own for an `orgScoped` catalog).
  final String? org;

  /// The card has unsaved changes.
  final bool dirty;

  /// Shows an error from the extension's own command in the card's banner, with
  /// messages under its fields; `null` clears what an earlier call showed.
  final void Function(Object? error, [ValidationErrors fields]) onError;
}

/// What one module adds to the generic item card of a catalog type, so that the
/// card does not compare type codes. A module contributes it to the
/// `catalogCard` slot (`catalog_slots.dart`) from its `<x>_contributions.dart`
/// with `catalogCard.on(type, …)`; the core's own are [coreCatalogExtensions].
///
/// The side panel and the wrapping of the fields belong to the card **page**
/// only: a card opened from a field (`showAppCard`) is just the item's form and
/// its buttons. The side panel is shown for a saved element (not a group): it
/// lists what refers to the item and opens those as pages.
///
/// The panel on the right is either the [side] of one extension or the tabs.
/// The [side] is the whole panel and then shows the item's own movements (for a
/// fixed asset: «Стан на дату», «Графік амортизації», «Проводки»). The tabs are
/// the [tabs] of every extension, followed by the card's own «Проводки» for an
/// item that is analytics (`objectEntriesShown`).
class CatalogExtension {
  const CatalogExtension({
    this.side,
    this.tabs,
    this.actions,
    this.wrap,
    this.afterSave,
    this.sideMin,
  });

  /// The minimum height of the [side] panel under the fields when it needs less
  /// than a panel with tabs and controls (`DsForm.panelInSight`), such as a
  /// panel with a title and a few rows (`DsForm.statusPanelInSight`); `null`
  /// means the same as for a panel with tabs and controls.
  final double? sideMin;

  /// The card's right panel; `null` if there is none for this item. A type has
  /// only one: two extensions with a side panel for the same type, or a side
  /// panel plus tabs, are an error ([CatalogExtensions.merge]).
  final Widget? Function(CatalogFormContext ctx)? side;

  /// Tabs of the right panel («Договори», «Документи»), placed before the
  /// card's «Проводки».
  final List<CatalogSideTab> Function(CatalogFormContext ctx)? tabs;

  /// More buttons of the card, before «Записати».
  final List<AppAction> Function(CatalogFormContext ctx)? actions;

  /// Wraps the fields of an element (not a group).
  final Widget Function(CatalogFormContext ctx, Widget fields)? wrap;

  /// After a successful save.
  final void Function(CatalogFormContext ctx)? afterSave;
}

/// A tab of a catalog card's right panel ([CatalogExtension.tabs]).
class CatalogSideTab {
  const CatalogSideTab(this.label, this.child, {this.key});

  final String label;
  final Widget child;

  /// The key of the tab (`counterparty-tab-contracts`).
  final Key? key;
}

/// What the core and every module add to the card of one catalog type, merged
/// ([CatalogExtensions.merge]) in order: the core's extensions first, then the
/// modules' in the order of `lib/modules.dart` (`catalogExtensionsOf`,
/// `catalog_slots.dart`).
final class CatalogExtensions {
  /// The extensions in [all], in their order. Two of them with a side panel are
  /// an error in the build ([StateError]): the card has one place on the right,
  /// and which one won would depend on module order.
  CatalogExtensions.merge(Iterable<CatalogExtension> all)
    : _all = List.unmodifiable(all) {
    if (_all.where((e) => e.side != null).length > 1) {
      throw StateError(
        'Two additions to catalogCard give a side panel for one catalog type',
      );
    }
    if (_all.any((e) => e.side != null) && _all.any((e) => e.tabs != null)) {
      throw StateError(
        'An addition to catalogCard gives a side panel and another one tabs '
        'of it for one catalog type',
      );
    }
  }

  final List<CatalogExtension> _all;

  /// Nothing added.
  bool get isEmpty => _all.isEmpty;

  /// The side panel for this item from the only extension that has one.
  Widget? side(CatalogFormContext ctx) {
    for (final e in _all) {
      if (e.side case final s?) return s(ctx);
    }
    return null;
  }

  /// Whether an extension provides the whole right panel ([side]) rather than
  /// tabs.
  bool get hasSide => _all.any((e) => e.side != null);

  /// [CatalogExtension.sideMin] of the addition with the side panel.
  double? get sideMin => _all.where((e) => e.side != null).firstOrNull?.sideMin;

  /// The right panel tabs of every extension, one after another.
  List<CatalogSideTab> tabs(CatalogFormContext ctx) => [
    for (final e in _all) ...?e.tabs?.call(ctx),
  ];

  /// The buttons of every extension, one after another.
  List<AppAction> actions(CatalogFormContext ctx) => [
    for (final e in _all) ...?e.actions?.call(ctx),
  ];

  /// [fields] wrapped by every extension, the first one innermost.
  Widget wrap(CatalogFormContext ctx, Widget fields) {
    var out = fields;
    for (final e in _all) {
      if (e.wrap case final w?) out = w(ctx, out);
    }
    return out;
  }

  /// Runs every extension, in order, after a successful save.
  void afterSave(CatalogFormContext ctx) {
    for (final e in _all) {
      e.afterSave?.call(ctx);
    }
  }
}

/// The catalog of currencies.
const currencyCatalog = 'currency';

/// The catalog of fixed assets (of the core; `assets` and `localtax` add
/// to its card).
const fixedAssetCatalog = 'fixed_asset';

/// What the core adds to the cards of its own catalogs, by catalog type
/// code; the modules add theirs through `catalogCard`.
final coreCatalogExtensions = <String, CatalogExtension>{
  // The card of an organization is read by the shell (its name, its kind):
  // a save refreshes the list of organizations.
  organizationCatalog: CatalogExtension(
    afterSave: (ctx) => ctx.ref.invalidate(organizationsProvider),
  ),
  // The counterparty's «Договори» and «Документи», like the navigation panel of
  // its card in BAS (every document it is a party to, with its role).
  counterpartyCatalog: CatalogExtension(
    tabs: (ctx) => [
      CatalogSideTab(
        'Договори',
        key: const Key('counterparty-tab-contracts'),
        CounterpartyContractsPanel(
          key: ValueKey('contracts:${ctx.item.id}'),
          counterparty: ctx.item.id!,
        ),
      ),
      CatalogSideTab(
        'Документи',
        key: const Key('counterparty-tab-documents'),
        PartyDocumentsPanel(
          key: ValueKey('documents:${ctx.item.id}'),
          party: ctx.item.id!,
          dealFallback: true,
        ),
      ),
    ],
  ),
  // An accountant coming from BAS looks for rates in the currency card; they
  // are a separate screen («Курси валют»), opened on the card's currency
  // (otherwise «Євро» would show the rates of the first currency, and a typed
  // euro rate would go to the dollar).
  currencyCatalog: CatalogExtension(
    actions: (ctx) => [
      AppAction(
        id: 'currency.rates',
        label: 'Курси валют',
        icon: DsIcons.exchange,
        hint: 'Курси НБУ за датами',
        enabled:
            ctx.item.code.isNotEmpty &&
            ctx.item.code != ColumnPolicy.nationalCurrency,
        disabledReason: ctx.item.code == ColumnPolicy.nationalCurrency
            ? 'Курс гривні завжди дорівнює 1'
            : 'Вкажіть літерний код валюти',
        run: () async {
          // Opens over the card, so «←» on «Курси валют» returns to it.
          unawaited(
            ctx.context.push<Object?>(AppRoutes.exchangeRatesOf(ctx.item.code)),
          );
          return null;
        },
      ),
    ],
  ),
};
