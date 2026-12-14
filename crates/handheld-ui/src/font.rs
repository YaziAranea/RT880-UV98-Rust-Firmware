// Original 5x7 glyphs. Each row uses bits 4..0, left to right.
// Lowercase labels are displayed in uppercase to keep a legible small font.
// One byte per cached character, including Cyrillic and extended symbols.
// Indices, not pointers, keep the menu cache small on the MCU.
// Keep the whole ASCII prefix before lowercase letters, including APRS
// symbol-table and station markers. Lowercase still shares the uppercase atlas.
const LATIN: usize = (b'a' - b' ') as usize;
const EXTRA: [char; 14] = [
    'Ё', 'Ä', 'Ö', 'Ü', 'ß', '↑', '↓', '←', '→', '·', '{', '|', '}', '~',
];
const COUNT: usize = LATIN + 32 + EXTRA.len();

#[derive(Clone, Copy)]
pub(super) struct Glyph(u8);

impl Glyph {
    pub(super) const SPACE: Self = Self(0);

    #[inline(never)]
    pub(super) fn new(ch: char) -> Self {
        let extra = (LATIN + 32) as u8;
        Self(match ch {
            ' '..='`' => ch as u8 - b' ',
            'a'..='z' => ch as u8 - b'a' + b'A' - b' ',
            'А'..='я' => LATIN as u8 + ((ch as u32 - 'А' as u32) % 32) as u8,
            'Ё' | 'ё' => extra,
            'Ä' | 'ä' => extra + 1,
            'Ö' | 'ö' => extra + 2,
            'Ü' | 'ü' => extra + 3,
            'ß' => extra + 4,
            '↑' => extra + 5,
            '↓' => extra + 6,
            '←' => extra + 7,
            '→' => extra + 8,
            '·' => extra + 9,
            '{'..='~' => extra + 10 + (ch as u8 - b'{'),
            '−' => b'-' - b' ',
            _ => b'?' - b' ',
        })
    }

    pub(super) fn row(self, y: usize) -> u8 {
        GLYPHS[self.0 as usize][y]
    }
}

static GLYPHS: [[u8; 7]; COUNT] = {
    let mut table = [[0; 7]; COUNT];
    let mut i = 0;
    while i < COUNT {
        let ch = if i < LATIN {
            char::from_u32(' ' as u32 + i as u32).unwrap()
        } else if i < LATIN + 32 {
            char::from_u32('А' as u32 + (i - LATIN) as u32).unwrap()
        } else {
            EXTRA[i - LATIN - 32]
        };
        table[i] = bitmap(ch);
        i += 1;
    }
    table
};

#[cfg(test)]
fn glyph(ch: char) -> [u8; 7] {
    core::array::from_fn(|y| Glyph::new(ch).row(y))
}

const fn bitmap(ch: char) -> [u8; 7] {
    match ch {
        'Ä' => [10, 0, 14, 17, 31, 17, 17],
        'Ö' => [10, 0, 14, 17, 17, 17, 14],
        'Ü' => [10, 0, 17, 17, 17, 17, 14],
        'ß' => [12, 18, 18, 28, 18, 18, 28],
        'A' | 'А' => [14, 17, 17, 31, 17, 17, 17],
        'B' | 'В' => [30, 17, 17, 30, 17, 17, 30],
        'C' | 'С' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' | 'Е' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' | 'Н' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' | 'К' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' | 'М' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 25, 21, 19, 19, 17],
        'O' | 'О' => [14, 17, 17, 17, 17, 17, 14],
        'P' | 'Р' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' | 'Т' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' | 'Х' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        'Б' => [31, 16, 16, 30, 17, 17, 30],
        'Г' => [31, 16, 16, 16, 16, 16, 16],
        'Д' => [6, 10, 10, 10, 10, 31, 17],
        'Ё' => [10, 0, 31, 16, 30, 16, 31],
        'Ж' => [21, 21, 14, 4, 14, 21, 21],
        'З' => [14, 17, 1, 6, 1, 17, 14],
        'И' => [17, 17, 19, 21, 25, 17, 17],
        'Й' => [10, 4, 17, 19, 21, 25, 17],
        'Л' => [7, 9, 9, 9, 9, 9, 17],
        'П' => [31, 17, 17, 17, 17, 17, 17],
        'У' => [17, 17, 17, 15, 1, 17, 14],
        'Ф' => [4, 14, 21, 21, 21, 14, 4],
        'Ц' => [18, 18, 18, 18, 18, 31, 1],
        'Ч' => [17, 17, 17, 15, 1, 1, 1],
        'Ш' => [21, 21, 21, 21, 21, 21, 31],
        'Щ' => [21, 21, 21, 21, 21, 31, 1],
        'Ъ' => [24, 8, 8, 14, 9, 9, 14],
        'Ы' => [17, 17, 17, 25, 21, 21, 25],
        'Ь' => [16, 16, 16, 30, 17, 17, 30],
        'Э' => [14, 17, 1, 7, 1, 17, 14],
        'Ю' => [18, 21, 21, 29, 21, 21, 18],
        'Я' => [15, 17, 17, 15, 5, 9, 17],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        ' ' => [0; 7],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' | '−' => [0, 0, 0, 31, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ',' => [0, 0, 0, 0, 6, 4, 8],
        ':' => [0, 6, 6, 0, 6, 6, 0],
        ';' => [0, 6, 6, 0, 6, 4, 8],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '#' => [10, 31, 10, 10, 31, 10, 0],
        '*' => [0, 21, 14, 31, 14, 21, 0],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '>' => [8, 4, 2, 1, 2, 4, 8],
        '<' => [2, 4, 8, 16, 8, 4, 2],
        '!' => [4, 4, 4, 4, 4, 0, 4],
        '"' => [10, 10, 10, 0, 0, 0, 0],
        '$' => [4, 15, 20, 14, 5, 30, 4],
        '%' => [25, 26, 2, 4, 8, 11, 19],
        '&' => [12, 18, 20, 8, 21, 18, 13],
        '\'' => [4, 4, 8, 0, 0, 0, 0],
        '@' => [14, 17, 23, 21, 23, 16, 14],
        '[' => [14, 8, 8, 8, 8, 8, 14],
        '\\' => [16, 16, 8, 4, 2, 1, 1],
        ']' => [14, 2, 2, 2, 2, 2, 14],
        '^' => [4, 10, 17, 0, 0, 0, 0],
        '`' => [8, 4, 2, 0, 0, 0, 0],
        '{' => [3, 4, 4, 8, 4, 4, 3],
        '|' => [4, 4, 4, 4, 4, 4, 4],
        '}' => [24, 4, 4, 2, 4, 4, 24],
        '~' => [0, 0, 8, 21, 2, 0, 0],
        '↑' => [4, 14, 21, 4, 4, 4, 4],
        '↓' => [4, 4, 4, 4, 21, 14, 4],
        '←' => [0, 4, 8, 31, 8, 4, 0],
        '→' => [0, 4, 2, 31, 2, 4, 0],
        '·' => [0, 0, 0, 4, 0, 0, 0],
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

#[cfg(test)]
mod tests {
    use super::glyph;

    #[test]
    fn atlas_matches_original_bitmaps() {
        for ch in (' '..='`').chain('А'..='Я').chain(super::EXTRA) {
            assert_eq!(glyph(ch), super::bitmap(ch), "{ch}");
        }
        for ch in 'a'..='z' {
            assert_eq!(glyph(ch), super::bitmap(ch.to_ascii_uppercase()));
        }
        assert_eq!(glyph('☃'), super::bitmap('?'));
    }

    #[test]
    fn every_printable_aprs_character_has_a_five_pixel_glyph() {
        for ch in '!'..='~' {
            let rows = glyph(ch);
            assert_ne!(rows, glyph(' '), "{ch}");
            assert!(rows.iter().all(|&row| row < 32), "{ch}");
            if ch != '?' {
                assert_ne!(rows, glyph('?'), "{ch}");
            }
        }
    }

    #[test]
    fn every_russian_letter_is_present_and_fits_five_pixels() {
        for ch in "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ".chars() {
            let upper = glyph(ch);
            assert_ne!(upper, glyph('?'));
            assert!(upper.iter().any(|&row| row != 0));
            assert!(upper.iter().all(|&row| row < 32));
            assert_eq!(upper, glyph(ch.to_lowercase().next().unwrap()));
        }
    }

    #[test]
    fn german_letters_are_distinct_from_plain_vowels_and_supported_in_both_cases() {
        for (upper, lower, plain) in [('Ä', 'ä', 'A'), ('Ö', 'ö', 'O'), ('Ü', 'ü', 'U')] {
            assert_eq!(glyph(upper), glyph(lower));
            assert_ne!(glyph(upper), glyph(plain));
            assert_ne!(glyph(upper), glyph('?'));
            assert!(glyph(upper).iter().all(|&row| row < 32));
        }
        assert_ne!(glyph('ß'), glyph('?'));
    }

    #[test]
    fn spectrum_threshold_minus_is_a_sign_instead_of_a_missing_glyph() {
        assert_eq!(glyph('−'), glyph('-'));
        assert_ne!(glyph('−'), glyph('?'));
    }

    #[test]
    fn every_catalog_character_has_a_real_glyph() {
        for row in include_str!("../locales/messages.tsv").lines().skip(1) {
            for ch in row.chars().filter(|&ch| ch != '\t' && ch != '?') {
                assert_ne!(glyph(ch), glyph('?'), "missing glyph: {ch}");
            }
        }
    }
}
