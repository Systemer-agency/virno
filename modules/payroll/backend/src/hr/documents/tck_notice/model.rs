//! «Повідомлення до ТЦК» as a structure: the header [`TckNoticeHeader`] with the way of the
//! submission [`TckMethod`] and the rows of the employees [`TckNoticeRow`] with their event
//! [`TckEvent`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::links::Source;
use engine::prelude::*;
use engine::typed::{AnyDoc, DocFields, DocTables, FieldEnum, Link, Ref, TypedRow};

use super::TckNotice;
use crate::hr::model::catalogs::person::DataChangeKind;
use crate::hr::model::catalogs::tck::Tck;
use crate::hr::model::choice::worked_in_month;
use engine::people::person::Person;

engine::typed_document!(TckNotice => header = TckNoticeHeader, tables = TckNoticeTables);

/// The way the notice is submitted: the values of [`super::METHODS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TckMethod {
    #[value(code = "DIIA", label = "Через Дію")]
    Diia,
    #[value(code = "CABINET", label = "Через кабінет посадової особи")]
    Cabinet,
    #[value(code = "IN_PERSON", label = "Особисто")]
    InPerson,
    #[value(code = "MAIL", label = "Поштою")]
    Mail,
}

/// The event a notice is about (абз. 5, 14 п. 34 Порядку № 1487): the values of
/// [`super::EVENTS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TckEvent {
    #[value(code = "HIRE", label = "Прийняття")]
    Hire,
    #[value(code = "DISMISSAL", label = "Звільнення")]
    Dismissal,
    #[value(code = "TRANSFER", label = "Переведення на іншу посаду")]
    Transfer,
    /// A change of the name, the passport or an address on the person card (абз. 14 п. 34).
    #[value(code = "DATA_CHANGE", label = "Зміна облікових даних")]
    DataChange,
}

/// How the deadline of a notice is counted (п. 34 Порядку № 1487).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TckTerm {
    /// Days from the order (абз. 5: the hire and the dismissal; `hr.tck_notice_days`).
    Days,
    /// «Щомісяця до 5 числа» of the next month (абз. 14: the changes of the registration data;
    /// `hr.tck_monthly_notice_day_before`).
    Monthly,
}

impl TckEvent {
    /// The only place that defines how the deadline of an event is counted: the deadline, its
    /// wording, the event of a card change and the label «після безпечного дня» all read it. There
    /// is no wildcard arm, so a new event does not compile until it is classified.
    pub fn term(self) -> TckTerm {
        match self {
            TckEvent::Hire | TckEvent::Dismissal => TckTerm::Days,
            TckEvent::Transfer | TckEvent::DataChange => TckTerm::Monthly,
        }
    }
}

/// The header of «Повідомлення до ТЦК».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TckNoticeHeader {
    #[field(label = "ТЦК та СП")]
    pub tck: Ref<Tck>,
    #[field(label = "Надіслано", hint = "Порожньо — підготовлено, ще не надіслано")]
    pub sent_on: Option<NaiveDate>,
    #[field(label = "Спосіб подання")]
    pub method: Option<TckMethod>,
    #[field(label = "Номер або квитанція подання")]
    pub registry_ref: Option<String>,
}

/// A row of «Працівники»: a hire, dismissal or transfer order of a person on registration, or a
/// change of their registration data.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TckNoticeRow {
    /// The employee of the order, one of the people the notice is about.
    #[field(label = "Працівник", party(role = EMPLOYEE), choice(worked_in_month()))]
    pub employee: Ref<Employee>,
    #[field(label = "Подія")]
    pub event: TckEvent,
    /// The hire, dismissal or transfer order the row reports. The link is «дані з» it, so the
    /// notice shows up among the order's related documents. Filled by «Заповнити». A row holds one
    /// of [`TckNoticeRow::order`] and the change [`TckNoticeRow::change_kind`]
    /// ([`TckNoticeRow::source_of`]).
    #[field(
        label = "Наказ",
        read_only,
        hint = "Заповнює команда {cmd:hr.tckNotice.fill}: наказ про прийняття, звільнення або переведення"
    )]
    pub order: Option<Link<Source, AnyDoc>>,
    /// The change of registration data on the person card that the row reports. It is not a
    /// document but a row of the table «Зміни облікових даних» on the card, identified by the
    /// person, the date of the change and its kind ([`super::NoticeSource::Change`]). Filled by
    /// «Заповнити». Stored as three typed fields, not a text key with the identifier of the person.
    #[field(
        label = "Особа зміни облікових даних",
        read_only,
        hidden,
        hint = "Заповнює команда {cmd:hr.tckNotice.fill}: фізична особа, у картці якої змінено облікові дані"
    )]
    pub change_person: Option<Ref<Person>>,
    #[field(
        label = "Зміна облікових даних",
        read_only,
        hint = "Заповнює команда {cmd:hr.tckNotice.fill}: зміна з таблиці «Зміни облікових даних» картки фізичної особи"
    )]
    pub change_kind: Option<DataChangeKind>,
    #[field(label = "Дата зміни", read_only)]
    pub change_from: Option<NaiveDate>,
    #[field(label = "Облікові дані", ctor = text, read_only)]
    pub snapshot: Option<String>,
}

impl TckNoticeRow {
    /// The order or change a stored row refers to: `None` if the row is blank, an error on the
    /// field if the key is malformed.
    pub fn source_of(r: &Row) -> Result<Option<super::NoticeSource>> {
        if let Some(o) = r.read(Self::F.order)? {
            return Ok(Some(super::NoticeSource::Order(o.id())));
        }
        let f = Self::F;
        match (
            r.read(f.change_person)?,
            r.read(f.change_from)?,
            r.read(f.change_kind)?,
        ) {
            (Some(person), Some(from), Some(kind)) => Ok(Some(super::NoticeSource::Change {
                person: person.id(),
                from,
                kind,
            })),
            (None, None, None) => Ok(None),
            _ => Err(Error::field(
                f.change_kind.name(),
                format!(
                    "не розпізнано зміну облікових даних: заповніть рядок командою «{}»",
                    super::FILL_LABEL
                ),
            )),
        }
    }

    /// The JSON key of the source field of a stored row whose source can be read
    /// ([`TckNoticeRow::source_of`]): `order` if it is filled, else `changeKind`.
    pub fn source_field(r: &Row) -> &'static str {
        if r.blank_at(Self::F.order) {
            Self::F.change_kind.name()
        } else {
            Self::F.order.name()
        }
    }

    /// Writes the source into its field.
    pub fn write_source(r: &mut Row, source: &super::NoticeSource) {
        match source {
            super::NoticeSource::Order(id) => r.write(Self::F.order, Link::new(*id)),
            super::NoticeSource::Change { person, from, kind } => {
                r.write(Self::F.change_person, Ref::<Person>::new(*person));
                r.write(Self::F.change_from, *from);
                r.write(Self::F.change_kind, *kind);
            }
        }
    }
}

/// The table parts of «Повідомлення до ТЦК».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TckNoticeTables {
    #[table(label = "Працівники")]
    pub rows: Vec<TckNoticeRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_enums_their_codes() {
        assert_eq!(
            TckNoticeHeader::key_list(),
            ["tck", "sentOn", "method", "registryRef"]
        );
        assert_eq!(
            TckNoticeRow::key_list(),
            [
                "employee",
                "event",
                "order",
                "changePerson",
                "changeKind",
                "changeFrom",
                "snapshot"
            ]
        );
        assert_eq!(TckMethod::options(), super::super::METHODS.to_vec());
        assert_eq!(TckEvent::options(), super::super::EVENTS.to_vec());
    }
}
