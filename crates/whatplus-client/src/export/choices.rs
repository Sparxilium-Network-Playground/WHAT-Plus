//! 匯出頁的篩選：工具、機器、模型、專案各自複選，清單依其他條件縮小。

use std::collections::{BTreeMap, HashSet};

use what_core::Source;
use what_query::{AnalysisFilter, ChoiceRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facet {
    Tool,
    Machine,
    Model,
    Project,
}

impl Facet {
    pub const ALL: [Facet; 4] = [Facet::Tool, Facet::Machine, Facet::Model, Facet::Project];

    pub fn from_index(i: i32) -> Self {
        Self::ALL.get(i as usize).copied().unwrap_or(Facet::Tool)
    }

    /// （英文, 中文）名稱。
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Facet::Tool => ("Tools", "工具"),
            Facet::Machine => ("Machines", "機器"),
            Facet::Model => ("Models", "模型"),
            Facet::Project => ("Projects", "專案"),
        }
    }

    fn name(self, r: &ChoiceRow) -> &str {
        match self {
            Facet::Tool => r.source.id(),
            Facet::Machine => &r.machine,
            Facet::Model => &r.model,
            Facet::Project => &r.project,
        }
    }

    /// 顯示用的名稱。
    pub fn display(self, name: &str) -> String {
        match self {
            Facet::Tool => Source::ALL
                .iter()
                .find(|s| s.id() == name)
                .map_or(name, |s| s.display_name())
                .into(),
            _ => name.into(),
        }
    }
}

/// 一個條件的選取狀態。分成兩種，換範圍後新出現的名稱才知道要不要勾選。
#[derive(Debug, Clone)]
enum Pick {
    /// 全部，除了這些。
    Except(HashSet<String>),
    /// 只有這些。
    Only(HashSet<String>),
}

impl Default for Pick {
    fn default() -> Self {
        Pick::Except(HashSet::new())
    }
}

impl Pick {
    fn has(&self, name: &str) -> bool {
        match self {
            Pick::Except(set) => !set.contains(name),
            Pick::Only(set) => set.contains(name),
        }
    }

    fn set(&mut self, name: &str, on: bool) {
        let (set, insert) = match self {
            Pick::Except(set) => (set, !on),
            Pick::Only(set) => (set, on),
        };
        if insert {
            set.insert(name.into());
        } else {
            set.remove(name);
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub cost_usd: f64,
    pub checked: bool,
}

#[derive(Debug, Default)]
pub struct Choices {
    rows: Vec<ChoiceRow>,
    truncated: bool,
    picks: [Pick; Facet::ALL.len()],
}

impl Choices {
    /// 換成另一個範圍的選項；已選的條件保留。
    pub fn set_rows(&mut self, rows: Vec<ChoiceRow>, total: u64) {
        self.truncated = (rows.len() as u64) < total;
        self.rows = rows;
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    fn has(&self, facet: Facet, r: &ChoiceRow) -> bool {
        self.picks[facet as usize].has(facet.name(r))
    }

    /// 清單內容：只列出符合其他條件的名稱，費用高的在前。
    pub fn items(&self, facet: Facet, query: &str) -> Vec<Item> {
        let query = query.trim().to_lowercase();
        let mut costs = BTreeMap::<&str, f64>::new();
        for r in &self.rows {
            let others = Facet::ALL.iter().all(|f| *f == facet || self.has(*f, r));
            if others {
                *costs.entry(facet.name(r)).or_default() += r.cost_usd;
            }
        }
        let mut items: Vec<Item> = costs
            .into_iter()
            .filter(|(name, _)| facet.display(name).to_lowercase().contains(&query))
            .map(|(name, cost_usd)| Item {
                name: name.into(),
                cost_usd,
                checked: self.picks[facet as usize].has(name),
            })
            .collect();
        items.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
        items
    }

    /// 範圍內（已選, 全部）的名稱數量。
    pub fn counts(&self, facet: Facet) -> (usize, usize) {
        let names: HashSet<&str> = self.rows.iter().map(|r| facet.name(r)).collect();
        let pick = &self.picks[facet as usize];
        (names.iter().filter(|n| pick.has(n)).count(), names.len())
    }

    pub fn toggle(&mut self, facet: Facet, name: &str) {
        let pick = &mut self.picks[facet as usize];
        pick.set(name, !pick.has(name));
    }

    pub fn only(&mut self, facet: Facet, name: &str) {
        self.picks[facet as usize] = Pick::Only([name.to_string()].into());
    }

    /// 全選或清除；有搜尋時只影響搜尋到的項目。
    pub fn set_shown(&mut self, facet: Facet, query: &str, on: bool) {
        if query.trim().is_empty() {
            let none = HashSet::new();
            self.picks[facet as usize] = if on {
                Pick::Except(none)
            } else {
                Pick::Only(none)
            };
            return;
        }
        for item in self.items(facet, query) {
            self.picks[facet as usize].set(&item.name, on);
        }
    }

    pub fn reset(&mut self) {
        self.picks = Default::default();
    }

    pub fn is_filtered(&self) -> bool {
        self.picks
            .iter()
            .any(|p| !matches!(p, Pick::Except(set) if set.is_empty()))
    }

    /// 符合所有條件的（費用, 請求數）。
    pub fn matched(&self) -> (f64, u64) {
        self.rows
            .iter()
            .filter(|r| Facet::ALL.iter().all(|f| self.has(*f, r)))
            .fold((0.0, 0), |(c, n), r| (c + r.cost_usd, n + r.requests))
    }

    /// 送給伺服器的條件；全部都選的條件留空。
    pub fn filter(&self) -> AnalysisFilter {
        let names = |facet: Facet| -> Vec<String> {
            let (on, all) = self.counts(facet);
            if on == all {
                return Vec::new();
            }
            let mut names: Vec<String> = self
                .rows
                .iter()
                .filter(|r| self.has(facet, r))
                .map(|r| facet.name(r).to_string())
                .collect();
            names.sort();
            names.dedup();
            names
        };
        let tools = names(Facet::Tool);
        AnalysisFilter {
            sources: Source::ALL
                .into_iter()
                .filter(|s| tools.iter().any(|t| t == s.id()))
                .collect(),
            machines: names(Facet::Machine),
            models: names(Facet::Model),
            projects: names(Facet::Project),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(machine: &str, source: Source, project: &str, model: &str, cost: f64) -> ChoiceRow {
        ChoiceRow {
            machine: machine.into(),
            source,
            project: project.into(),
            model: model.into(),
            cost_usd: cost,
            requests: 1,
        }
    }

    fn sample() -> Choices {
        let mut c = Choices::default();
        c.set_rows(
            vec![
                row("pc", Source::ClaudeCode, "a", "opus", 8.0),
                row("nas", Source::ClaudeCode, "b", "sonnet", 4.0),
                row("pc", Source::Codex, "b", "gpt", 2.0),
            ],
            3,
        );
        c
    }

    fn names(c: &Choices, facet: Facet, query: &str) -> Vec<String> {
        c.items(facet, query).into_iter().map(|i| i.name).collect()
    }

    #[test]
    fn lists_narrow_by_the_other_filters() {
        let mut c = sample();
        assert_eq!(c.filter(), AnalysisFilter::default());
        assert!(!c.is_filtered());
        assert_eq!(names(&c, Facet::Model, ""), ["opus", "sonnet", "gpt"]);
        assert_eq!(names(&c, Facet::Tool, "claude code"), ["claude-code"]);

        c.toggle(Facet::Tool, "claude-code");
        assert_eq!(names(&c, Facet::Model, ""), ["gpt"]);
        // 自己的清單不會因為取消勾選而消失。
        assert_eq!(names(&c, Facet::Tool, "").len(), 2);
        assert_eq!(c.matched(), (2.0, 1));
        assert_eq!(c.filter().sources, [Source::Codex]);
        assert_eq!(c.counts(Facet::Tool), (1, 2));

        c.reset();
        assert_eq!(c.matched(), (14.0, 3));
    }

    #[test]
    fn search_limits_select_all_and_clear() {
        let mut c = sample();
        c.set_shown(Facet::Model, "", false);
        assert_eq!(c.matched(), (0.0, 0));
        c.set_shown(Facet::Model, "OP", true);
        assert_eq!(c.filter().models, ["opus"]);
        c.set_shown(Facet::Model, "", true);
        assert!(!c.is_filtered());
    }

    #[test]
    fn new_names_follow_the_kind_of_choice() {
        let more = || {
            vec![
                row("pc", Source::ClaudeCode, "a", "opus", 8.0),
                row("pc", Source::ClaudeCode, "a", "haiku", 1.0),
                row("pc", Source::Codex, "a", "gpt", 1.0),
            ]
        };
        // 只選 opus：新出現的模型不選。
        let mut c = sample();
        c.only(Facet::Model, "opus");
        c.set_rows(more(), 3);
        assert_eq!(c.filter().models, ["opus"]);
        // 只取消 gpt：新出現的模型照選。
        let mut c = sample();
        c.toggle(Facet::Model, "gpt");
        c.set_rows(more(), 9);
        assert_eq!(c.filter().models, ["haiku", "opus"]);
        assert!(c.truncated());
    }
}
