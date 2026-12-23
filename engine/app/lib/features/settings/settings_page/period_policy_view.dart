import '../../../core/ui/tab_order.dart';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../settings_api.dart';
import 'accounting_policy_card/accounting_policy_card.dart';

export 'accounting_policy_card/accounting_policy_card.dart'
    show AccountingPolicyCard, defaultPolicyValidFrom, policyOptionsProvider;

/// Period lock date and accounting policy of the active organization.
class PeriodPolicyView extends ConsumerWidget {
  const PeriodPolicyView({super.key, this.option});

  /// The policy option that gets focus ([AccountingPolicyCard.focusOption]).
  final String? option;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    return AsyncView(
      value: org,
      onRetry: () => ref.invalidate(organizationsProvider),
      data: (o) {
        final id = o?.id;
        if (id == null) {
          return const EmptyState(
            icon: Icons.domain_disabled_outlined,
            message: 'Немає організацій. Створіть організацію в довідниках.',
          );
        }
        return ListView(
          padding: DsPage.body,
          children: [
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                PeriodLockCard(key: ValueKey('lock:$id'), org: id),
                const SizedBox(height: 16),
                AccountingPolicyCard(
                  key: ValueKey('policy:$id'),
                  org: id,
                  focusOption: option,
                ),
              ],
            ),
          ],
        );
      },
    );
  }
}

/// The day after the ISO date [iso] (`2026-09-30` → `2026-10-01`).
String _dayAfter(String iso) {
  final d = DateTime.tryParse(iso);
  if (d == null) return iso;
  final next = DateTime.utc(d.year, d.month, d.day + 1);
  String two(int n) => n.toString().padLeft(2, '0');
  return '${next.year}-${two(next.month)}-${two(next.day)}';
}

/// «Дата заборони змін»: documents dated on or before it cannot be changed.
class PeriodLockCard extends ConsumerStatefulWidget {
  const PeriodLockCard({super.key, required this.org});

  final String org;

  @override
  ConsumerState<PeriodLockCard> createState() => _PeriodLockCardState();
}

class _PeriodLockCardState extends ConsumerState<PeriodLockCard> {
  String? _date;
  bool _edited = false;

  /// Makes [next] the lock date. Moving it back reopens documents, so that is
  /// confirmed first (clearing is confirmed by its action).
  Future<String?> _apply(String? current, String? next) async {
    if (next == current) return null;
    if (next != null && current != null && next.compareTo(current) < 0) {
      final ok = await showConfirmDialog(
        context,
        title: 'Перенести дату заборони назад?',
        // The lock date itself stays locked («до неї включно»), so documents
        // reopen from the next day.
        message:
            'Документи з ${Fmt.date(_dayAfter(next))} по ${Fmt.date(current)} '
            'знову можна буде змінювати; по ${Fmt.date(next)} включно зміни '
            'лишаться забороненими. Закриті місяці після змін '
            'потребуватимуть перезакриття.',
        confirmLabel: 'Підтвердити',
        destructive: true,
      );
      if (!ok || !mounted) return null;
    }
    final saved = await ref.read(settingsApiProvider).setLock(widget.org, next);
    if (!mounted) return null;
    ref.invalidate(periodLockProvider(widget.org));
    setState(() {
      _edited = false;
      _date = saved;
    });
    return saved == null
        ? 'Заборону змін знято'
        : 'Дата заборони змін: ${Fmt.date(saved)}';
  }

  /// Both write the date (`period.lock.set`): without the right they are
  /// disabled with the reason of the server.
  List<AppAction> _actions(String? current) {
    final write = methodPermit(ref, periodLockSetMethod);
    return [
      AppAction(
        id: 'setLock',
        label: 'Встановити',
        // Ctrl+S saves the typed date, as on every page that saves data.
        shortcut: AppCommands.save,
        primary: true,
        enabled:
            write.isAllowed && _edited && _date != null && _date != current,
        disabledReason: write.reason ?? 'Вкажіть нову дату заборони змін',
        run: () => _apply(current, _date),
      ),
      // Only opening a period is confirmed: it lifts a protection.
      AppAction(
        id: 'clearLock',
        label: 'Зняти заборону',
        destructive: true,
        enabled: write.isAllowed && current != null,
        disabledReason: write.reason ?? 'Заборони змін немає',
        confirm:
            'Документи всіх періодів знову можна буде змінювати. Закриті '
            'місяці після змін потребуватимуть перезакриття.',
        run: () => _apply(current, null),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(periodLockProvider(widget.org));
    final theme = Theme.of(context);
    return TitledCard(
      title: 'Дата заборони змін',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Документи з датою до неї включно не можна записати, провести '
            'чи скасувати їх проведення. Закриття місяця встановлює її автоматично.',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: DsSpace.lg),
          AsyncView<String?>(
            value: value,
            compact: true,
            onRetry: () => ref.invalidate(periodLockProvider(widget.org)),
            data: (current) {
              final shown = _edited ? _date : current;
              // This page writes typed data, so it asks before a typed date
              // that has not been set is lost.
              return UnsavedGuard(
                dirty: () => _edited && _date != current,
                save: () async {
                  await _apply(current, _date);
                  return !_edited;
                },
                discard: () => setState(() => _edited = false),
                title: 'Закрити налаштування?',
                message:
                    'Дату заборони змін змінено і не встановлено. Якщо '
                    'закрити без запису, зміну буде втрачено.',
                child: ActionHost(
                  actions: _actions(current),
                  child: TabOrder.fieldsFirst(
                    Wrap(
                      spacing: DsSpace.lg,
                      runSpacing: DsSpace.md,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        SizedBox(
                          width: 180,
                          child: FieldEditor(
                            key: ValueKey('lock-date:$current'),
                            meta: const FieldMeta(
                              name: 'lockDate',
                              label: 'Заборонити зміни по',
                              kind: FieldKind.date,
                            ),
                            value: shown,
                            onChanged: (v, _, {required commit}) =>
                                setState(() {
                                  _edited = true;
                                  _date = v?.toString();
                                }),
                          ),
                        ),
                        const ActionButtons(),
                        Text(
                          current == null
                              ? 'Зараз: заборони немає'
                              : 'Зараз: заборонено зміни по ${Fmt.date(current)}',
                          key: const Key('lock-current'),
                        ),
                      ],
                    ),
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}
