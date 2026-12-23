//! The rows of the costing requests of a document (`led_core_costing_requests`): a table of the
//! books, written only by the writer of the books ([`super::LedgerWriter`]).

use chrono::NaiveDate;
use kernel::Id;
use rusqlite::params;

use crate::ctx::{DirtyEntry, WriteCtx};
use crate::error::{Error, Result};
use crate::{CostingRequest, Recorder};

impl WriteCtx<'_> {
    /// Stores a costing request and marks its stock key dirty.
    pub(in crate::platform::ledger) fn insert_costing_request(
        &mut self,
        recorder: &Recorder,
        req: &CostingRequest,
    ) -> Result<i64> {
        if !req.qty.is_positive() {
            return Err(Error::validation(
                "Кількість для списання має бути більшою за нуль",
            ));
        }
        let moment = req.moment.unwrap_or(recorder.moment);
        // `engine.period_lock_movements` (Закон № 996-XIV ст. 9 ч. 5, 7)
        self.guard_locked_period(
            &recorder.org,
            moment.date,
            Some(crate::typed::AnyDocRef(recorder.id)),
            crate::platform::integrity::LockedRow::CostingRequest,
        )?;
        // The debit of the request decomposed as a side of an entry: its slots, its cost object and
        // its set are stored with it, the calculator writes them.
        let chart = self.chart()?;
        let mut probe = crate::GlEntry::between(
            crate::typed::Account::stored(req.dr_account.as_str()),
            crate::typed::Account::NONE,
            kernel::Amount::ZERO,
        );
        probe.dr_sub = req.dr_sub.clone();
        probe.dr_carrier = req.dr_carrier;
        probe.dr_dims = req.dr_dims;
        probe.hints = req.hints.clone();
        probe.hints.cr = Default::default();
        probe.hints.cr_block = None;
        let resolved = self
            .resolve_entry(
                recorder,
                &crate::platform::ledger::source::MovementSource::PRIMARY,
                &probe,
                &chart,
            )?
            .into_owned();
        // The document whose goods a customer return gives back is an indexed column (`return_of`),
        // not a key of the attributes JSON.
        let (stored_attrs, return_of) =
            crate::platform::document::split_return_of(req.attrs.as_ref());
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO led_core_costing_requests(recorder_id, line_no, register, org_id, date, seq, warehouse, item, qty,
               dr_account, dr_sub1, dr_sub2, dr_sub3, cr_account, content, attrs, return_of, dr_carrier, dr_dims)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                recorder.id,
                req.line_no,
                req.register,
                recorder.org,
                moment.date,
                moment.seq,
                req.location.encode(),
                req.item,
                req.qty,
                req.dr_account,
                resolved.dr_sub[0],
                resolved.dr_sub[1],
                resolved.dr_sub[2],
                req.cr_account,
                req.content,
                stored_attrs,
                return_of,
                resolved.dr_carrier,
                resolved.dr_dims,
            ],
        )
        })?;
        // The movements of the register to be valued change from the date of the request, so a
        // verdict that read the requests is judged again.
        self.note_books(
            &recorder.org,
            super::InputClass::Movements(req.register.clone()),
            moment.date.into(),
        )?;
        self.mark_dirty(DirtyEntry {
            register: req.register.clone(),
            org: recorder.org,
            dims: req.location.key_dims(&req.item),
            moment,
            part: "primary".to_string(),
            by_engine: false,
            for_calculator: None,
            recorder: Some(recorder.id),
        });
        Ok(store::last_insert_id(self.conn()))
    }

    /// Deletes the costing requests of a document and marks their keys dirty.
    pub(in crate::platform::ledger) fn delete_costing_requests(
        &mut self,
        recorder_id: &Id,
    ) -> Result<usize> {
        let existing = self.recorder_costing_requests(recorder_id)?;
        // `engine.period_lock_movements`: the dates of the requests about to go
        let dates: Vec<(Id, NaiveDate)> = existing.iter().map(|r| (r.org, r.moment.date)).collect();
        self.guard_locked_rows(
            &dates,
            Some(crate::typed::AnyDocRef(*recorder_id)),
            crate::platform::integrity::LockedRow::CostingRequest,
        )?;
        let n = crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM led_core_costing_requests WHERE recorder_id = ?1",
                [recorder_id],
            )
        })?;
        for r in existing {
            self.note_books(
                &r.org,
                super::InputClass::Movements(r.request.register.clone()),
                r.moment.date.into(),
            )?;
            self.mark_dirty(DirtyEntry {
                register: r.request.register.clone(),
                org: r.org,
                dims: r.request.location.key_dims(&r.request.item),
                moment: r.moment,
                part: "primary".to_string(),
                by_engine: true,
                for_calculator: None,
                recorder: Some(*recorder_id),
            });
        }
        Ok(n)
    }
}
