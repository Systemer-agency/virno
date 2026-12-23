import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

void main() {
  test('a notice of the server reads its message, code, cause and action', () {
    final r = JsonReader({
      'warnings': [
        {
          'field': 'goods[0].unit',
          'message': 'Рядок 1: немає одиниці виміру',
          'code': 'vat.unit_missing',
          'cause': 'У картці номенклатури одиниці немає',
          'fix': {
            'kind': 'ACTION',
            'target': 'FIELD',
            'object': 'vat.tax_invoice',
            'field': 'goods.unit',
            'how': 'Заповніть одиницю виміру',
          },
        },
        {'field': '', 'message': 'Інформаційне', 'code': 'vat.info'},
      ],
    });
    final ns = r.notices('warnings');
    expect(ns, hasLength(2));
    expect(ns[0].message, 'Рядок 1: немає одиниці виміру');
    expect(ns[0].field, 'goods[0].unit');
    expect(ns[0].code, 'vat.unit_missing');
    expect(ns[0].cause, 'У картці номенклатури одиниці немає');
    expect(ns[0].how, 'Заповніть одиницю виміру');
    expect(ns[1].how, isNull);
    expect(r.notices('absent'), isEmpty);
  });
}
