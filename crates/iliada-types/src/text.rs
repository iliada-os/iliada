//! Comparing words as people type them: in any case, and in Greek without
//! the accents, which most leave out.

/// `c` without its Greek accent, in the same case. "ς" is "σ".
pub fn bare(c: char) -> char {
    match c {
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ς' => 'σ',
        'Ά' => 'Α',
        'Έ' => 'Ε',
        'Ή' => 'Η',
        'Ί' | 'Ϊ' => 'Ι',
        'Ό' => 'Ο',
        'Ύ' | 'Ϋ' => 'Υ',
        'Ώ' => 'Ω',
        c => c,
    }
}

/// Small letters, no Greek accents: what to compare by.
pub fn plain(text: &str) -> String {
    text.to_lowercase().chars().map(bare).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_case_do_not_count() {
        assert_eq!(plain("Ρυθμίσεις"), plain("ρυθμισεις"));
        assert_eq!(plain("ΡΥΘΜΙΣΕΙΣ"), plain("ρυθμίσεις"));
        assert_eq!(plain("Άγορα Προϊόν"), "αγορα προιον");
        assert_eq!(plain("Text Editor"), "text editor");
        assert_eq!("Άγορα".chars().map(bare).collect::<String>(), "Αγορα");
    }
}
