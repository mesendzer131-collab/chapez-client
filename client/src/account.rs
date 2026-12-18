//! The account manager's state: the name being typed, the skin that goes with
//! it and the account a save keeps. Pure data, so the screen stays a screen.

/// The longest profile name a Minecraft account takes.
pub const NAME_LEN: usize = 16;

/// An account as the manager keeps it in `account.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub skin: u32,
}

/// Why a draft cannot become an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Empty,
}

impl Problem {
    pub const fn message(self) -> &'static str {
        match self {
            Problem::Empty => "Введите ник — 1–16 символов: латиница, цифры и _",
        }
    }
}

/// The characters a profile name may hold.
pub fn allowed(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Drops everything a profile name cannot hold and stops at [`NAME_LEN`].
pub fn clean(raw: &str) -> String {
    raw.chars().filter(|c| allowed(*c)).take(NAME_LEN).collect()
}

/// The skin a name falls back to when no seed was picked: a stable colour set.
pub fn skin_for_name(name: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in name.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash.max(1)
}

/// Reads `{"name": "...", "skin": <seed>}` without a JSON dependency.
pub fn parse(text: &str) -> Option<Account> {
    fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        let at = text.find(key)?;
        let rest = &text[at + key.len()..];
        let value = rest.get(rest.find(':')? + 1..)?.trim_start();
        if let Some(quoted) = value.strip_prefix('"') {
            return quoted.find('"').map(|end| &quoted[..end]);
        }
        let end = value
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(value.len());
        Some(&value[..end])
    }
    let name = clean(field(text, "\"name\"")?);
    let skin = field(text, "\"skin\"")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    Some(Account { name, skin })
}

pub fn to_json(account: &Account) -> String {
    format!(
        "{{\n  \"name\": \"{}\",\n  \"skin\": {}\n}}\n",
        account.name, account.skin
    )
}

/// What the manager's field holds right now, next to the account it came from.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    name: String,
    skin: u32,
    saved: Account,
}

impl Draft {
    /// The field opened on `account`; editing it leaves `account` untouched.
    pub fn opening(account: &Account) -> Self {
        Self {
            name: account.name.clone(),
            skin: account.skin,
            saved: account.clone(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn len(&self) -> usize {
        self.name.chars().count()
    }

    /// The skin the preview draws: the picked seed, else the name's own.
    pub fn preview_skin(&self) -> u32 {
        if self.skin != 0 {
            self.skin
        } else if self.name.is_empty() {
            1
        } else {
            skin_for_name(&self.name)
        }
    }

    /// Whether a save would change anything.
    pub fn dirty(&self) -> bool {
        self.name != self.saved.name || self.preview_skin() != self.saved.skin
    }

    /// Adds `c` when it belongs in a name and there is room for it.
    pub fn type_char(&mut self, c: char) -> bool {
        if !allowed(c) || self.len() >= NAME_LEN {
            return false;
        }
        self.name.push(c);
        true
    }

    pub fn backspace(&mut self) -> bool {
        self.name.pop().is_some()
    }

    pub fn clear(&mut self) -> bool {
        if self.name.is_empty() {
            return false;
        }
        self.name.clear();
        true
    }

    /// A new random skin, never the one already shown.
    pub fn new_skin(&mut self, seed: u32) {
        let mut seed = seed | 1;
        if seed == self.preview_skin() {
            seed = seed.wrapping_add(2);
        }
        self.skin = seed;
    }

    pub fn randomize(&mut self, name: &str, skin: u32) {
        self.name = clean(name);
        self.skin = skin | 1;
    }

    /// Turns the field into the account to keep, and remembers it as saved.
    pub fn commit(&mut self) -> Result<Account, Problem> {
        let name = self.name.clone();
        if name.is_empty() {
            return Err(Problem::Empty);
        }
        let account = Account {
            name: name.clone(),
            skin: self.preview_skin(),
        };
        self.name = name;
        self.skin = account.skin;
        self.saved = account.clone();
        Ok(account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> Draft {
        Draft::opening(&Account {
            name: name.to_owned(),
            skin: skin_for_name(name),
        })
    }

    #[test]
    fn names_keep_only_what_a_profile_takes() {
        assert_eq!(clean("Ti mur!"), "Timur");
        assert_eq!(clean("Тимур"), "");
        assert_eq!(clean("abcdefghijklmnopq"), "abcdefghijklmnop");
        assert!(allowed('_') && allowed('7') && allowed('z'));
        assert!(!allowed('-') && !allowed(' '));
    }

    #[test]
    fn typing_stops_at_sixteen_and_ignores_the_rest() {
        let mut field = Draft::default();
        for c in "abcdefghijklmnopqrs".chars() {
            field.type_char(c);
        }
        assert_eq!(field.name(), "abcdefghijklmnop");
        assert!(!field.type_char('x'));
        assert!(!field.type_char('_'));
        assert_eq!(field.len(), 16);
        assert!(field.backspace());
        assert!(field.type_char('z'));
        assert_eq!(field.name(), "abcdefghijklmnoz");
    }

    #[test]
    fn a_char_that_does_not_belong_in_a_name_never_lands() {
        let mut field = Draft::default();
        assert!(!field.type_char(' '));
        assert!(!field.type_char('-'));
        assert!(!field.type_char('Ж'));
        assert!(field.name().is_empty());
    }

    #[test]
    fn an_empty_name_is_the_only_thing_a_save_refuses() {
        let mut field = Draft::default();
        assert_eq!(field.commit(), Err(Problem::Empty));
        for c in "  -  ".chars() {
            assert!(!field.type_char(c));
        }
        assert_eq!(field.commit(), Err(Problem::Empty));
        for c in "Timur_99".chars() {
            field.type_char(c);
        }
        let account = field.commit().expect("a real name");
        assert_eq!(account.name, "Timur_99");
        assert_eq!(account.skin, skin_for_name("Timur_99"));
        assert!(!field.dirty());
    }

    #[test]
    fn a_picked_skin_survives_the_save_and_a_new_one_never_repeats() {
        let mut field = draft("Timur");
        let first = field.preview_skin();
        field.new_skin(0x2a2a_2a2a);
        assert_ne!(field.preview_skin(), first);
        assert!(field.dirty());
        let account = field.commit().expect("a real name");
        assert_eq!(account.skin, field.preview_skin());
        field.new_skin(account.skin);
        assert_ne!(field.preview_skin(), account.skin);
    }

    #[test]
    fn account_json_round_trips_and_ignores_other_keys() {
        let account = Account {
            name: "SnowyWolf11".to_owned(),
            skin: 305_419_896,
        };
        assert_eq!(parse(&to_json(&account)), Some(account.clone()));
        let odd = "{\n  \"skin\": 12,\n  \"name\": \"Ti mur?\",\n  \"extra\": \"x\"\n}";
        assert_eq!(
            parse(odd),
            Some(Account {
                name: "Timur".to_owned(),
                skin: 12
            })
        );
        assert_eq!(parse("{\"skin\": 3}"), None);
        assert_eq!(parse(""), None);
    }
}
