// The client's entry point: the start (`runOblik`, `bootstrap.dart`) with the
// client modules of `lib/modules.dart`. The entry point of another edition
// passes its own list.
import 'bootstrap.dart';
import 'modules.dart';

Future<void> main() => runOblik(modules: clientModules);
