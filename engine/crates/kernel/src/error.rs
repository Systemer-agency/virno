use thiserror::Error;

use crate::Currency;

/// Errors produced while parsing or computing kernel values. Messages are user-facing (Ukrainian).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KernelError {
    #[error("Некоректне число «{input}» для типу {kind}")]
    InvalidNumber { kind: &'static str, input: String },
    #[error("Некоректний ідентифікатор «{input}»")]
    InvalidId { input: String },
    #[error("Некоректна дата «{input}», очікується формат РРРР-ММ-ДД")]
    InvalidDate { input: String },
    #[error("Некоректний період «{input}», очікується формат РРРР-ММ")]
    InvalidPeriod { input: String },
    #[error("Неможливо розподілити суму: сума ваг дорівнює нулю")]
    ZeroWeights,
    /// [`crate::Amount::allocate_table`]: the parts and the rows of a table add up differently.
    #[error("Неможливо розподілити: сума частин {parts} не дорівнює сумі рядків {rows}")]
    TableTotals { parts: String, rows: String },
    #[error("Переповнення числа типу {kind}")]
    Overflow { kind: &'static str },
    #[error("Значення «{input}» для типу {kind} перевищує допустиму межу ±{limit}")]
    OutOfRange {
        kind: &'static str,
        input: String,
        limit: String,
    },
    #[error("Дата «{input}» поза допустимим діапазоном: рік має бути від {min} до {max}")]
    DateOutOfRange { input: String, min: i32, max: i32 },
    /// Two amounts in different currencies met in one operation (`action`: «додати», «відняти»,
    /// «порівняти», «поділити»); see [`crate::CurAmount`].
    #[error("Не можна {action} суми в {left} і {right}")]
    CurrencyMismatch {
        action: &'static str,
        left: Currency,
        right: Currency,
    },
    /// A rate of one currency applied to an amount in another; see [`crate::FxRate::convert`].
    #[error("Курс {rate} не застосовується до суми в {amount}")]
    RateCurrency { rate: Currency, amount: Currency },
}
