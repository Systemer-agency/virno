//! Database ids: a Latin slug of the name plus 4 hex digits.
//!
//! Transliteration follows the table in the Resolution of the Cabinet of Ministers of Ukraine of
//! 27.01.2010 No. 55 «Про впорядкування транслітерації українського алфавіту латиницею»: Є, Ї, Й,
//! Ю, Я are `Ye`, `Yi`, `Y`, `Yu`, `Ya` at the beginning of a word and `ie`, `i`, `i`, `iu`, `ia`
//! elsewhere; «зг» is `zgh` (to tell it from «ж»); the soft sign and the apostrophe are not
//! transliterated. The id contains only `[a-z0-9-]`, so it is a valid directory name on every OS.

/// Maximum length of the slug part of an id (before the `-xxxx` suffix).
pub const MAX_SLUG_LEN: usize = 48;

/// The Latin transliteration of `text` (lower case), by Resolution No. 55.
pub fn transliterate(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let lower = lower_char(c);
        // A letter starts a word when the previous character is not a letter (apostrophes
        // inside a word, as in «м'ясо», do not start a new word).
        let word_start = i == 0
            || !chars[i - 1].is_alphabetic() && !is_apostrophe(chars[i - 1])
            || (is_apostrophe(chars[i - 1]) && (i < 2 || !chars[i - 2].is_alphabetic()));
        let prev_lower = if i > 0 {
            Some(lower_char(chars[i - 1]))
        } else {
            None
        };
        let mapped: &str = match lower {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            // «зг» → zgh
            'г' if prev_lower == Some('з') => "gh",
            'г' => "h",
            'ґ' => "g",
            'д' => "d",
            'е' => "e",
            'є' if word_start => "ye",
            'є' => "ie",
            'ж' => "zh",
            'з' => "z",
            'и' => "y",
            'і' => "i",
            'ї' if word_start => "yi",
            'ї' => "i",
            'й' if word_start => "y",
            'й' => "i",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "kh",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ю' if word_start => "yu",
            'ю' => "iu",
            'я' if word_start => "ya",
            'я' => "ia",
            'ь' => "",
            c if is_apostrophe(c) => "",
            c => {
                out.push(c);
                continue;
            }
        };
        out.push_str(mapped);
    }
    out
}

fn lower_char(c: char) -> char {
    // saturate: a character without a lowercase form stays as it is
    c.to_lowercase().next().unwrap_or(c)
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | 'ʼ' | '’' | '`' | 'ʹ')
}

/// A name's slug: transliterated and lower-cased, with every run of other characters replaced by
/// one `-`, at most [`MAX_SLUG_LEN`] characters (cut at a `-`); `baza` if nothing is left.
pub fn slugify(name: &str) -> String {
    let latin = transliterate(name).to_lowercase();
    let mut slug = String::with_capacity(latin.len());
    for c in latin.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.len() > MAX_SLUG_LEN {
        // The slug is ASCII (letters, digits, `-`): a byte is a character.
        let cut = slug
            .bytes()
            .take(MAX_SLUG_LEN)
            .rposition(|b| b == b'-')
            // saturate: a slug of more than the maximal length without a dash in it is cut at the maximal length
            .unwrap_or(MAX_SLUG_LEN);
        slug.truncate(cut);
    }
    if slug.is_empty() {
        slug.push_str("baza");
    }
    slug
}

/// A new database id: the slug of `name` and four random hex digits.
pub fn new_base_id(name: &str) -> String {
    let hex = uuid::Uuid::now_v7().simple().to_string();
    // The last digits of a v7 UUID are random (the first ones are the timestamp).
    let random: String = hex
        .chars()
        .skip(hex.chars().count().saturating_sub(4))
        .collect();
    format!("{}-{random}", slugify(name))
}

/// Whether `id` has the shape of a database id (`[a-z0-9-]`, no leading or trailing `-`).
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SLUG_LEN + 5
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «Демо: ТОВ «Приклад Трейд» (торгівля)» → `demo-tov-pryklad-treid-torhivlia`.
    #[test]
    fn demo_name_gives_the_expected_slug() {
        assert_eq!(
            slugify("Демо: ТОВ «Приклад Трейд» (торгівля)"),
            "demo-tov-pryklad-treid-torhivlia"
        );
        let id = new_base_id("Демо: ТОВ «Приклад Трейд» (торгівля)");
        let (slug, hex) = id.rsplit_once('-').unwrap();
        assert_eq!(slug, "demo-tov-pryklad-treid-torhivlia");
        assert_eq!(hex.len(), 4);
        assert!(
            hex.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert!(is_valid_id(&id));
    }

    /// Examples of the transliteration table of Resolution No. 55.
    #[test]
    fn resolution_55_examples() {
        for (ua, latin) in [
            ("Алушта", "alushta"),
            ("Борщагівка", "borshchahivka"),
            ("Вінниця", "vinnytsia"),
            ("Гадяч", "hadiach"),
            ("Згорани", "zghorany"),
            ("Ґалаґан", "galagan"),
            ("Дон", "don"),
            ("Рівне", "rivne"),
            ("Єнакієве", "yenakiieve"),
            ("Наталія", "nataliia"),
            ("Житомир", "zhytomyr"),
            ("Закарпаття", "zakarpattia"),
            ("Медвин", "medvyn"),
            ("Іршава", "irshava"),
            ("Їжакевич", "yizhakevych"),
            ("Кадиївка", "kadyivka"),
            ("Йосипівка", "yosypivka"),
            ("Стрий", "stryi"),
            ("Олексій", "oleksii"),
            ("Харків", "kharkiv"),
            ("Біла Церква", "bila tserkva"),
            ("Чернівці", "chernivtsi"),
            ("Шостка", "shostka"),
            ("Гоща", "hoshcha"),
            ("Юрій", "yurii"),
            ("Корюківка", "koriukivka"),
            ("Яготин", "yahotyn"),
            ("Костянтин", "kostiantyn"),
            ("Знам'янка", "znamianka"),
            ("Феодосія", "feodosiia"),
            ("Русь", "rus"),
        ] {
            assert_eq!(transliterate(ua).to_lowercase(), latin, "{ua}");
        }
    }

    #[test]
    fn slugs_are_safe_directory_names() {
        assert_eq!(slugify("  Моя тестова ТОВ  "), "moia-testova-tov");
        assert_eq!(
            slugify("ФОП Тестова О. І. (група 3)"),
            "fop-testova-o-i-hrupa-3"
        );
        assert_eq!(slugify("«»!!!"), "baza");
        assert_eq!(slugify("Test Base 2026"), "test-base-2026");
        let long = slugify(&"Дуже довга назва бази ".repeat(10));
        assert!(long.len() <= MAX_SLUG_LEN, "{long}");
        assert!(!long.ends_with('-'));
        assert!(is_valid_id(&format!("{long}-0a1b")));
        for bad in ["", "-a", "a-", "A", "a/b", "a..b", "a b"] {
            assert!(!is_valid_id(bad), "{bad}");
        }
    }
}
