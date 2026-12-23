import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/modules/active_modules.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/list_builder/list_builder.dart';
import '../../../../core/ui_prefs.dart';
import '../../../../shell/routes.dart';
import '../../access_api.dart';
import '../../users_slots.dart';
import '../../../../core/models/server_enums.g.dart';

/// The «Ролі» tab of «Користувачі»: the database's roles, both the system roles
/// from the seed (read-only; a release updates them) and the database's own,
/// sorted by name as the server returns them; the «Код» column appears only
/// with «Показувати технічні коди». The role editor commands (Ins, F9, Enter /
/// F2, Del) come from the Enterprise roles module ([rolesEditor]); the open
/// program lists the roles with «Історія змін». The list updates on every
/// change of the roles (`access` in the feed).
class RolesView extends ConsumerStatefulWidget {
  const RolesView({super.key});

  @override
  ConsumerState<RolesView> createState() => _RolesViewState();
}

class _RolesViewState extends ConsumerState<RolesView> {
  bool _showDeleted = false;

  void _reload() => ref.invalidate(rolesListProvider(_showDeleted));

  List<AppAction> _actions(RoleSummary? r) {
    final editors = ref.read(activeModulesProvider).of(rolesEditor);
    return [
      for (final e in editors) ...e.actions(context, ref, r, reload: _reload),
      AppAction(
        id: 'history',
        label: 'Історія змін',
        enabled: r != null,
        run: () async {
          // Pushed over the list, so «←» in «Журнал змін» comes back here.
          unawaited(
            context.push<Object?>(
              AppRoutes.auditJournal(
                entity: AuditEntity.role.wire,
                entityId: r!.id,
              ),
            ),
          );
          return null;
        },
      ),
    ];
  }

  String _kindOf(RoleSummary r, Map<String, String> names) => r.system
      ? 'системна'
      : r.seed != null
      ? 'копія «${names[r.seed] ?? r.seed}»'
      : 'своя';

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(rolesListProvider(_showDeleted));
    // Service codes only in the developer view.
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    final names = {
      for (final r in value.value ?? const <RoleSummary>[]) r.code: r.name,
    };
    return ListBuilder<RoleSummary>(
      id: 'admin.roles',
      value: value,
      onRetry: _reload,
      rowKey: (r) => r.id,
      actions: _actions,
      emptyText: 'Ролей ще немає',
      filters: SizedBox(
        width: 280,
        child: DsCheckboxField(
          key: const Key('roles-show-deleted'),
          label: 'Показати позначені на вилучення',
          value: _showDeleted,
          onChanged: (v) => setState(() => _showDeleted = v),
        ),
      ),
      rowTextStyle: (context, r) =>
          r.deleted ? GridStyle.of(context).deletedRowText : null,
      columns: [
        GridColumn(
          id: 'name',
          label: 'Назва',
          flex: 3,
          sortKey: 'name',
          value: (r) => r.name,
        ),
        GridColumn(
          id: 'kind',
          label: 'Вид',
          sortKey: 'kind',
          value: (r) => _kindOf(r, names),
        ),
        GridColumn(
          role: ColumnRole.amount,
          id: 'users',
          label: 'Користувачів',
          sortKey: 'users',
          value: (r) => r.users == 0 ? '' : '${r.users}',
          sortValue: (r) => r.users,
        ),
        GridColumn(
          id: 'description',
          label: 'Опис',
          flex: 4,
          sortKey: 'description',
          value: (r) => r.description,
        ),
        if (showCodes)
          GridColumn(
            id: 'code',
            label: 'Код',
            sortKey: 'code',
            value: (r) => r.code,
          ),
      ],
    );
  }
}
