import '../../../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/json.dart';
import '../../../../core/models/models.dart';
import '../../../../core/providers.dart';
import '../../../../core/rpc/rpc_exception.dart';
import '../../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../../core/ui/actions/action_host/action_host.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/form_builder/form_builder.dart';
import '../../../../core/validation/form_validation.dart';
import '../../../../core/validation/validation_errors.dart';
import '../../../../shell/routes.dart';

/// `doc.repost` result: `{reposted, errors:[{id, message}]}`.
class RepostResult {
  const RepostResult({required this.reposted, this.errors = const []});

  factory RepostResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RepostResult(
      reposted: r.intOr('reposted', 0),
      errors: [
        for (final e in r.mapList('errors'))
          (
            id: JsonReader(e).stringOr('id', ''),
            message: JsonReader(e).stringOr('message', ''),
          ),
      ],
    );
  }

  final int reposted;
  final List<({String id, String message})> errors;
}

/// «Перепровести документи за період»: reposts every posted document of the
/// organization dated within the range (after a change in the accounting policy
/// or in legal norms) and lists the documents that failed, with links to them.
///
/// [numbers] maps document ids to readable titles for the error list (the
/// documents the caller already shows).
Future<void> showRepostDialog(
  BuildContext context, {
  required String org,
  required String from,
  required String to,
  Map<String, String> numbers = const {},
}) => showAppDialog<void>(
  context,
  builder: (_) => _RepostDialog(org: org, from: from, to: to, numbers: numbers),
);

class _RepostDialog extends ConsumerStatefulWidget {
  const _RepostDialog({
    required this.org,
    required this.from,
    required this.to,
    required this.numbers,
  });

  final String org;
  final String from;
  final String to;
  final Map<String, String> numbers;

  @override
  ConsumerState<_RepostDialog> createState() => _RepostDialogState();
}

class _RepostDialogState extends ConsumerState<_RepostDialog> {
  static const _fields = [
    FieldMeta(name: 'from', label: 'З', kind: FieldKind.date, required: true),
    FieldMeta(name: 'to', label: 'По', kind: FieldKind.date, required: true),
  ];

  late final _model = FormModel(
    fields: _fields,
    initial: {'from': widget.from, 'to': widget.to},
  );

  /// An error of `doc.repost` that is not a field's: the banner.
  Object? _banner;
  RepostResult? _result;

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  /// «Перепровести»: the range is checked first; the messages of the
  /// fields go under them, any other error into the banner.
  Future<String?> _run() async {
    final from = '${_model.values['from'] ?? ''}';
    final to = '${_model.values['to'] ?? ''}';
    setState(() => _banner = null);
    if (from.compareTo(to) > 0) {
      _model.errors = ValidationErrors.of(
        clientValidationError(const [
          FieldMessage(
            field: 'from',
            message: 'Початок періоду пізніший за кінець',
          ),
        ]),
      );
      return null;
    }
    try {
      final json = asJsonMap(
        await ref.read(rpcProvider).call('doc.repost', {
          'org': widget.org,
          'from': from,
          'to': to,
        }),
        'doc.repost',
      );
      if (mounted) setState(() => _result = RepostResult.fromJson(json));
    } on Object catch (e) {
      final errors = ValidationErrors.of(e);
      if (!mounted) return null;
      if (errors.isEmpty) {
        setState(() => _banner = e);
      } else {
        _model.errors = errors;
      }
    }
    return null;
  }

  void _open(String id) {
    Navigator.of(context).pop();
    unawaited(context.push(AppRoutes.document(id)));
  }

  @override
  Widget build(BuildContext context) {
    final result = _result;
    return ActionHost(
      actions: [
        AppAction(
          id: 'repost',
          label: result == null ? 'Перепровести' : 'Перепровести ще раз',
          shortcut: AppCommands.submit,
          primary: true,
          run: _run,
        ),
      ],
      child: TabOrder.fieldsFirst(
        Builder(
          builder: (context) {
            final busy = ActionHost.of(context).busy;
            return AppDialog(
              key: const Key('repost-dialog'),
              title: 'Перепровести документи за період',
              dismiss: result == null
                  ? DialogDismiss.cancel
                  : DialogDismiss.close,
              dismissAutofocus: false,
              // «Перепровести» of the host: its Ctrl+Enter is the host's key.
              primary: const DialogPrimary.hostActions(
                buttons: ActionButtons(),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Text(
                    'Проведені документи організації за період буде проведено '
                    'наново за чинною обліковою політикою та параметрами. '
                    'Документи закритого періоду не змінюються.',
                  ),
                  const SizedBox(height: DsSpace.lg),
                  ListenableBuilder(
                    listenable: _model,
                    builder: (context, _) => FormBuilder(
                      fields: _fields,
                      values: _model.values,
                      errors: _model.errors,
                      periods: true,
                      readOnly: busy,
                      // The keys of the dialog (Ctrl+Enter) need the focus
                      // inside its ActionHost.
                      autofocus: 'from',
                      onChanged: _model.set,
                    ),
                  ),
                  const SizedBox(height: DsSpace.lg),
                  BusyBar(busy: busy),
                  if (_banner case final e?) ...[
                    const SizedBox(height: DsSpace.lg),
                    ErrorBanner(
                      error: e,
                      onClose: () => setState(() => _banner = null),
                    ),
                  ],
                  if (result != null) ...[
                    const SizedBox(height: DsSpace.lg),
                    Text(
                      'Перепроведено документів: ${result.reposted}'
                      '${result.errors.isEmpty ? '' : ', з помилками: ${result.errors.length}'}',
                      key: const Key('repost-summary'),
                      style: DsText.strong(context),
                    ),
                    // The body of the dialog scrolls because the error list has
                    // no fixed height.
                    for (final e in result.errors)
                      ListTile(
                        key: Key('repost-error-${e.id}'),
                        dense: true,
                        leading: Icon(
                          Icons.error_outline,
                          color: Theme.of(context).colorScheme.error,
                        ),
                        title: Text(widget.numbers[e.id] ?? 'Документ'),
                        subtitle: Text(e.message),
                        trailing: const Icon(Icons.open_in_new, size: 18),
                        onTap: e.id.isEmpty ? null : () => _open(e.id),
                      ),
                  ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

/// Title of a journal row for the error list (`РН-000012 від 15.03.2026`).
String repostTitle(DocListItem d) =>
    '${d.typeLabel} ${d.number} від ${Fmt.date(d.date)}';
