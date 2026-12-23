/// Binary decimal arithmetic and raw minor units, only for `lib/core/format/`
/// and its tests, where they serve to write the server's numbers (a share as
/// percent, a typed fraction).
/// `test/architecture/no_client_accounting_test.dart` rejects any other import
/// of this file: if the screen needs an amount the server does not provide, ask
/// the server for it.
library;

export 'src/decimal.dart' show DecimalArithmetic, DecimalUnits;
