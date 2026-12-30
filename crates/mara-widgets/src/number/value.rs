//! Reading and writing the text of a number field.

/// What a number may be and how it is written.
#[derive(Clone, Debug)]
pub(super) struct Rules {
    pub min: f64,
    pub max: f64,
    /// Digits after the decimal mark.
    pub precision: u32,
    pub mark: char,
    pub unit: String,
}

/// What a field's text says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Typed {
    Number(f64),
    /// Nothing yet, or the start of a number.
    Unfinished,
    Wrong,
}

/// More digits than an `f64` holds would only show noise.
pub(super) const MAX_PRECISION: u32 = 12;

impl Rules {
    /// Reads `text`. Both the comma and the point are accepted as the decimal
    /// mark, but only one of them in one number: there are no separators of
    /// thousands, so that "1.000" is never taken for a thousand.
    pub fn read(&self, text: &str) -> Typed {
        let mut text = text.trim();
        // The unit may be typed along, fully or on the way to it.
        let mut partial_unit = false;
        if !self.unit.is_empty() {
            let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
            for at in starts {
                let tail = &text[at..];
                if tail.eq_ignore_ascii_case(&self.unit) {
                    text = text[..at].trim_end();
                    break;
                }
                let begun = self
                    .unit
                    .get(..tail.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(tail));
                if begun && at > 0 {
                    text = text[..at].trim_end();
                    partial_unit = true;
                    break;
                }
            }
        }
        let (negative, digits) = match text.chars().next() {
            Some(sign @ ('-' | '\u{2212}')) => (true, &text[sign.len_utf8()..]),
            Some('+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mut plain, mut marks, mut numerals) = (String::new(), 0, 0);
        for c in digits.chars() {
            match c {
                '0'..='9' => {
                    numerals += 1;
                    plain.push(c);
                }
                '.' | ',' => {
                    marks += 1;
                    plain.push('.');
                }
                _ => return Typed::Wrong,
            }
        }
        if marks > 1 {
            return Typed::Wrong;
        }
        if numerals == 0 {
            return Typed::Unfinished;
        }
        match plain.parse::<f64>() {
            Ok(v) if v.is_finite() && !partial_unit => Typed::Number(if negative { -v } else { v }),
            Ok(v) if v.is_finite() => Typed::Unfinished,
            _ => Typed::Wrong,
        }
    }

    /// The value rounded to the precision and kept inside the limits.
    pub fn settle(&self, value: f64) -> f64 {
        let factor = 10f64.powi(self.precision.min(MAX_PRECISION) as i32);
        let rounded = (value * factor).round() / factor;
        let rounded = if rounded.is_finite() { rounded } else { value };
        // Not `clamp`, which panics on limits the wrong way round.
        rounded.min(self.max).max(self.min)
    }

    /// The text of `value`; nothing for a value that is not a number.
    pub fn write(&self, value: f64) -> String {
        if !value.is_finite() {
            return String::new();
        }
        let digits = self.precision.min(MAX_PRECISION) as usize;
        let mut text = format!("{value:.digits$}");
        // No "-0".
        if text.starts_with('-') && !text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            text.remove(0);
        }
        text.replace('.', self.mark.encode_utf8(&mut [0; 4]))
    }
}

/// How many digits after the mark a step needs to be shown exactly.
pub(super) fn digits_of(step: f64) -> u32 {
    let mut scaled = step.abs();
    for digits in 0..6 {
        if (scaled - scaled.round()).abs() < 1e-9 * scaled.max(1.0) {
            return digits;
        }
        scaled *= 10.0;
    }
    6
}

#[cfg(test)]
mod tests {
    use super::*;
    use Typed::{Number, Unfinished, Wrong};

    fn rules() -> Rules {
        Rules {
            min: -100.0,
            max: 100.0,
            precision: 2,
            mark: '.',
            unit: "px".into(),
        }
    }

    #[test]
    fn commas_points_signs_and_units_are_read() {
        let r = rules();
        for (text, value) in [
            ("12", 12.0),
            (" 12,5 ", 12.5),
            ("12.5", 12.5),
            ("-3", -3.0),
            ("\u{2212}3", -3.0),
            ("+4", 4.0),
            (",5", 0.5),
            ("7.", 7.0),
            ("12px", 12.0),
            ("12 PX", 12.0),
        ] {
            assert_eq!(r.read(text), Number(value), "{text:?}");
        }
    }

    #[test]
    fn unfinished_and_wrong_text_is_told_apart() {
        let r = rules();
        for text in ["", " ", "-", "+", ".", ",", "-,", "12 p"] {
            assert_eq!(r.read(text), Unfinished, "{text:?}");
        }
        for text in [
            "a", "1a", "1.2.3", "1,000.5", "--1", "1e3", "inf", "NaN", "1 000", "€",
        ] {
            assert_eq!(r.read(text), Wrong, "{text:?}");
        }
    }

    #[test]
    fn values_are_rounded_limited_and_written() {
        let mut r = rules();
        assert_eq!(r.settle(0.1 + 0.2), 0.3);
        assert_eq!(r.settle(250.0), 100.0);
        assert_eq!(r.settle(-250.0), -100.0);
        assert_eq!(r.write(3.0), "3.00");
        assert_eq!(r.write(-0.001), "0.00");
        assert_eq!(r.write(f64::NAN), "");
        r.mark = ',';
        assert_eq!(r.write(2.5), "2,50");
        assert_eq!([1.0, 0.5, 0.25, 0.001].map(digits_of), [0, 1, 2, 3]);
    }
}
