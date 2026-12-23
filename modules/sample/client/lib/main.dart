// The entry point of the client with the sample module over the books: the
// client modules of the program plus `sample`. Built from engine/app/:
// `flutter build web -t ../../modules/sample/client/lib/main.dart`.
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/modules/compose.dart';
import 'package:oblik/modules.dart';

import 'features/sample/sample_module.dart';

Future<void> main() => runOblik(modules: sampleEditionModules);

/// The client modules of the build with the sample module, in order: those of
/// the program, then the module. `OBLIK_MODULES_OFF` narrows the list as it
/// does for the program (`composeClientModules` of the shell, the requirements
/// of the open edition, `modules.dart` of engine/app/), so a build may take
/// `sample` off with the same define.
final sampleEditionModules = composeClientModules(
  [...openClientModules, sampleModule],
  requires: serverModuleRequires,
  off: modulesOffDefine,
);
