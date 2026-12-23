// `DigitCode`: which fields take digits only, and how many.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/digit_code.dart';
import 'package:oblik/core/models/meta.dart';

FieldMeta _string({
  FieldSemantic? semantic,
  FieldCheck? check,
  String? pattern,
  int? maxLength,
}) => FieldMeta(
  name: 'f',
  label: 'Поле',
  kind: FieldKind.string,
  semantic: semantic,
  check: check,
  constraints: FieldConstraints(pattern: pattern, maxLength: maxLength),
);

void main() {
  test('the patterns of the server: digits only and the most of them', () {
    expect(DigitCode.patternDigits(r'^\d{8}$'), (max: 8));
    expect(DigitCode.patternDigits(r'^(\d{8}|\d{10})$'), (max: 10));
    expect(DigitCode.patternDigits(r'^(\d{10}|\d{12})$'), (max: 12));
    expect(DigitCode.patternDigits(r'^\d{9,10}$'), (max: 10));
    expect(DigitCode.patternDigits(r'^[0-9]{3}$'), (max: 3));
    expect(DigitCode.patternDigits(r'^\d+$'), (max: null));
    // something else than digits
    expect(DigitCode.patternDigits(r'^UA\d{17}$'), isNull);
    expect(DigitCode.patternDigits(r'^(\d{4,10}|\d+([.-]\d+){0,5})$'), isNull);
    expect(DigitCode.patternDigits(r'^\d{2}:\d{2}$'), isNull);
  });

  test('the fields of digits: by semantic, check, pattern', () {
    expect(DigitCode.of(_string(semantic: FieldSemantic.edrpou))?.maxLength, 8);
    expect(DigitCode.of(_string(check: FieldCheck.rnokpp))?.maxLength, 10);
    // «ЄДРПОУ / РНОКПП» of a counterparty: a nonresident's foreign number
    expect(
      DigitCode.of(_string(semantic: FieldSemantic.edrpouOrRnokpp)),
      isNull,
    );
    // … of the organization: digits by its pattern
    expect(
      DigitCode.of(
        _string(
          semantic: FieldSemantic.edrpouOrRnokpp,
          pattern: r'^(\d{8}|\d{10})$',
          maxLength: 10,
        ),
      )?.maxLength,
      10,
    );
    expect(DigitCode.of(_string(semantic: FieldSemantic.ipn))?.maxLength, 12);
    expect(DigitCode.of(_string(pattern: r'^\d{5}$'))?.maxLength, 5);
    expect(
      DigitCode.of(_string(pattern: r'^\d+$', maxLength: 6))?.maxLength,
      6,
    );
    expect(DigitCode.of(_string()), isNull);
    expect(DigitCode.of(_string(semantic: FieldSemantic.code)), isNull);
    expect(DigitCode.of(_string(pattern: r'^UA\d{17}$')), isNull);
    // A number field has its own filter.
    expect(
      DigitCode.of(
        const FieldMeta(
          name: 'n',
          label: 'Кількість',
          kind: FieldKind.int_,
          semantic: FieldSemantic.code,
        ),
      ),
      isNull,
    );
  });

  test('one more character: a digit within the length', () {
    const code = DigitCode(4);
    expect(code.accepts('12', '3'), isTrue);
    expect(code.accepts('12', 'a'), isFalse);
    expect(code.accepts('1234', '5'), isFalse);
    expect(code.accepts('1234', '5', selected: 1), isTrue);
  });
}
