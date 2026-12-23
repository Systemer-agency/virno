/// Exact decimals for money and quantities, for the whole client: values,
/// comparisons and writing. The binary `+ - *` and the raw minor units are not
/// here but in `decimal_arithmetic.dart`, only for `lib/core/format/`
/// (`no-client-accounting`): a sum, a difference or a product of amounts is the
/// server's answer, so outside formatting such code does not compile.
library;

export 'src/decimal.dart' hide DecimalArithmetic, DecimalUnits;
