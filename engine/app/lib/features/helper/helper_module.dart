import '../../core/modules/client_module.dart';
import 'helper_contributions.dart';

/// The helper of the program: the avatar that answers questions. Its server side
/// is an extension of the server, not a module, so here it is a part of the
/// core («Ядро»): every edition has it and no build switches it off. On a server
/// without a language model it finds pages of the help.
final helperModule = ClientModule(
  'engine',
  label: 'Ядро',
  contributes: helperContributions,
);
