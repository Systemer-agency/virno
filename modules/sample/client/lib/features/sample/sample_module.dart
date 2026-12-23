// The client module of the sample over-ledger module. Its menu section,
// catalogs, documents and reports come from the server's metadata
// (`meta.sections` of modules/sample/backend) and are drawn by the program's
// generic screens: the module has no separate page and adds nothing to the
// slots. It is named here so that the client's composition matches the
// server's; a build without the module (`lib/main.dart` of engine/app/) has no
// trace of it.
import 'package:oblik/core/modules/client_module.dart';

/// The module code, as the server names it (`system.info.modules`).
const sampleModuleCode = 'sample';

/// The client part of the module `sample`.
const sampleModule = ClientModule(
  sampleModuleCode,
  label: 'План витрат за об\'єктами (приклад)',
);
