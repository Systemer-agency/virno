import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// The single adapter for validation errors: `lib/` reads the field messages of
/// a failed call (`error.data.messages` of error 1001) only through
/// `ValidationErrors` (`lib/core/validation/validation_errors.dart`). Parsing
/// `RpcException.messages` anywhere else would mean cutting `header.` here and
/// `data.` there, and missing the pointer in the LIVR 3 details.
List<String> validationAdapterViolations(String path, String source) {
  if (path.endsWith('lib/core/validation/validation_errors.dart') ||
      path.endsWith('lib/core/rpc/rpc_exception.dart')) {
    return const [];
  }
  return [
    // Matches `e.messages` and `_error?.messages`, but not
    // `ValidationErrors.of(e).messages`.
    if (RegExp(r'[\w\]]\??\.messages\b').hasMatch(source))
      '$path: reads RpcException.messages itself',
    if (RegExp(r'\.messagesFor\(').hasMatch(source))
      '$path: reads RpcException.messagesFor itself',
    if (RegExp(r'''\[['"]messages['"]\]''').hasMatch(source))
      '$path: reads error.data.messages itself',
  ];
}

void main() {
  test('lib/ reads validation messages only through ValidationErrors', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...validationAdapterViolations(path, source),
    ];
    expect(violations, isEmpty);
  });

  test('the scanner finds a parse of its own and lets the adapter through', () {
    List<String> scan(String source) =>
        validationAdapterViolations('lib/features/x/x_dialog.dart', source);
    expect(scan('for (final m in e.messages) {}'), hasLength(1));
    expect(scan('final m = _error?.messages ?? const [];'), hasLength(1));
    expect(scan("final f = e.messagesFor('password');"), hasLength(1));
    expect(scan("final raw = data['messages'];"), hasLength(1));
    expect(scan('ValidationErrors.of(error).messages'), isEmpty);
    expect(scan('_errors = ValidationErrors.of(e).byKey();'), isEmpty);
    expect(scan("clientValidationError([FieldMessage(field: 'a')])"), isEmpty);
    for (final own in const [
      'lib/core/validation/validation_errors.dart',
      'lib/core/rpc/rpc_exception.dart',
    ]) {
      expect(
        validationAdapterViolations(own, "d['messages']; e.messages;"),
        isEmpty,
      );
    }
  });
}
