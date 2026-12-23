import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/ui/async_view/async_view.dart';
import '../../../core/format/formatters.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../diff_view.dart';
import '../history_models.dart';

/// One tab of [VersionCompareDialog]: its label and how to get the diff.
class CompareTab {
  const CompareTab({required this.label, required this.load, this.key});

  final String label;
  final Future<DiffResult> Function() load;
  final Key? key;
}

/// «Порівняти…»: one or more diffs in tabs, the size a share of the window. Esc
/// closes; Ctrl+PgUp / Ctrl+PgDn switch the tabs.
class VersionCompareDialog extends StatelessWidget {
  const VersionCompareDialog({
    super.key,
    required this.title,
    required this.tabs,
  });

  final String title;
  final List<CompareTab> tabs;

  @override
  Widget build(BuildContext context) {
    final body = tabs.length == 1
        ? _DiffLoader(load: tabs.single.load)
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              AppTabBar(
                tabs: [for (final t in tabs) AppTab(t.label, key: t.key)],
              ),
              Expanded(
                child: AppTabView(
                  children: [for (final t in tabs) _DiffLoader(load: t.load)],
                ),
              ),
            ],
          );
    return AppTabController(
      length: tabs.length,
      child: AppDialog(
        key: const Key('version-compare'),
        title: title,
        size: DialogSize.large,
        dismiss: DialogDismiss.close,
        dismissKey: const Key('version-compare-close'),
        closeButton: true,
        scrollable: false,
        child: body,
      ),
    );
  }
}

/// Loads a diff once and shows it with [DiffView].
class _DiffLoader extends ConsumerStatefulWidget {
  const _DiffLoader({required this.load});

  final Future<DiffResult> Function() load;

  @override
  ConsumerState<_DiffLoader> createState() => _DiffLoaderState();
}

class _DiffLoaderState extends ConsumerState<_DiffLoader> {
  late Future<DiffResult> _future = widget.load();

  @override
  Widget build(BuildContext context) => FutureBuilder<DiffResult>(
    future: _future,
    builder: (context, snap) {
      if (snap.hasError) {
        return ErrorPanel(
          error: snap.error!,
          onRetry: () => setState(() => _future = widget.load()),
        );
      }
      final diff = snap.data;
      if (diff == null) return const LoadingIndicator();
      return Padding(
        padding: const EdgeInsets.only(top: DsSpace.md),
        child: DiffView(diff: diff),
      );
    },
  );
}

/// Confirms «Відновити цю версію…»: `true` to restore.
Future<bool> confirmRestoreVersion(
  BuildContext context, {
  required HistoryVersion version,
  required int nextVersion,
  required bool reposts,
}) {
  final when = version.changedAt.isEmpty
      ? ''
      : ' від ${Fmt.date(version.changedAt)}';
  return showConfirmDialog(
    context,
    key: const Key('restore-version-dialog'),
    title: 'Відновити версію?',
    message:
        'Відновити вміст версії ${version.version}$when '
        '(${version.userName})? Буде створено нову версію $nextVersion'
        '${reposts ? ', документ буде перепроведено' : ''}. Попередні '
        'версії лишаться в історії.',
    confirmLabel: 'Відновити',
    confirmKey: const Key('restore-version-confirm'),
  );
}
