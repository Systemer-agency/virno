//! The act «Акт приймання-передачі цінностей на відповідальне зберігання»: the mandatory details of
//! ст. 9 ч. 2 Закону № 996-XIV (the title, number and date, the custodian and the owner, the
//! content of the operation in units and in money, the amount in words, the persons responsible and
//! their signatures), the return act and the draft marker.

use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, document_source, render_document};

use super::support::{operation, post, receipt, world};

#[test]
fn the_act_carries_the_requisites_of_article_9() {
    let mut w = world();
    let id = receipt(&mut w);
    let number = w.t.doc(id).number;
    let src = document_source(&w.t, id, None);
    assert_eq!(
        src.file_name,
        format!(
            "Акт приймання-передачі цінностей на відповідальне зберігання {number} від 05.03.2026.pdf"
        )
    );
    let form = render_document(&w.t, id, Some("template.custody_act"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Акт приймання-передачі цінностей на відповідальне зберігання",
            &format!("№ {number}"),
            "5 березня 2026 р.",
            "ТОВ «Елеватор Тест»",
            "Зберігач",
            "Поклажодавець",
            "ТОВ «Агрохолдинг Поділля»",
            "43100000",
            "Склад № 2, м. Вінниця, вул. Складська, 2",
            "Пшениця 3 класу",
            "кг",
            "12 000",
            "8,50",
            "102 000,00",
            "Мішки поліпропіленові",
            "2 500,00",
            // 102 000,00 + 2 500,00
            "104 500,00",
            "Сто чотири тисячі п'ятсот гривень 00 копійок",
            "субрахунку 023",
            "Здав (поклажодавець)",
            "Прийняв (зберігач)",
            "Комірник",
            "Ірина КОВАЛЕНКО",
        ],
    );
    assert!(!form.text.contains("НЕ ПРОВЕДЕНО"));
    // The same document gives the same bytes.
    assert_eq!(form.pdf, render_document(&w.t, id, None).pdf);
}

#[test]
fn a_return_prints_the_act_of_return_with_the_roles_swapped() {
    let mut w = world();
    receipt(&mut w);
    let wheat = w.wheat;
    let id = post(&mut w, "2026-03-20", "RETURN", &[(wheat, "5000", "8.50")]);
    let form = render_document(&w.t, id, None);
    assert_text(
        &form.text,
        &[
            "Акт повернення цінностей з відповідального зберігання",
            "42 500,00",
            "Сорок дві тисячі п'ятсот гривень 00 копійок",
            "Повернув (зберігач)",
            "Отримав (поклажодавець)",
        ],
    );
}

#[test]
fn a_draft_is_marked_not_posted() {
    let mut w = world();
    let wheat = w.wheat;
    let doc = operation(&w, "2026-03-05", "RECEIPT", &[(wheat, "10", "8.50")]);
    let saved = w.t.save_doc(doc, false);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let src = document_source(&w.t, id, None);
    assert_eq!(src.data["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
}
