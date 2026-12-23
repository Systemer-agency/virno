import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/local_backend/local_backend.dart';
import '../../core/theme/app_theme.dart';
import '../../core/ui/ds/ds.dart';

/// Fills the window of a desktop build whose local server did not start
/// (`core/local_backend`): the reason, the last lines of `ledgerd` output and
/// «Спробувати знову».
class LocalBackendError extends StatefulWidget {
  const LocalBackendError({
    super.key,
    required this.failure,
    required this.onRetry,
    this.title = 'Сервер обліку не запустився',
  });

  final LocalBackendFailed failure;

  /// The card title: what did not start.
  final String title;

  /// Starts the server again; completes when the attempt is over.
  final Future<void> Function() onRetry;

  @override
  State<LocalBackendError> createState() => _LocalBackendErrorState();
}

class _LocalBackendErrorState extends State<LocalBackendError> {
  bool _busy = false;

  Future<void> _retry() async {
    setState(() => _busy = true);
    try {
      await widget.onRetry();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'chekchek',
      debugShowCheckedModeBanner: false,
      theme: AppTheme.of(),
      home: Builder(
        builder: (context) {
          return Scaffold(
            body: Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 640),
                child: Padding(
                  padding: DsPage.body,
                  child: TitledCard(
                    title: widget.title,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          widget.failure.reason,
                          key: const Key('local-backend-reason'),
                        ),
                        if (widget.failure.output.isNotEmpty) ...[
                          const SizedBox(height: 12),
                          SelectableText(
                            widget.failure.output.join('\n'),
                            semanticsLabel: widget.failure.output.join('\n'),
                            key: const Key('local-backend-output'),
                            style: DsText.mono(context),
                          ),
                        ],
                        const SizedBox(height: 16),
                        BusyButton(
                          key: const Key('local-backend-retry'),
                          busy: _busy,
                          autofocus: true,
                          onPressed: () => unawaited(_retry()),
                          icon: Icons.refresh,
                          label: const Text('Спробувати знову'),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}
