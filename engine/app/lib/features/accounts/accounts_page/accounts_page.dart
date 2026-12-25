import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../../core/ui/actions/app_commands.dart';

/// Depth of an account in the chart (sub-accounts are indented).
int accountDepth(AccountMeta a, Map<String, AccountMeta> all) {
  var depth = 0;
  var parent = a.parentCode;
  while (parent != null && depth < 5) {
    depth++;
    parent = all[parent]?.parentCode;
  }
  return depth;
}

String accountKindLabel(String kind) => switch (kind) {
  'A' => 'активний',
  'P' => 'пасивний',
  _ => 'активно-пасивний',
};

/// «План рахунків» (Довідники, read only): the chart of accounts of the
/// database (the chart of наказ Мінфіну № 291 plus the user's own sub-accounts)
/// with subconto kinds. Enter or a double click builds «Картка рахунку» for the
/// working period; Esc in the card returns here.
class AccountsPage extends ConsumerStatefulWidget {
  const AccountsPage({super.key});

  @override
  ConsumerState<AccountsPage> createState() => _AccountsPageState();
}

class _AccountsPageState extends ConsumerState<AccountsPage> {
  final _search = TextEditingController();
  final _tableFocus = FocusNode(debugLabel: 'accounts');

  @override
  void dispose() {
    _search.dispose();
    _tableFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final accounts = ref.watch(accountsProvider);
    final kinds = ref.watch(subcontoKindsProvider).value ?? const {};
    return PageFrame(
      title: 'План рахунків',
      subtitle:
          'Наказ Мінфіну від 30.11.1999 № 291 і власні субрахунки · '
          '${AppCommands.byInput(context, keys: 'Enter або подвійне клацання — картка рахунку', touch: 'торкніться рядка, щоб відкрити картку рахунку')}'
          ' за робочий період',
      actions: [
        SizedBox(
          width: 260,
          child: DsSearchField(
            key: const Key('accounts-search'),
            controller: _search,
            onChanged: (_) => setState(() {}),
            hint: 'Код або назва',
            list: _tableFocus,
          ),
        ),
      ],
      child: accounts.when(
        // A reload keeps the plan on the screen.
        skipLoadingOnReload: true,
        loading: () => const LoadingIndicator(),
        error: (e, _) => ErrorPanel(
          error: e,
          onRetry: () => ref.invalidate(accountsProvider),
        ),
        data: (all) {
          final q = searchFold(_search.text.trim());
          final rows = [
            for (final a in all.values)
              if (q.isEmpty ||
                  a.code.startsWith(q) ||
                  searchFold(a.name).contains(q))
                a,
          ]..sort((a, b) => a.code.compareTo(b.code));
          return GridSheet(
            child: DenseTable<AccountMeta>(
              semanticsId: 'accounts',
              key: const Key('accounts-table'),
              focusNode: _tableFocus,
              autofocus: true,
              rows: rows,
              emptyText: 'Рахунків не знайдено',
              onActivate: (_, a) => unawaited(
                context.push(
                  AppRoutes.report(
                    'account_card',
                    params: {'account': a.code},
                    run: true,
                  ),
                ),
              ),
              columns: [
                GridColumn(
                  id: 'code',
                  role: ColumnRole.code,
                  label: 'Рахунок',
                  value: (a) => '${'   ' * accountDepth(a, all)}${a.code}',
                  // Sorted by the code itself, not by the indented text.
                  sortValue: (a) => a.code,
                ),
                GridColumn(
                  id: 'name',
                  label: 'Назва',
                  value: (a) => a.name,
                  flex: 5,
                ),
                GridColumn(
                  id: 'kind',
                  role: ColumnRole.code,
                  label: 'Вид',
                  value: (a) => a.offBalance
                      ? 'позабалансовий'
                      : accountKindLabel(a.kind),
                ),
                GridColumn(
                  id: 'isLeaf',
                  label: 'Облік',
                  value: (a) => [
                    if (a.quantitative) 'кількісний',
                    if (a.currency) 'валютний',
                    if (!a.isLeaf) 'має субрахунки',
                  ].join(', '),
                  flex: 2,
                ),
                GridColumn(
                  id: 'subconto',
                  label: 'Аналітика',
                  value: (a) =>
                      a.subconto.map((k) => kinds[k]?.label ?? k).join(', '),
                  flex: 3,
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}
