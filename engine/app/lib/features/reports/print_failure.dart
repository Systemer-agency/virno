import '../../core/ui/error_view/error_view.dart';

/// Printing could not be started; [message] is shown to the user (a
/// [UserError]: the snack bar of the failed action shows it as is).
class PrintFailure extends UserError {
  const PrintFailure(super.message);
}
