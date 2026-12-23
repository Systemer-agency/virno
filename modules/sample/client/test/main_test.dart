// The client with the sample module starts as the program does, with the module
// last in its list of modules; its menu section is the one the server returns
// in `meta.sections` (the shell is drawn through the harnesses of `oblik`,
// `oblik_test_support.dart`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/modules.dart';
import 'package:oblik_sample/features/sample/sample_module.dart';
import 'package:oblik_sample/main.dart';

import 'oblik_test_support.dart';

/// The section of the module as modules/sample/backend declares it: the
/// fake server adds it to the menu of the program.
const _section = <String, Object?>{
  'code': 'sample',
  'label': 'План витрат',
  'icon': 'admin_panel_settings',
  'accent': 'SERVICE',
  'order': 160,
  'visible': true,
  'groups': [
    {
      'code': 'reports',
      'label': 'Звіти',
      'items': [
        {
          'kind': 'REPORT',
          'code': 'sample.plan_vs_actual',
          'label': 'План і факт витрат',
          'order': 10,
          'module': 'sample',
        },
      ],
    },
  ],
};

/// [standardRpc] whose `meta.sections` includes the module's section.
FakeRpc _rpcWithTheModule() {
  final rpc = standardRpc();
  final sections = rpc.handlerOf('meta.sections')!;
  rpc.on('meta.sections', (p) async {
    final menu = asJsonList(await sections(p), 'sections');
    return [...menu, _section];
  });
  return rpc;
}

void main() {
  test('the modules are those of the program, then the sample module', () {
    expect(sampleEditionModules.take(clientModules.length), clientModules);
    expect(sampleEditionModules, hasLength(clientModules.length + 1));
    expect(sampleEditionModules.last, same(sampleModule));
  });

  testWidgets('the shell shows the section of the module the server gives', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpcWithTheModule(),
      modules: sampleEditionModules,
    );
    expect(app.shell.exists, isTrue);
    expect(app.shell.section('main'), isShown);
    expect(app.shell.section('sample'), isShown);
  });

  testWidgets('without the module on the server the shell has no section of '
      'it', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      modules: sampleEditionModules,
    );
    expect(app.shell.section('main'), isShown);
    expect(app.shell.section('sample').exists, isFalse);
  });
}
