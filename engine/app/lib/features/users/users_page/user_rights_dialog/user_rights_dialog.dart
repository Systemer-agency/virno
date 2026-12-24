import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/search_text.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/list_builder/list_builder.dart';
import '../../../../core/ui/typed_ahead.dart';
import '../../access_api.dart';

/// `access.effective.get {user}` for one user, re-read whenever the roles
/// change.
final userRightsProvider = FutureProvider.autoDispose
    .family<EffectiveAccess, String>((ref, user) {
      reloadAccess(ref);
      return ref.watch(accessApiProvider).effective(user: user);
    });

/// «Права користувача»: what the user may do in the database and why. Every
/// permission is listed with the server's reason («через роль «Казначей» →
/// «Банк і каса: робота»», «тягне «Проведення: …»»), with the user's roles
/// above. A search narrows the table (a letter typed in the table goes into the
/// search too, and Ctrl+F moves the keyboard there from anywhere in the
/// dialog); the columns sort on a header click (and from the keyboard, as in
/// every table). Esc and «Закрити» close.
class UserRightsDialog extends ConsumerStatefulWidget {
  const UserRightsDialog({
    super.key,
    required this.userId,
    required this.userName,
  });

  final String userId;
  final String userName;

  @override
  ConsumerState<UserRightsDialog> createState() => _UserRightsDialogState();
}

class _UserRightsDialogState extends ConsumerState<UserRightsDialog> {
  final _search = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'user-rights-search');
  final _table = FocusNode(debugLabel: 'user-rights');

  @override
  void dispose() {
    _search.dispose();
    _searchFocus.dispose();
    _table.dispose();
    super.dispose();
  }

  /// As in a list, a letter typed in the table continues in the search: it and
  /// the letters typed right after it are appended to the query.
  KeyEventResult _onTableKey(KeyEvent event, int selected) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    final ch = event.character;
    if (ch == null ||
        ch.trim().isEmpty ||
        keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    TypedIntoField.begin(_searchFocus, typed: ch, atEnd: true);
    _searchFocus.requestFocus();
    return KeyEventResult.handled;
  }

  String get _query => _search.text.trim();

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(userRightsProvider(widget.userId));
    final access = value.value;
    final q = _query;
    final rows = value.whenData(
      (a) => [
        for (final p in a.permissions)
          if (q.isEmpty ||
              searchContains(p.label, q) ||
              searchContains(p.reason, q))
            p,
      ],
    );
    return AppDialog(
      key: const Key('user-rights-dialog'),
      semanticsId: 'user-rights',
      title: 'Права користувача «${widget.userName}»',
      size: DialogSize.large,
      dismiss: DialogDismiss.close,
      // Gives the keyboard to the search rather than to «Закрити» (Esc closes).
      dismissAutofocus: false,
      child: DsFindScope(
        search: _searchFocus,
        controller: _search,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (access != null) ..._summary(context, access),
            if (value.error case final error?)
              ErrorPanel(error: error, compact: true)
            else
              Expanded(
                child: ListBuilder<EffectivePermission>(
                  id: 'admin.userRights',
                  inset: false,
                  value: rows,
                  rowKey: (p) => p.code,
                  focusNode: _table,
                  onKey: _onTableKey,
                  emptyText: q.isEmpty
                      ? 'Жодного права: у користувача немає ролей'
                      : 'Не знайдено прав «${_search.text.trim()}»',
                  filters: SizedBox(
                    width: 320,
                    child: DsSearchField(
                      key: const Key('user-rights-search'),
                      controller: _search,
                      focusNode: _searchFocus,
                      autofocus: true,
                      hint: 'Пошук: «банк», «Казначей»…',
                      list: _table,
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  columns: [
                    GridColumn(
                      id: 'permission',
                      label: 'Право',
                      flex: 3,
                      sortKey: 'permission',
                      value: (p) => p.label,
                    ),
                    GridColumn(
                      id: 'reason',
                      label: 'Чому',
                      flex: 4,
                      sortKey: 'reason',
                      value: (p) => p.reason,
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }

  List<Widget> _summary(BuildContext context, EffectiveAccess access) => [
    Text(
      key: const Key('user-rights-roles'),
      access.roles.isEmpty
          ? 'Ролей немає: у цій базі користувач бачить лише базовий доступ '
                'і текст «Вам ще не надано прав у цій базі»'
          : 'Ролі: ${access.roles.map((r) => r.label).join(', ')} · '
                'прав: ${access.count}',
      style: DsText.body(context),
    ),
    const SizedBox(height: DsSpace.sm),
    if (access.all) ...[
      const NoticeBanner(
        key: Key('user-rights-all'),
        tone: StatusTone.info,
        dense: true,
        text:
            'Роль дає всі права програми, зокрема ті, що з\'являться в нових '
            'версіях.',
      ),
      const SizedBox(height: DsSpace.sm),
    ],
  ];
}
