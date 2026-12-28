//! Exact port of `modules/launcher/AppTrie.js` — multi-root weighted character trie,
//! compressed chains, bud collapsing/expansion to vertical budget, layout, and themed branch curves.

use crate::app_registry::AppEntry;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyVia {
    Name = 0,
    Word = 1,
    Exec = 2,
    Generic = 3,
    Keyword = 4,
}

#[derive(Debug, Clone)]
pub struct TrieRootEnd {
    pub app_idx: usize,
    pub via: KeyVia,
    pub key: String,
}

#[derive(Debug, Clone, Default)]
pub struct TrieNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub ch: Option<char>,
    pub children: BTreeMap<char, usize>,
    pub ends: Vec<TrieRootEnd>,
    pub home_at: HashSet<usize>,
    pub sub_weight: f32,
}

pub struct AppTrie {
    pub nodes: Vec<TrieNode>,
    pub apps: Vec<AppEntry>,
    pub weights: Vec<f32>,
}

const WRAPPERS: &[&str] = &[
    "env", "sh", "bash", "zsh", "fish", "python", "python3", "java", "cmd", "powershell",
    "electron", "uwsm", "uwsm-app",
];

pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for c in s.chars() {
        let lc = c.to_ascii_lowercase();
        let is_sep = lc.is_whitespace()
            || matches!(
                lc,
                '-' | '_'
                    | '.'
                    | ','
                    | ':'
                    | ';'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '/'
                    | '+'
                    | '·'
                    | '\''
                    | '"'
                    | '!'
                    | '?'
                    | '&'
                    | '@'
                    | '#'
                    | '|'
                    | '*'
                    | '~'
            );
        if is_sep {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(lc);
            prev_space = false;
        }
    }
    out
}

pub fn key_of(s: &str) -> String {
    norm(s).trim().to_string()
}

pub fn keys_for(app: &AppEntry) -> Vec<(String, KeyVia)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |raw: &str, via: KeyVia| {
        let k = key_of(raw);
        if k.chars().count() >= 2 && seen.insert(k.clone()) {
            out.push((k, via));
        }
    };

    push(&app.name, KeyVia::Name);

    let words: Vec<&str> = app.name.split_whitespace().collect();
    for i in 1..words.len() {
        let suffix = words[i..].join(" ");
        push(&suffix, KeyVia::Word);
    }

    // Executable basename stripping wrappers
    let exec_tokens: Vec<&str> = app.exec.split_whitespace().collect();
    for tok in exec_tokens {
        let clean = tok.trim_matches('"');
        let stem = std::path::Path::new(clean)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(clean)
            .to_ascii_lowercase();
        if !WRAPPERS.contains(&stem.as_str()) && !stem.is_empty() {
            push(&stem, KeyVia::Exec);
            break;
        }
    }

    if !app.generic_name.is_empty() {
        push(&app.generic_name, KeyVia::Generic);
        if let Some(last) = app.generic_name.split_whitespace().last() {
            push(last, KeyVia::Generic);
        }
    }

    for kw in app.keywords.iter().take(5) {
        push(kw, KeyVia::Keyword);
    }

    out
}

impl AppTrie {
    pub fn build(apps: Vec<AppEntry>, weights: Vec<f32>) -> Self {
        let mut nodes = vec![TrieNode::default()];
        for (app_idx, app) in apps.iter().enumerate() {
            for (key, via) in keys_for(app) {
                let mut cur = 0usize;
                for ch in key.chars() {
                    if let Some(&next) = nodes[cur].children.get(&ch) {
                        cur = next;
                    } else {
                        let id = nodes.len();
                        nodes.push(TrieNode {
                            id,
                            parent: Some(cur),
                            ch: Some(ch),
                            ..Default::default()
                        });
                        nodes[cur].children.insert(ch, id);
                        cur = id;
                    }
                }
                nodes[cur].ends.push(TrieRootEnd { app_idx, via, key });
            }
        }
        Self {
            nodes,
            apps,
            weights,
        }
    }

    pub fn walk(&self, query: &str) -> (usize, String, usize) {
        let typed = norm(query);
        let mut cur = 0usize;
        let mut matched = 0usize;
        for ch in typed.chars() {
            if let Some(&next) = self.nodes[cur].children.get(&ch) {
                cur = next;
                matched += 1;
            } else {
                break;
            }
        }
        (cur, typed, matched)
    }

    pub fn fork_above(&self, mut node_id: usize) -> usize {
        while let Some(p) = self.nodes[node_id].parent {
            let n = &self.nodes[node_id];
            if n.children.len() >= 2 || !n.ends.is_empty() {
                break;
            }
            node_id = p;
        }
        node_id
    }

    /// Produces visible tree view from `start_node`, expanding heaviest buds within `budget`.
    pub fn view(&self, start_node: usize, typed_len: usize, budget: usize) -> Vec<TrieViewRow> {
        let mut best_home: HashMap<usize, (KeyVia, usize, usize)> = HashMap::new(); // app -> (via, key_len, node_id)

        let mut stack = vec![start_node];
        let mut subtree_nodes = Vec::new();
        while let Some(nid) = stack.pop() {
            subtree_nodes.push(nid);
            let node = &self.nodes[nid];
            for end in &node.ends {
                if typed_len < 2 && end.via == KeyVia::Generic {
                    continue;
                }
                if typed_len < 3 && end.via == KeyVia::Keyword {
                    continue;
                }
                let cand = (end.via, end.key.len(), nid);
                match best_home.get(&end.app_idx) {
                    Some(&(pv, pl, _)) if (pv, pl) <= (cand.0, cand.1) => {}
                    _ => {
                        best_home.insert(end.app_idx, cand);
                    }
                }
            }
            for &child in node.children.values() {
                stack.push(child);
            }
        }

        let mut home_map: HashMap<usize, Vec<usize>> = HashMap::new();
        for (app_idx, (_, _, nid)) in &best_home {
            home_map.entry(*nid).or_default().push(*app_idx);
        }

        // Collect all reachable compressed branches from `start_node`
        fn collect_children(
            trie: &AppTrie,
            nid: usize,
            home_map: &HashMap<usize, Vec<usize>>,
        ) -> Vec<(String, usize, Vec<usize>)> {
            let mut res = Vec::new();
            for (&ch, &child) in &trie.nodes[nid].children {
                let mut label = String::new();
                label.push(ch);
                let mut cur = child;
                while trie.nodes[cur].children.len() == 1
                    && home_map.get(&cur).is_none_or(|v| v.is_empty())
                {
                    let (&nc, &next) = trie.nodes[cur].children.iter().next().unwrap();
                    label.push(nc);
                    cur = next;
                }
                let apps = gather_apps(trie, cur, home_map);
                if !apps.is_empty() {
                    res.push((label, cur, apps));
                }
            }
            res
        }

        fn gather_apps(
            trie: &AppTrie,
            root: usize,
            home_map: &HashMap<usize, Vec<usize>>,
        ) -> Vec<usize> {
            let mut apps = Vec::new();
            let mut st = vec![root];
            while let Some(id) = st.pop() {
                if let Some(list) = home_map.get(&id) {
                    apps.extend(list.iter().copied());
                }
                for &c in trie.nodes[id].children.values() {
                    st.push(c);
                }
            }
            apps.sort_by(|&a, &b| {
                let wa = trie.weights.get(a).copied().unwrap_or(1.0);
                let wb = trie.weights.get(b).copied().unwrap_or(1.0);
                wb.partial_cmp(&wa)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| trie.apps[a].name.cmp(&trie.apps[b].name))
            });
            apps.dedup();
            apps
        }

        let mut rows: Vec<TrieViewRow> = Vec::new();
        if let Some(here) = home_map.get(&start_node) {
            for &app_idx in here {
                rows.push(TrieViewRow {
                    node_id: start_node,
                    depth: 0,
                    label: String::new(),
                    kind: TrieRowKind::Leaf { app_idx },
                    weight: self.weights.get(app_idx).copied().unwrap_or(1.0),
                });
            }
        }

        for (label, nid, apps) in collect_children(self, start_node, &home_map) {
            let w: f32 = apps
                .iter()
                .map(|&i| self.weights.get(i).copied().unwrap_or(1.0))
                .sum();
            if apps.len() == 1 && self.nodes[nid].children.is_empty() {
                rows.push(TrieViewRow {
                    node_id: nid,
                    depth: 1,
                    label,
                    kind: TrieRowKind::Leaf { app_idx: apps[0] },
                    weight: w,
                });
            } else {
                rows.push(TrieViewRow {
                    node_id: nid,
                    depth: 1,
                    label,
                    kind: TrieRowKind::Bud { app_indices: apps },
                    weight: w,
                });
            }
        }

        // Expand heaviest bud while within budget
        loop {
            if rows.len() >= budget {
                break;
            }
            let best_bud_pos = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| matches!(r.kind, TrieRowKind::Bud { .. }))
                .max_by(|a, b| {
                    a.1.weight
                        .partial_cmp(&b.1.weight)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i);
            let Some(pos) = best_bud_pos else { break };

            let bud = rows[pos].clone();
            let kids = collect_children(self, bud.node_id, &home_map);
            let mut expanded = Vec::new();
            if let Some(here) = home_map.get(&bud.node_id) {
                for &app_idx in here {
                    expanded.push(TrieViewRow {
                        node_id: bud.node_id,
                        depth: bud.depth,
                        label: bud.label.clone(),
                        kind: TrieRowKind::Leaf { app_idx },
                        weight: self.weights.get(app_idx).copied().unwrap_or(1.0),
                    });
                }
            }
            for (kl, knid, kapps) in kids {
                let w: f32 = kapps
                    .iter()
                    .map(|&i| self.weights.get(i).copied().unwrap_or(1.0))
                    .sum();
                if kapps.len() == 1 && self.nodes[knid].children.is_empty() {
                    expanded.push(TrieViewRow {
                        node_id: knid,
                        depth: bud.depth + 1,
                        label: kl,
                        kind: TrieRowKind::Leaf { app_idx: kapps[0] },
                        weight: w,
                    });
                } else {
                    expanded.push(TrieViewRow {
                        node_id: knid,
                        depth: bud.depth + 1,
                        label: kl,
                        kind: TrieRowKind::Bud { app_indices: kapps },
                        weight: w,
                    });
                }
            }

            if expanded.is_empty() || rows.len() - 1 + expanded.len() > budget {
                break;
            }
            rows.splice(pos..=pos, expanded);
        }

        rows
    }
}

#[derive(Debug, Clone)]
pub enum TrieRowKind {
    Leaf { app_idx: usize },
    Bud { app_indices: Vec<usize> },
}

#[derive(Debug, Clone)]
pub struct TrieViewRow {
    pub node_id: usize,
    pub depth: usize,
    pub label: String,
    pub kind: TrieRowKind,
    pub weight: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_app(id: &str, name: &str, exec: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            name: name.into(),
            exec: exec.into(),
            workdir: String::new(),
            icon_path: String::new(),
            generic_name: String::new(),
            comment: String::new(),
            keywords: vec![],
            categories: vec![],
            terminal: false,
            actions: vec![],
        }
    }

    #[test]
    fn walks_and_expands_trie_within_budget() {
        let apps = vec![
            mk_app("1", "Firefox", "firefox.exe"),
            mk_app("2", "File Explorer", "explorer.exe"),
            mk_app("3", "Figma", "figma.exe"),
        ];
        let trie = AppTrie::build(apps, vec![1.0, 2.0, 1.5]);
        let (node, typed, matched) = trie.walk("fi");
        assert_eq!(typed, "fi");
        assert_eq!(matched, 2);
        let rows = trie.view(node, matched, 16);
        assert!(!rows.is_empty());
    }
}
