//! The notice catalog of the `regforms` module (the framework is `engine::notice`), registered by
//! `RegformsModule::register`. It holds the remarks that the package framework issues itself; the
//! remarks of a fill come from the catalog of the form's module.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// What fixes a form built before the end of its period.
const AFTER_THE_END: Fix = Fix::method(
    "regforms.export",
    "Вивантажуйте й подавайте форму після закінчення звітного періоду; до того — лише перегляд",
);

engine::notices! {
    /// The notices of the module `regforms`.
    pub enum RegformsNotice {
        /// A ДПС form (the format of наказ № 729) built before the end of its reporting period,
        /// with a deadline after that end: the figures are not complete yet.
        PeriodNotEnded = "regforms.period_not_ended" => NoticeSpec {
            label: "Звітний період декларації ще не закінчився",
            kind: NoticeKind::Warning,
            condition: "Форму до ДПС формують не пізніше останнього дня її звітного періоду, а \
                        строк її подання — після цього дня",
            norm: NoticeNorm::law("ПКУ", "п. 49.18, п. 50.1"),
            fix: AFTER_THE_END,
        },
        /// A Держстат form (its own format, `S…` forms) built before the end of its reporting
        /// period. The norms of the Tax Code do not apply to it: the respondent's duty comes from
        /// the law on official statistics, and the deadline is the one on the official form.
        StatPeriodNotEnded = "regforms.stat_period_not_ended" => NoticeSpec {
            label: "Звітний період статистичного звіту ще не закінчився",
            kind: NoticeKind::Warning,
            condition: "Звіт до Держстату формують не пізніше останнього дня його звітного \
                        періоду, а строк його подання — після цього дня",
            norm: NoticeNorm::law("Закон № 2524-IX «Про офіційну статистику»", "ст. 26"),
            fix: AFTER_THE_END,
        },
        /// The requested state of the file contradicts the journal of submissions (`numbering` of
        /// `service.rs`): a second «звітний» for a period already filed, a «звітний новий» or
        /// «уточнюючий» without a filed «звітний», or all 99 numbers of a period used. The preview
        /// builds the file; the export rejects it (1006) with the same message.
        StateConflictsJournal = "regforms.state_conflicts_journal" => NoticeSpec {
            label: "Стан документа суперечить журналу подань",
            kind: NoticeKind::Warning,
            condition: "За період уже подано чи вивантажено звітний документ форми, а обрано знову \
                        «звітний»; або обрано «звітний новий» чи «уточнюючий», а звітного ще не \
                        подано; або номери нових і уточнюючих документів періоду вичерпано",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::method(
                "regforms.submission.setStatus",
                "Оберіть стан «звітний новий» чи «уточнюючий»; якщо попередній документ ДПС не прийняла, позначте це в журналі подань",
            ),
        },
        /// A document-based form (a tax invoice, a hiring notice) that is already in the journal:
        /// the build is a preview of the same document with the same number, and the export refuses
        /// to file it twice.
        AlreadyExported = "regforms.already_exported" => NoticeSpec {
            label: "Документ уже вивантажено",
            kind: NoticeKind::Info,
            condition: "Форму, яку складають на документ, для цього документа вже вивантажено в \
                        тому самому стані, і її запис є в журналі подань",
            norm: NoticeNorm::Program {
                reason: "Повторне вивантаження записало б те саме подання двічі: файл уже є в \
                         журналі подань",
            },
            fix: Fix::Informational,
        },
        /// An annual form (or one cumulative from 1 January) for a year whose books started in the
        /// program after 1 January, whose rule decides [`engine::year_frame::PreStart::Warn`]: it
        /// shows only the months in the program. The warning uses the standard text of the program
        /// (`year_start::warning_text`) unless the fill of the form gives its own.
        MonthsBeforeStartMissing = "regforms.months_before_start_missing" => NoticeSpec {
            label: "Форма року без місяців до початку обліку",
            kind: NoticeKind::Info,
            condition: "Форму складають з початку року, облік у програмі почато після 1 січня \
                        цього року, а форма бере лише місяці, які є в програмі",
            norm: NoticeNorm::Program {
                reason: "Показників місяців до початку обліку програма не має: без них річна \
                         форма неповна, доповнити її треба даними попередньої облікової програми",
            },
            fix: Fix::Informational,
        },
        /// The card of a legal entity names the chief accountant but not their РНОКПП. `HKBUH` is
        /// optional in the XSD, so the form is built without it, although the chief accountant
        /// signs the return with the РНОКПП (`autofill.rs`).
        AccountantRnokppMissing = "regforms.accountant_rnokpp_missing" => NoticeSpec {
            label: "Не заповнено РНОКПП головного бухгалтера",
            kind: NoticeKind::Warning,
            condition: "У картці юридичної особи вказано головного бухгалтера, а його РНОКПП не \
                        заповнено, і форма має поле РНОКПП головного бухгалтера",
            norm: NoticeNorm::law(
                "Наказ Мінфіну від 28.01.2016 № 21",
                "форма декларації з ПДВ: підписи керівника й головного бухгалтера з РНОКПП",
            ),
            fix: Fix::field(
                "organization",
                "accountantRnokpp",
                "Заповніть РНОКПП головного бухгалтера в картці організації",
            ),
        },
        /// The official form was changed but its XSD is not published yet: the file is built with
        /// the version that the ДПС version directory still accepts.
        PendingEdition = "regforms.pending_edition" => NoticeSpec {
            label: "Новий бланк форми без опублікованої електронної форми",
            kind: NoticeKind::Info,
            condition: "Бланк форми змінено, і за цей період (для уточнюючого — на день подання) \
                        діє новий бланк, а електронної форми (XSD) нової редакції ДПС ще не \
                        опублікувала",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
    }
}
