import 'package:material_ui/material_ui.dart';

import '../../diagnostics/client_diagnostics.dart';
import '../../rpc/rpc_exception.dart';
import '../../validation/validation_errors.dart';
import '../ds/ds.dart';

/// A problem detected by the client itself (invalid input, a missing
/// precondition); [message] is shown to the user as is.
class UserError implements Exception {
  const UserError(this.message);

  final String message;

  @override
  String toString() => message;
}

/// Human-readable Ukrainian text for any error that reaches the UI: the only
/// way an error object becomes text for a user. The error's own text is shown
/// only if it is Ukrainian. Platform or library text («Bad state: …»,
/// «Unexpected character», «Error») never is: the user reads
/// [unexpectedErrorText] instead, and the error itself goes into the bug report
/// diagnostics ([errorDiagnosticsText]). Enforced by
/// `test/architecture/error_text_test.dart` and `error_view_test.dart`.
String describeError(Object error) {
  if (error is UserError) return _ukrainianOr(error.message);
  if (error is RpcException) {
    return _ukrainianOr(
      error.message,
      'Сервер повернув помилку без пояснення (код ${error.code})',
    );
  }
  if (error is FormatException) {
    return isUkrainianText(error.message)
        ? 'Некоректні дані від сервера: ${error.message}'
        : 'Некоректні дані від сервера';
  }
  // This client's errors (`PdfOpenFailure`, `HelpUnavailable`,
  // `AttachmentRefused`…) describe themselves in Ukrainian; a platform error
  // wraps even a Ukrainian text in its own words («Bad state: …»).
  final text = '$error';
  if (isUkrainianText(text) && !_platformPrefix.hasMatch(text)) return text;
  return unexpectedErrorText;
}

/// The platform's words before a message: «Bad state: », «Invalid argument(s):
/// », «Exception: », «RpcException(1004): ».
final _platformPrefix = RegExp(r'^[A-Za-z][\w ()]*:');

/// What the user reads for an error with no Ukrainian text: a fault of the
/// program, not of the data.
const unexpectedErrorText =
    'Неочікувана помилка програми. Подробиці потраплять у повідомлення про '
    'проблему';

/// Whether [text] is meant for a user: it has Ukrainian letters (a message from
/// the server or this client), not only the platform's Latin ones.
bool isUkrainianText(String text) => _cyrillic.hasMatch(text);

final _cyrillic = RegExp('[А-ЩЬЮЯЄІЇҐа-щьюяєіїґ]');

String _ukrainianOr(String text, [String fallback = unexpectedErrorText]) =>
    isUkrainianText(text) ? text : fallback;

/// The record of an error the user saw, for bug report diagnostics: the text
/// shown and, if it hides the error itself, the error too.
String errorDiagnosticsText(Object error) {
  final shown = [describeError(error), ...errorDetailsOf(error)].join('\n');
  final raw = '$error';
  return shown.contains(raw) ? shown : '$shown\n($raw)';
}

/// Keeps the error itself in the diagnostics when the text shown in a snack
/// bar (which records only that text) hides it.
void _recordHidden(Object error) {
  final raw = '$error';
  if (errorSnackText(error).contains(raw)) return;
  ClientDiagnostics.instance.recordError('hidden', raw);
}

/// The lines under [error]'s message: its field messages, each once, except one
/// that only repeats the message. A server error about one field carries the
/// same text as its message and its field message, so the banner would show it
/// twice, the second time as «• …».
List<String> errorDetailsOf(Object error) =>
    distinctDetails(describeError(error), ValidationErrors.of(error).messages);

/// Whether [error] is a rejection by the server (1007 `FORBIDDEN`): the user is
/// signed in but may not see or do this.
bool isNoAccessError(Object error) =>
    error is RpcException && error.isForbidden;

/// An inline error block with optional retry, used by pages and panels.
///
/// For a server rejection ([isNoAccessError]) it shows the «Немає доступу» page
/// (a document or report opened by a direct link) with the server's text (which
/// right is missing and which roles grant it), not the login screen and not «не
/// знайдено». «Повторити» stays, since the administrator may grant the right in
/// the meantime.
class ErrorPanel extends StatelessWidget {
  const ErrorPanel({
    super.key,
    required this.error,
    this.onRetry,
    this.compact = false,
  });

  final Object error;
  final VoidCallback? onRetry;
  final bool compact;

  /// The title «Немає доступу» of a refusal.
  static const noAccessKey = Key('no-access');

  @override
  Widget build(BuildContext context) {
    // The errors the user saw go into a bug report.
    ClientDiagnostics.instance.recordError(
      'banner',
      errorDiagnosticsText(error),
    );
    final scheme = Theme.of(context).colorScheme;
    final messages = errorDetailsOf(error);
    final noAccess = isNoAccessError(error);
    final body = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: compact
          ? CrossAxisAlignment.start
          : CrossAxisAlignment.center,
      children: [
        if (noAccess) ...[
          Row(
            key: noAccessKey,
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                Icons.lock_outline,
                color: scheme.toneColor(StatusTone.warning),
                size: DsSize.iconMd,
              ),
              const SizedBox(width: DsSpace.md),
              Text('Немає доступу', style: DsText.title(context)),
            ],
          ),
          const SizedBox(height: DsSpace.md),
          Padding(
            padding: EdgeInsets.only(
              left: compact ? DsSize.iconMd + DsSpace.md : 0,
            ),
            child: Text(
              describeError(error),
              textAlign: compact ? TextAlign.start : TextAlign.center,
            ),
          ),
        ] else
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                noticeIconOf(StatusTone.error),
                color: scheme.toneColor(StatusTone.error),
                size: DsSize.iconMd,
              ),
              const SizedBox(width: DsSpace.md),
              Flexible(
                child: Text(
                  describeError(error),
                  style: DsText.strong(context)
                      .copyWith(color: scheme.toneColor(StatusTone.error)),
                ),
              ),
            ],
          ),
        for (final m in messages)
          Padding(
            padding: const EdgeInsets.only(
              top: DsSpace.xs,
              left: DsSize.iconMd + DsSpace.md,
            ),
            child: Text('• $m', style: DsText.muted(context)),
          ),
        if (onRetry != null) ...[
          const SizedBox(height: DsSpace.lg),
          withSemanticsId(
            'action:retry',
            OutlinedButton.icon(
              onPressed: onRetry,
              icon: const Icon(Icons.refresh),
              label: const Text('Повторити'),
            ),
          ),
        ],
      ],
    );
    // If the space is shorter than the text (a phone page in landscape, under
    // the top bar and title), it scrolls instead of overflowing. With enough
    // room the scroll view takes the size of the text, so the panel is centred,
    // or at the top when compact; in an unbounded column it is as tall as its
    // text.
    if (compact) {
      return SingleChildScrollView(
        primary: false,
        child: Padding(padding: const EdgeInsets.all(DsSpace.md), child: body),
      );
    }
    return Center(
      child: SingleChildScrollView(
        primary: false,
        child: Padding(padding: const EdgeInsets.all(DsSpace.xxl), child: body),
      ),
    );
  }
}

/// Dismissible banner shown above a form after a failed action: a
/// [NoticeBanner] of [StatusTone.error] with the field messages of a
/// validation error under the text.
class ErrorBanner extends StatelessWidget {
  const ErrorBanner({
    super.key,
    required this.error,
    required this.onClose,
    this.strip = false,
  });

  final Object error;
  final VoidCallback onClose;

  /// [NoticeBanner.strip]: across a form, flush with its edges; otherwise
  /// a box inside a page or a dialog.
  final bool strip;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    tone: StatusTone.error,
    text: describeError(error),
    details: errorDetailsOf(error),
    diagnostics: errorDiagnosticsText(error),
    onClose: onClose,
    strip: strip,
  );
}

/// The text of an error snack bar: the message and the field messages.
String errorSnackText(Object error) {
  final details = errorDetailsOf(error).join('; ');
  return details.isEmpty
      ? describeError(error)
      : '${describeError(error)}: $details';
}

/// An error snack bar ([showSnack] of [StatusTone.error]).
void showErrorSnack(BuildContext context, Object error) {
  _recordHidden(error);
  showSnack(context, errorSnackText(error), tone: StatusTone.error);
}

/// An ordinary outcome in a snack bar ([showSnack] of [StatusTone.info]).
void showInfoSnack(BuildContext context, String message) =>
    showSnack(context, message);
