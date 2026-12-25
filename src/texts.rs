//! The original's text files, addressed by section and line as the original does.
use crate::scene::Look;
use crate::sim::rules::Game;
use std::collections::HashMap;
use std::path::Path;

type Sections = Vec<(String, Vec<String>)>;

pub struct Texts {
    files: HashMap<String, Sections>,
    pub manual: [Vec<Vec<String>>; 4],
    /// Page on which each section of the manual starts.
    pub starts: [Vec<usize>; 4],
}

/// Replaces %s and %d in order.
pub fn fill(s: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let (mut rest, mut args) = (s, args.iter());
    while let Some(i) = rest.find("%s").into_iter().chain(rest.find("%d")).min() {
        out += &rest[..i];
        out += args.next().unwrap_or(&"");
        rest = &rest[i + 2..];
    }
    out + rest
}

pub fn time(frames: u32) -> String {
    format!("{}:{:02}.{:02}", frames / 3600, frames / 60 % 60, frames % 60 * 100 / 60)
}

fn sections(text: &str) -> Sections {
    let mut out: Sections = Vec::new();
    for l in text.lines() {
        let l = l.trim_end();
        if let Some(h) = l.strip_prefix(">>") {
            out.push((h.trim().trim_end_matches("<<").trim().into(), Vec::new()));
        } else if !l.is_empty() {
            if let Some(s) = out.last_mut() {
                s.1.push(l.into());
            }
        }
    }
    out.retain(|s| !s.1.is_empty());
    out
}

fn plain(s: &str) -> String {
    s.trim_start_matches(['&', '*', '_']).replace('_', " ").trim().into()
}

impl Texts {
    pub fn load(data: &Path) -> Self {
        let read = |n: &str| std::fs::read_to_string(data.join("text").join(format!("{n}.txt"))).unwrap_or_default().replace("Attatched", "Attached");
        let mut files = HashMap::new();
        let mut names: Vec<String> = ["menu", "button", "game", "misc", "info", "chatextras", "profile", "credits"].map(String::from).to_vec();
        for r in 1..=8 {
            names.push(format!("chat{r}"));
            names.push(format!("gchat{r}"));
        }
        for n in names {
            files.insert(n.clone(), sections(&read(&n)));
        }
        let mut starts: [Vec<usize>; 4] = Default::default();
        let manual = [1, 2, 3, 4].map(|n| {
            let mut pages = vec![Vec::new()];
            starts[n - 1].push(0);
            for l in read(&format!("manual{n}")).lines() {
                // #c starts a section on a new page, #p a page.
                if l.starts_with("#c") || l.starts_with("#p") {
                    pages.push(Vec::new());
                    if l.starts_with("#c") {
                        starts[n - 1].push(pages.len() - 1);
                    }
                }
                pages.last_mut().unwrap().push(l.trim_start_matches("#c").trim_start_matches("#p").to_string());
            }
            pages
        });
        Texts { files, manual, starts }
    }

    fn line(&self, file: &str, pick: impl Fn(&str) -> bool, i: usize) -> String {
        let s = self.files.get(file).and_then(|f| f.iter().find(|s| pick(&s.0)));
        s.and_then(|s| s.1.get(i)).cloned().unwrap_or_default()
    }
    fn raw(&self, menu: &str) -> Option<&Vec<String>> {
        let want = format!("menu_{menu}[]");
        Some(&self.files["menu"].iter().find(|s| s.0.split_whitespace().nth(1) == Some(&want))?.1)
    }
    pub fn menu_len(&self, menu: &str) -> usize {
        self.raw(menu).map_or(0, Vec::len)
    }
    /// '&' for a link, '*' for a setting, ' ' for plain text.
    pub fn menu_kind(&self, menu: &str, i: usize) -> char {
        let c = self.raw(menu).and_then(|m| m.get(i)?.chars().next());
        c.filter(|c| "&*".contains(*c)).unwrap_or(' ')
    }
    pub fn menu(&self, menu: &str, i: usize) -> String {
        plain(self.raw(menu).and_then(|m| m.get(i)?.split_whitespace().next()).unwrap_or(""))
    }
    pub fn menu_value(&self, menu: &str, i: usize) -> String {
        plain(self.raw(menu).and_then(|m| m.get(i)?.split_whitespace().nth(1)).unwrap_or(""))
    }
    pub fn info(&self, key: &str, i: usize) -> String {
        self.line("info", |h| h.strip_prefix("INFOBOX_") == Some(key), i)
    }
    pub fn game(&self, key: &str, i: usize) -> String {
        self.line("game", |h| h.starts_with(key), i).replace('_', " ")
    }
    pub fn misc(&self, key: &str, i: usize) -> String {
        self.line("misc", |h| h.strip_suffix(" TEXT") == Some(key), i)
    }
    pub fn but(&self, key: &str, i: usize) -> String {
        let want = format!("but_{key}");
        self.line("button", |h| h.split_whitespace().nth(1).is_some_and(|w| w.split('[').next() == Some(&want)), i)
    }
    pub fn profile(&self, section: usize) -> &[String] {
        self.files["profile"].get(section).map_or(&[], |s| &s.1)
    }
    pub fn credits(&self) -> Vec<String> {
        self.files["credits"].iter().flat_map(|s| s.1.clone()).collect()
    }
    /// What the bouncer says: 0 come in, 1 busy, 2 ladies only, 3 no name, 4 name taken, 5 no card.
    pub fn door(&self, room: usize, i: usize) -> String {
        self.files["chatextras"].get(room).and_then(|s| s.1.get(i)).cloned().unwrap_or_default()
    }
    /// How the room describes: 0 asking for a game, 1 accepting, 2 declining, 3 greeting, 4 talking, 5 insulting.
    pub fn verb(&self, room: usize, i: usize) -> String {
        self.files["chatextras"].get(8 + room).and_then(|s| s.1.get(i)).cloned().unwrap_or_default()
    }
    pub fn chat(&self, room: usize, what: usize, n: usize) -> String {
        let f = &self.files[&format!("chat{}", room + 1)];
        f.get(what).and_then(|s| s.1.get(n % s.1.len())).cloned().unwrap_or_default()
    }
    pub fn table_talk(&self, room: usize, what: usize, n: usize) -> String {
        let f = &self.files[&format!("gchat{}", room + 1)];
        f.get(what).and_then(|s| s.1.get(n % s.1.len())).cloned().unwrap_or_default()
    }
    pub fn rule_name(&self, g: Game) -> String {
        self.menu("gamerules1", 2 + Game::ALL.iter().position(|&x| x == g).unwrap())
    }
    /// Black, group A and group B of a ball set.
    pub fn set_names(&self, look: &Look, game: Game) -> [String; 3] {
        let key = if game.is_snooker() { "SNOOKER" } else { ["U.S. BALL", "EURO BALL", "MISC BALL"][look.page.min(2) as usize] };
        let l = self.line("game", |h| h.starts_with(key), look.set as usize);
        let w: Vec<String> = l.split_whitespace().map(|w| w.replace('_', " ")).collect();
        [0, 1, 2].map(|i| w.get(i).cloned().unwrap_or_default())
    }
}
