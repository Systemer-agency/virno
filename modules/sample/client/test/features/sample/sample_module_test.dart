// The client module `sample` names the server module and brings nothing but its
// name: the menu, catalogs, documents and reports of the module come from the
// server's metadata.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik_sample/features/sample/sample_module.dart';

void main() {
  test('the module is the server module «sample» with no page of its own', () {
    expect(sampleModule.code, 'sample');
    expect(sampleModuleCode, sampleModule.code);
    expect(sampleModule.label, 'План витрат за об\'єктами (приклад)');
    expect(sampleModule.routes, isEmpty);
    expect(sampleModule.contributes, isEmpty);
  });
}
