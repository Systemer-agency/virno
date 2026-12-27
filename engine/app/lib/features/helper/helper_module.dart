import '../../core/modules/client_module.dart';
import 'helper_contributions.dart';

/// The helper of the program: the avatar that answers questions. It belongs to
/// the core, so every edition has it. On a server without a language model it
/// finds pages of the help.
final helperModule = ClientModule(
  'engine',
  label: 'Помічник',
  contributes: helperContributions,
);
