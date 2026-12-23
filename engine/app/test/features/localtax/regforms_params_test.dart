import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/features/regforms/regforms_api.dart';
import 'package:oblik/features/regforms/regforms_models.dart';

void main() {
  test('a form of a local tax publishes its parameters and the request '
      'sends the filled ones', () {
    // The J0602008 entry of regforms.form.list[] (mod-localtax): the community
    // and the kind of payment are asked for before the package is built.
    final form = RegForm.fromJson(const {
      'code': 'J0602008',
      'title': 'Податкова декларація з плати за землю',
      'module': 'localtax',
      'periodKinds': ['YEAR'],
      'states': ['ORIGINAL', 'NEW', 'CLARIFYING'],
      'params': [
        {
          'name': 'community',
          'label': 'Територіальна громада',
          'kind': 'REF',
          'refType': 'localtax.territorial_community',
          'required': true,
        },
        {
          'name': 'kind',
          'label': 'Вид плати',
          'kind': 'ENUM',
          'required': true,
          'enumValues': [
            {'value': 'LAND_TAX', 'label': 'Земельний податок'},
            {'value': 'LAND_RENT', 'label': 'Орендна плата'},
          ],
        },
        {'name': 'from', 'label': 'Починаючи з', 'kind': 'DATE'},
      ],
    });
    expect(form.params.map((p) => p.name), ['community', 'kind', 'from']);
    expect(form.params.first.kind, FieldKind.ref);
    expect(form.params.first.required, isTrue);
    final req = RegRequest(
      org: 'org-1',
      form: form.code,
      period: const RegPeriod.year(2026),
      params: const {'community': 'c-1', 'kind': 'LAND_TAX', 'from': ''},
    );
    expect(req.toJson()['params'], {'community': 'c-1', 'kind': 'LAND_TAX'});
    // A form without parameters sends none.
    final plain = RegRequest(
      org: 'org-1',
      form: 'J0200126',
      period: const RegPeriod.month(2026, 3),
    );
    expect(plain.toJson().containsKey('params'), isFalse);
  });
}
