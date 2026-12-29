//! Local fake vault data, 2,000 generated entries, password strength, TOTP, and generator.

use std::collections::BTreeMap;

/// Total generated items in the demo vault.
pub const ENTRY_COUNT: usize = 2_000;

/// Entry categories shown in the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Login,
    Card,
    Note,
    Key,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Login, Self::Card, Self::Note, Self::Key];

    pub fn label(self) -> &'static str {
        match self {
            Self::Login => "Logins",
            Self::Card => "Cards",
            Self::Note => "Secure Notes",
            Self::Key => "Developer Keys",
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Self::Login => "Login",
            Self::Card => "Card",
            Self::Note => "Secure Note",
            Self::Key => "Developer Key",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Login => 0,
            Self::Card => 1,
            Self::Note => 2,
            Self::Key => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Card,
            2 => Self::Note,
            3 => Self::Key,
            _ => Self::Login,
        }
    }
}

/// One previous password record shown in the detail history list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordRevision {
    pub changed_on: String,
    pub password: String,
}

/// One entry in the local password vault.
#[derive(Clone, Debug, PartialEq)]
pub struct VaultItem {
    pub id: u64,
    pub title: String,
    pub username: String,
    pub password: String,
    pub website: String,
    pub category: Category,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub notes: String,
    pub totp_secret: Option<String>,
    pub updated_on: String,
    pub created_on: String,
    pub history: Vec<PasswordRevision>,
    pub hue: f32,
}

impl VaultItem {
    pub fn initials(&self) -> String {
        let mut words = self
            .title
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty());
        let first = words.next().and_then(|w| w.chars().next());
        let second = words.next().and_then(|w| w.chars().next());
        match (first, second) {
            (Some(a), Some(b)) => format!("{}{}", a.to_uppercase(), b.to_uppercase()),
            (Some(_), None) => self
                .title
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .flat_map(char::to_uppercase)
                .collect(),
            _ => "KV".to_string(),
        }
    }

    pub fn matches_search(&self, needle: &str) -> bool {
        if needle.is_empty() {
            return true;
        }
        let q = needle.to_ascii_lowercase();
        self.title.to_ascii_lowercase().contains(&q)
            || self.username.to_ascii_lowercase().contains(&q)
            || self.website.to_ascii_lowercase().contains(&q)
            || self
                .tags
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(&q))
    }
}

/// Sidebar filter selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Favorites,
    Category(Category),
    Tag(String),
}

/// Precomputed sidebar counts so sidebar rows never re-scan 2,000 items independently.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarCounts {
    pub all: usize,
    pub favorites: usize,
    pub categories: [usize; 4],
    pub tags: Vec<(String, usize)>,
}

impl SidebarCounts {
    pub fn compute(items: &[VaultItem]) -> Self {
        let mut favorites = 0;
        let mut categories = [0; 4];
        let mut tags = BTreeMap::<String, usize>::new();
        for item in items {
            if item.favorite {
                favorites += 1;
            }
            categories[item.category.index()] += 1;
            for tag in &item.tags {
                *tags.entry(tag.clone()).or_default() += 1;
            }
        }
        Self {
            all: items.len(),
            favorites,
            categories,
            tags: tags.into_iter().collect(),
        }
    }
}

/// Options driving the password generator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeneratorOptions {
    pub length: usize,
    pub uppercase: bool,
    pub lowercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
    pub seed: u64,
}

impl Default for GeneratorOptions {
    fn default() -> Self {
        Self {
            length: 22,
            uppercase: true,
            lowercase: true,
            digits: true,
            symbols: true,
            avoid_ambiguous: true,
            seed: 0x4b65_7977_656c_6c01,
        }
    }
}

/// Generates a deterministic password matching `opts`.
pub fn generate_password(opts: GeneratorOptions) -> String {
    let mut upper: Vec<char> = ('A'..='Z').collect();
    let mut lower: Vec<char> = ('a'..='z').collect();
    let mut digits: Vec<char> = ('0'..='9').collect();
    let symbols: Vec<char> = "!@#$%^&*-_=+?~".chars().collect();

    if opts.avoid_ambiguous {
        upper.retain(|c| !matches!(c, 'I' | 'O'));
        lower.retain(|c| !matches!(c, 'i' | 'l' | 'o'));
        digits.retain(|c| !matches!(c, '0' | '1'));
    }

    let mut groups: Vec<&[char]> = Vec::new();
    if opts.uppercase {
        groups.push(&upper);
    }
    if opts.lowercase {
        groups.push(&lower);
    }
    if opts.digits {
        groups.push(&digits);
    }
    if opts.symbols {
        groups.push(&symbols);
    }
    if groups.is_empty() {
        groups.push(&lower);
    }

    let pool: Vec<char> = groups.iter().flat_map(|g| g.iter().copied()).collect();
    let length = opts.length.clamp(8, 64);
    let mut rng = Rng::new(opts.seed.wrapping_add(length as u64 * 0x9e37));
    let mut out = Vec::with_capacity(length);

    // Ensure every enabled class appears at least once.
    for group in &groups {
        if out.len() < length {
            out.push(group[rng.range(group.len())]);
        }
    }
    while out.len() < length {
        out.push(pool[rng.range(pool.len())]);
    }
    // Fisher-Yates shuffle so guaranteed class chars are evenly mixed.
    for i in (1..out.len()).rev() {
        let j = rng.range(i + 1);
        out.swap(i, j);
    }
    out.into_iter().collect()
}

/// Password strength summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strength {
    /// 1 (Weak) through 4 (Strong).
    pub level: u8,
    pub label: &'static str,
    pub entropy_bits: u32,
}

/// Estimates Shannon-like pool entropy in bits for `password`.
pub fn password_strength(password: &str) -> Strength {
    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;
    let mut chars = 0u32;
    for c in password.chars() {
        chars += 1;
        if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_uppercase() {
            has_upper = true;
        } else if c.is_ascii_digit() {
            has_digit = true;
        } else {
            has_symbol = true;
        }
    }
    let pool = (u32::from(has_lower) * 26)
        + (u32::from(has_upper) * 26)
        + (u32::from(has_digit) * 10)
        + (u32::from(has_symbol) * 28);
    let entropy = if chars == 0 || pool == 0 {
        0
    } else {
        (chars as f64 * (pool as f64).log2()).round() as u32
    };
    let (level, label) = match entropy {
        0..=39 => (1, "Weak"),
        40..=59 => (2, "Fair"),
        60..=79 => (3, "Good"),
        _ => (4, "Strong"),
    };
    Strength {
        level,
        label,
        entropy_bits: entropy,
    }
}

/// Computes a deterministic 6-digit TOTP-style code and remaining seconds in the 30 s window.
pub fn totp_code(secret: &str, epoch_secs: u64) -> (String, f32, u64) {
    const PERIOD: u64 = 30;
    let step = epoch_secs / PERIOD;
    let into = epoch_secs % PERIOD;
    let remaining = PERIOD - into;
    let progress = remaining as f32 / PERIOD as f32;

    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in secret.bytes().chain(step.to_le_bytes()) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let code = (hash % 1_000_000) as u32;
    let formatted = format!("{:03} {:03}", code / 1000, code % 1000);
    (formatted, progress, remaining)
}

/// Deterministic XorShift64* PRNG for fake vault generation.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn range(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }
}

const HUES: [f32; 8] = [215.0, 192.0, 155.0, 128.0, 38.0, 16.0, 342.0, 268.0];

type SeedEntry = (
    &'static str,
    &'static str,
    &'static str,
    Category,
    bool,
    &'static [&'static str],
    bool,
);

const HAND_CRAFTED: [SeedEntry; 10] = [
    (
        "GitHub",
        "claire.martin@northwind.dev",
        "github.com",
        Category::Login,
        true,
        &["work", "engineering"],
        true,
    ),
    (
        "Fastmail",
        "claire@martin.fm",
        "app.fastmail.com",
        Category::Login,
        true,
        &["personal", "email"],
        true,
    ),
    (
        "AWS Production",
        "cmartin-admin",
        "signin.aws.amazon.com",
        Category::Login,
        true,
        &["work", "cloud", "critical"],
        true,
    ),
    (
        "Linear",
        "claire.martin@northwind.dev",
        "linear.app",
        Category::Login,
        false,
        &["work", "engineering"],
        false,
    ),
    (
        "Stripe Dashboard",
        "billing@northwind.dev",
        "dashboard.stripe.com",
        Category::Login,
        true,
        &["work", "finance", "critical"],
        true,
    ),
    (
        "Mercury Corporate Card",
        "Ending in 4821",
        "mercury.com",
        Category::Card,
        false,
        &["work", "finance"],
        false,
    ),
    (
        "SSH Prod Bastion",
        "id_ed25519_bastion",
        "ssh.northwind.dev",
        Category::Key,
        true,
        &["work", "engineering", "critical"],
        false,
    ),
    (
        "Figma",
        "claire@martin.fm",
        "figma.com",
        Category::Login,
        false,
        &["work", "design"],
        true,
    ),
    (
        "Recovery Codes",
        "Primary account backup",
        "",
        Category::Note,
        false,
        &["personal", "critical"],
        false,
    ),
    (
        "Cloudflare DNS",
        "ops@northwind.dev",
        "dash.cloudflare.com",
        Category::Login,
        false,
        &["work", "cloud"],
        true,
    ),
];

const SERVICES: [&str; 28] = [
    "Harbor", "Relay", "Signal", "Atlas", "Ledger", "Beacon", "Quarry", "Loom", "Meridian",
    "Cinder", "Kestrel", "Parcel", "Draft", "Vector", "Canopy", "Trellis", "Summit", "Opal",
    "Alder", "Bramble", "Cobalt", "Drift", "Fable", "Grove", "Juniper", "Lantern", "Meadow",
    "Pebble",
];

const DOMAINS: [&str; 10] = [
    "Cloud", "Mail", "Bank", "Portal", "Studio", "Sync", "Docs", "Pay", "Labs", "Hub",
];

const TAG_POOL: [&str; 8] = [
    "work",
    "personal",
    "finance",
    "engineering",
    "cloud",
    "design",
    "email",
    "critical",
];

const USERS: [&str; 6] = [
    "claire.martin@northwind.dev",
    "claire@martin.fm",
    "ops@northwind.dev",
    "billing@northwind.dev",
    "c.martin",
    "admin@home.local",
];

/// Builds the 2,000 deterministic demo vault entries.
pub fn generate_entries() -> Vec<VaultItem> {
    let mut items = Vec::with_capacity(ENTRY_COUNT);
    let mut rng = Rng::new(0x2026_cafe_4120_9911);

    for (idx, &(title, username, website, category, favorite, tags, has_totp)) in
        HAND_CRAFTED.iter().enumerate()
    {
        let id = idx as u64 + 1;
        let pw = generate_password(GeneratorOptions {
            length: if idx % 3 == 0 { 24 } else { 20 },
            seed: 0x1000 + id * 7919,
            ..GeneratorOptions::default()
        });
        let old_pw = generate_password(GeneratorOptions {
            length: 16,
            seed: 0x9000 + id * 3571,
            ..GeneratorOptions::default()
        });
        items.push(VaultItem {
            id,
            title: title.to_string(),
            username: username.to_string(),
            password: pw,
            website: website.to_string(),
            category,
            favorite,
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            notes: if idx == 0 {
                "Primary developer account. Hardware security key registered as backup.\nRotate personal access tokens every 90 days.".to_string()
            } else if category == Category::Note {
                "Offline recovery sheet kept in the office safe.\n1. 8421-9034\n2. 1192-4478\n3. 6053-2819".to_string()
            } else {
                format!("Managed entry for {title}. Review access permissions twice a year.")
            },
            totp_secret: has_totp.then(|| format!("KEYWELL-{id:04}-TOTP")),
            updated_on: format!("2026-{:02}-{:02}", (idx % 11) + 1, (idx % 27) + 1),
            created_on: format!("2024-{:02}-{:02}", (idx % 11) + 1, ((idx * 3) % 27) + 1),
            history: vec![
                PasswordRevision {
                    changed_on: "2026-02-14".to_string(),
                    password: old_pw,
                },
                PasswordRevision {
                    changed_on: "2025-07-09".to_string(),
                    password: generate_password(GeneratorOptions {
                        length: 14,
                        seed: 0xf000 + id * 1237,
                        ..GeneratorOptions::default()
                    }),
                },
            ],
            hue: HUES[idx % HUES.len()],
        });
    }

    for i in HAND_CRAFTED.len()..ENTRY_COUNT {
        let id = i as u64 + 1;
        let svc = SERVICES[i % SERVICES.len()];
        let dom = DOMAINS[(i / SERVICES.len()) % DOMAINS.len()];
        let num = (i / (SERVICES.len() * DOMAINS.len())) + 1;
        let title = if num == 1 {
            format!("{svc} {dom}")
        } else {
            format!("{svc} {dom} {num}")
        };
        let category = match rng.range(10) {
            0..=6 => Category::Login,
            7 => Category::Card,
            8 => Category::Note,
            _ => Category::Key,
        };
        let slug = format!(
            "{}-{}.example",
            svc.to_ascii_lowercase(),
            dom.to_ascii_lowercase()
        );
        let favorite = i < 40 && rng.range(4) == 0;
        let tag_a = TAG_POOL[rng.range(TAG_POOL.len())].to_string();
        let mut tags = vec![tag_a.clone()];
        if rng.range(2) == 0 {
            let tag_b = TAG_POOL[rng.range(TAG_POOL.len())].to_string();
            if tag_b != tag_a {
                tags.push(tag_b);
            }
        }
        let has_totp = category == Category::Login && rng.range(5) == 0;
        let pw = generate_password(GeneratorOptions {
            length: 16 + rng.range(13),
            symbols: rng.range(6) != 0,
            seed: rng.next_u64(),
            ..GeneratorOptions::default()
        });
        let month = (i % 12) + 1;
        let day = ((i * 7) % 28) + 1;
        items.push(VaultItem {
            id,
            title,
            username: USERS[rng.range(USERS.len())].to_string(),
            password: pw,
            website: if category == Category::Note {
                String::new()
            } else {
                slug
            },
            category,
            favorite,
            tags,
            notes: if category == Category::Note {
                format!("Encrypted note #{id}. Stored locally for offline access.")
            } else {
                String::new()
            },
            totp_secret: has_totp.then(|| format!("KEYWELL-{id:04}-TOTP")),
            updated_on: format!("2026-{month:02}-{day:02}"),
            created_on: format!("2025-{:02}-{day:02}", (month + 3) % 12 + 1),
            history: if i % 4 == 0 {
                vec![PasswordRevision {
                    changed_on: format!("2025-{month:02}-12"),
                    password: generate_password(GeneratorOptions {
                        length: 14,
                        seed: rng.next_u64(),
                        ..GeneratorOptions::default()
                    }),
                }]
            } else {
                Vec::new()
            },
            hue: HUES[i % HUES.len()],
        });
    }

    items
}

/// Masks a secret as fixed-width bullet dots without exposing its content or length.
pub fn masked_secret() -> &'static str {
    "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}"
}
