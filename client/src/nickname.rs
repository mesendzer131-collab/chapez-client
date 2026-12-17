const ALIASES: [&str; 4] = ["Steve", "Alex", "Notch", "Herobrine"];

pub fn valid_offline_name(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub fn display_alias<'a>(username: &str, original: &str, selected: u32) -> Option<&'a str> {
    (valid_offline_name(original) && username.eq_ignore_ascii_case(original))
        .then_some(ALIASES[(selected % ALIASES.len() as u32) as usize])
}

/// Live account nickname: shown in place of the launched profile name for the
/// local player until the game is relaunched with the new name.
pub fn live_display<'a>(username: &str, original: &str, live: &'a str) -> Option<&'a str> {
    (valid_offline_name(original)
        && valid_offline_name(live)
        && live != original
        && username.eq_ignore_ascii_case(original))
    .then_some(live)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_names_are_validated_before_they_become_alias_targets() {
        assert!(valid_offline_name("timur"));
        assert!(valid_offline_name("Timur_123"));
        assert!(!valid_offline_name(""));
        assert!(!valid_offline_name("this_name_is_too_long"));
        assert!(!valid_offline_name("Timur;op"));
        assert!(!valid_offline_name("Тимур"));
    }

    #[test]
    fn live_nickname_replaces_the_launched_profile_name_only() {
        assert_eq!(live_display("LunarFox31", "LunarFox31", "SnowyWolf11"), Some("SnowyWolf11"));
        assert_eq!(live_display("lunarfox31", "LunarFox31", "snowywolf11"), Some("snowywolf11"));
        assert_eq!(live_display("LunarFox31", "LunarFox31", "LunarFox31"), None);
        assert_eq!(live_display("OtherPlayer", "LunarFox31", "SnowyWolf11"), None);
        assert_eq!(live_display("LunarFox31", "LunarFox31", "bad;name"), None);
        assert_eq!(live_display("LunarFox31", "LunarFox31", ""), None);
    }

    #[test]
    fn alias_is_only_applied_to_the_configured_local_player() {
        assert_eq!(display_alias("timur", "timur", 0), Some("Steve"));
        assert_eq!(display_alias("TIMUR", "timur", 1), Some("Alex"));
        assert_eq!(display_alias("Alex", "timur", 2), None);
        assert_eq!(display_alias("timur", "bad;name", 0), None);
        assert_eq!(display_alias("timur", "timur", u32::MAX), Some("Herobrine"));
    }
}
