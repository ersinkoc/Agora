//! The product's name in text that is not a Fluent message (ADR-0188).
//!
//! Every message people read comes from `locales/<lang>/*.ftl`, where `app-name` is the name. A few texts are typed in code instead:
//! the line a hook gives a model, the notice typed into an agent's terminal, a description written into a service file, a log line. They
//! take the name from [`NAME`], so the rename is one change here and in `app-name`; `agora`'s tests hold the two equal.
//!
//! Some words are not the name people read but a format a program reads back, and they do not move with the name: [`VERSION_WORD`].

/// The product's name as people read it in text that code types. Always the same words as the `app-name` message.
pub const NAME: &str = "Agora";

/// The word `agora --version` starts its first line with (`<word> <version>`). Programs read it back: the updater of every installed
/// release checks a downloaded program with it, and `hub ssh install` checks the program it installed on another machine. A release
/// that printed another word would be refused by every release before it, so this word never changes, whatever the product is called.
pub const VERSION_WORD: &str = "Agora";

#[cfg(test)]
mod tests {
    use super::*;

    /// The version line is a format old releases read: pinned here, so a rename that changes `NAME` cannot change it by accident.
    #[test]
    fn the_version_word_is_the_one_every_release_reads() {
        assert_eq!(VERSION_WORD, "Agora");
    }

    #[test]
    fn the_name_is_one_line_of_plain_words() {
        assert!(!NAME.is_empty() && !NAME.contains(['\n', '\r', '[', ']', '{', '}']));
    }
}
