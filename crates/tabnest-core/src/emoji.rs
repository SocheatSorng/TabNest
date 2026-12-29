//! What counts as one emoji, so that a tab can show it instead of its name.

/// The longest ones, such as a family or the flag of Scotland, need up to about ten characters.
const LONGEST: usize = 16;

const JOINER: char = '\u{200D}';
/// Asks for the colourful form of a sign.
const IN_COLOUR: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';
const END_OF_FLAG: char = '\u{E007F}';

/// Exactly one emoji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emoji(String);

impl Emoji {
    /// Accepts one emoji with nothing but spaces around it.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut rest: Vec<char> = text.chars().rev().collect();
        if rest.len() > LONGEST {
            return None;
        }
        // Several signs with joiners between them are drawn as one.
        loop {
            take_sign(&mut rest)?;
            match rest.pop() {
                None => return Some(Self(text.into())),
                Some(JOINER) => {}
                Some(_) => return None,
            }
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Takes one sign and what belongs to it off the end of `rest`, which is in reverse.
fn take_sign(rest: &mut Vec<char>) -> Option<()> {
    let first = rest.pop()?;
    if matches!(first, '0'..='9' | '#' | '*') {
        // Only as a key, like 1️⃣.
        rest.pop_if(|c| *c == IN_COLOUR);
        return rest.pop_if(|c| *c == KEYCAP).map(drop);
    }
    if is_flag_letter(first) {
        return rest.pop_if(|c| is_flag_letter(*c)).map(drop);
    }
    if !is_picture(first) {
        return None;
    }
    rest.pop_if(|c| *c == IN_COLOUR || is_skin(*c));
    let mut is_flag = false;
    while rest
        .pop_if(|c| ('\u{E0020}'..='\u{E007E}').contains(c))
        .is_some()
    {
        is_flag = true;
    }
    if is_flag {
        rest.pop_if(|c| *c == END_OF_FLAG)?;
    }
    Some(())
}

fn is_skin(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// Two of these are a country's flag.
fn is_flag_letter(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// The blocks of Unicode that hold pictures and signs, but no letters or digits.
fn is_picture(c: char) -> bool {
    matches!(c,
        '©' | '®' | '\u{203C}' | '\u{2049}' | '™' | 'ℹ' | 'Ⓜ' | '〰' | '〽' | '㊗' | '㊙'
        | '\u{2190}'..='\u{21FF}'
        | '\u{2300}'..='\u{23FF}'
        | '\u{25A0}'..='\u{27BF}'
        | '\u{2900}'..='\u{297F}'
        | '\u{2B00}'..='\u{2BFF}'
        | '\u{1F000}'..='\u{1F0FF}'
        | '🅰' | '🅱' | '🅾' | '🅿' | '🆎'
        | '\u{1F191}'..='\u{1F19A}'
        | '\u{1F200}'..='\u{1F2FF}'
        | '\u{1F300}'..='\u{1FAFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_emoji_is_accepted_however_many_characters_it_has() {
        for text in [
            "📚",
            "💰",
            "⭐",
            "✅",
            "❤️",
            "❤",
            "1️⃣",
            "#️⃣",
            "👍🏽",
            "👩‍💻",
            "👨‍👩‍👧‍👦",
            "👩🏽‍🚀",
            "🏳️‍🌈",
            "🇰🇭",
            "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
            "Ⓜ️",
            "™️",
        ] {
            assert_eq!(Emoji::new(text).unwrap().as_str(), text);
        }
        assert_eq!(Emoji::new("  📚 ").unwrap().as_str(), "📚");
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            " ",
            "a",
            "Hello",
            "ថ",
            "1",
            "12",
            "#",
            ":-)",
            "📚📚",
            "📚a",
            "a📚",
            "📚 💰",
            "📚\n💰",
            "🇰",
            "🇰🇭🇰🇭",
            "📚\u{200D}",
            "\u{200D}📚",
            "\u{FE0F}",
            "🏴\u{E0067}",
            "\u{0}",
            "👨‍👨‍👨‍👨‍👨‍👨‍👨‍👨‍👨‍👨",
        ] {
            assert_eq!(Emoji::new(text), None, "{text:?}");
        }
    }
}
