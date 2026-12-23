// Checks what a company name typed at the first start tells about the company
// (`companyOfName`), and that it is passed to only one wizard.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/setup/setup_start.dart';

void main() {
  test('a known form gives the full name and the kind', () {
    expect(companyOfName(' ТОВ «Сонях» '), (
      shortName: 'ТОВ «Сонях»',
      fullName: 'Товариство з обмеженою відповідальністю «Сонях»',
      legalForm: 'llc',
    ));
    expect(companyOfName('фоп Коваль Олена Іванівна').legalForm, 'fop');
    expect(companyOfName('ПрАТ «Завод»').legalForm, 'jsc');
    expect(companyOfName('ПП "Лан"').legalForm, 'pe');
  });

  test('a name without a known form stays as it is', () {
    for (final name in ['Сонях', 'ТОВстий кіт', 'ФОП', 'Громадська спілка']) {
      expect(companyOfName(name), (
        shortName: name,
        fullName: name,
        legalForm: null,
      ), reason: name);
    }
  });

  test('the name is taken once', () {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    final start = container.read(setupStartProvider.notifier);
    expect(start.take(), isNull);
    start.offer('ТОВ «Сонях»');
    expect(start.take(), 'ТОВ «Сонях»');
    expect(start.take(), isNull);
  });
}
