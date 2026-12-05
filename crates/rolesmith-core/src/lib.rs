//! What rolesmith decides with no I/O, each function checked by Flux (`../../verify.sh`): the
//! rule a role, skill or source name keeps. The binary crate reads and writes the world.

// Flux's refinements of the standard library: without them a slice has no length Flux knows
// of. Both are empty outside Flux.
extern crate flux_alloc;
extern crate flux_core;

/// A role, skill or source name is 2 to this many characters.
pub const MAX_NAME: usize = 48;

/// Whether `name` is a valid role, skill or source name: lowercase ASCII letters, digits and
/// single hyphens, neither first nor last, 2 to [`MAX_NAME`] characters.
pub fn valid_name(name: &str) -> bool {
    Name::parse(name).is_some()
}

/// A name [`valid_name`] admits, refined by its length in bytes, 2 to [`MAX_NAME`]: only
/// [`Name::parse`] makes one, so holding one is proof it passed.
#[flux_rs::refined_by(len: int)]
#[flux_rs::invariant(2 <= len && len <= MAX_NAME)]
pub struct Name<'a> {
    text: &'a str,
    #[flux_rs::field(usize[len])]
    len: usize,
}

impl<'a> Name<'a> {
    /// The name `text` is, or none when it breaks the rule.
    pub fn parse(text: &'a str) -> Option<Name<'a>> {
        let len = text.len();
        if name_fits(len, alphabet(text), hyphens_inside(text)) {
            Some(Name { text, len })
        } else {
            None
        }
    }

    /// The name as it is written.
    pub fn as_str(&self) -> &'a str {
        self.text
    }

    /// Its length in bytes, which is its length in characters: every one is ASCII.
    #[flux_rs::sig(fn(&Name[@len]) -> usize[len])]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Never: a name has at least two characters.
    #[flux_rs::sig(fn(&Name) -> bool[false])]
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// The name rule: 2 to [`MAX_NAME`] bytes, every one of the alphabet, its hyphens single and
/// inside.
#[flux_rs::sig(fn(len: usize, alphabet: bool, hyphens: bool) -> bool[2 <= len && len <= MAX_NAME && alphabet && hyphens])]
fn name_fits(len: usize, alphabet: bool, hyphens: bool) -> bool {
    let 2..=MAX_NAME = len else {
        return false;
    };
    alphabet && hyphens
}

/// Whether every byte of `text` is a lowercase ASCII letter, a digit or a hyphen.
fn alphabet(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether no hyphen of `text` is first, last or beside another.
fn hyphens_inside(text: &str) -> bool {
    !text.starts_with('-') && !text.ends_with('-') && !text.contains("--")
}

#[cfg(test)]
mod tests {
    use super::Name;

    #[test]
    fn a_parsed_name_is_its_text_and_its_length() {
        let name = Name::parse("rust-cli").expect("a valid name");
        assert_eq!(name.as_str(), "rust-cli");
        assert_eq!(name.len(), 8);
        assert!(!name.is_empty());
    }
}
