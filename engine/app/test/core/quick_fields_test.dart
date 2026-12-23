// `isQuickField`: what the quick card of a new item shows is the set of fields
// the server declares (`CatalogTypeMeta.quick`), not a guess.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/models/quick_fields.dart';

FieldMeta _f(
  String name, {
  bool required = false,
  bool summary = false,
  bool computed = false,
  bool service = false,
}) => FieldMeta(
  name: name,
  label: name,
  kind: FieldKind.string,
  required: required,
  summary: summary,
  computed: computed,
  service: service,
);

void main() {
  const quick = ['code', 'name', 'kind', 'middleName'];

  test('the declared composition and the prefilled fields', () {
    bool shown(FieldMeta f) =>
        isQuickField(f, quick: quick, prefilled: const {'org'});
    expect(shown(_f('code')), isTrue);
    expect(shown(_f('name')), isTrue);
    expect(shown(_f('kind')), isTrue);
    // The patronymic the server names, not required
    expect(shown(_f('middleName')), isTrue);
    expect(shown(_f('org')), isTrue);
    // The client does not guess: a required or summary field that the server
    // did not declare is not shown.
    expect(shown(_f('edrpou', summary: true)), isFalse);
    expect(shown(_f('address', required: true)), isFalse);
  });

  test('never a computed or a service field', () {
    expect(
      isQuickField(_f('total', computed: true), quick: const ['total']),
      isFalse,
    );
    expect(
      isQuickField(_f('hash', service: true), quick: const ['hash']),
      isFalse,
    );
    expect(
      isQuickField(
        _f('fullName', computed: true),
        quick: const ['fullName'],
        prefilled: const {'fullName'},
      ),
      isFalse,
    );
  });
}
