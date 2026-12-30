//! The document: sentences, the links between them, and what clicking and
//! clacking does to both. Nothing in here knows about the interface.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

pub type Id = u64;
pub type Path = Vec<Id>;

/// Most versions of one paragraph that review will lay out at once.
pub const MAX_VARIANTS: usize = 48;
/// How wide cards were before the width could be set.
pub const CARD_W: f32 = 280.0;
pub const GAP_X: f32 = 44.0;
pub const GAP_Y: f32 = 34.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    None,
    Keep,
    Rework,
    Cut,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub text: String,
    pub pos: [f32; 2],
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub mark: Mark,
    /// Character ranges to look at on the next pass. Sorted, never overlapping.
    #[serde(default)]
    pub highlights: Vec<Range<usize>>,
    /// An unlinked sentence that should still count as a paragraph.
    #[serde(default)]
    pub solo: bool,
    /// Its paragraph was marked done with this sentence in it.
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shelved {
    pub id: Id,
    pub node: Node,
    pub links: Vec<(Id, Id)>,
    /// Links made to close the gap this one left. They go when it returns.
    #[serde(default)]
    pub healed: Vec<(Id, Id)>,
}

/// How files from the first version said that every paragraph was clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Write,
    Review,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    pub title: String,
    pub nodes: BTreeMap<Id, Node>,
    pub links: Vec<(Id, Id)>,
    #[serde(default)]
    pub shelf: Vec<Shelved>,
    pub next_id: Id,
    /// How wide cards and paragraphs were when they were put where they are.
    #[serde(default = "first_width")]
    pub width: f32,
    /// Read from older files only; `repair` turns it into `clicked`.
    #[serde(default, skip_serializing)]
    pub stage: Stage,
    /// Sentences whose paragraph is clicked together. Always whole paragraphs.
    #[serde(default)]
    pub clicked: BTreeSet<Id>,
    /// Versions whose box is unticked, in paragraphs that are clicked.
    #[serde(default)]
    pub unticked: BTreeSet<Path>,
}

fn first_width() -> f32 {
    CARD_W
}

/// Something on the canvas that is about to change height.
pub struct Slab {
    pub top: f32,
    pub was: f32,
    pub now: f32,
    pub left: f32,
    pub right: f32,
    /// What is linked to it from above.
    pub after: BTreeSet<usize>,
}

/// New tops for things whose heights changed, so that the gap under each one
/// stays as it was. Whatever has nothing above it stays put.
pub fn restack(slabs: &[Slab]) -> Vec<f32> {
    let mut order: Vec<usize> = (0..slabs.len()).collect();
    order.sort_by(|a, b| slabs[*a].top.total_cmp(&slabs[*b].top));
    let mut tops: Vec<f32> = slabs.iter().map(|s| s.top).collect();
    for (k, &i) in order.iter().enumerate() {
        let s = &slabs[i];
        let above = order[..k].iter().filter_map(|&j| {
            let o = &slabs[j];
            let gap = s.top - o.top - o.was;
            let over = s.after.contains(&j) || o.left < s.right && s.left < o.right;
            (over && gap >= 0.0).then_some((tops[j] + o.now, gap))
        });
        let above: Vec<(f32, f32)> = above.collect();
        // Follow the nearest, and keep clear of the rest.
        if let Some((bottom, gap)) = above.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
            tops[i] = above.iter().map(|(b, g)| b + g.min(GAP_Y)).fold(bottom + gap, f32::max);
        }
    }
    tops
}

/// One paragraph, in all of its versions.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub nodes: BTreeSet<Id>,
    pub paths: Vec<Path>,
    /// There were more than `MAX_VARIANTS` versions; the rest are not shown.
    pub truncated: bool,
    /// A single unlinked sentence that is not marked as its own paragraph.
    pub loose: bool,
}

impl Doc {
    pub fn new(title: &str) -> Self {
        Self { title: title.into(), next_id: 1, width: CARD_W, ..Default::default() }
    }

    /// Spreads everything out, or draws it in, for another width, so that what
    /// was side by side still is.
    pub fn set_width(&mut self, width: f32) {
        let left = self.left();
        for n in self.nodes.values_mut() {
            n.pos[0] = left + (n.pos[0] - left) * width / self.width;
        }
        self.width = width;
    }

    /// The left edge of everything.
    pub fn left(&self) -> f32 {
        let left = self.nodes.values().map(|n| n.pos[0]).fold(f32::INFINITY, f32::min);
        if left.is_finite() { left } else { 0.0 }
    }

    pub fn add(&mut self, text: &str, pos: [f32; 2], color: u8) -> Id {
        // Never reuse an id that a hand-edited or older file already holds.
        let top = self.nodes.keys().copied().chain(self.shelf.iter().map(|s| s.id)).max().unwrap_or(0);
        let id = self.next_id.max(top + 1);
        self.next_id = id + 1;
        self.nodes.insert(id, Node { text: text.into(), pos, color, ..Default::default() });
        id
    }

    pub fn children(&self, id: Id) -> Vec<Id> {
        self.links.iter().filter(|l| l.0 == id).map(|l| l.1).collect()
    }

    pub fn parents(&self, id: Id) -> Vec<Id> {
        self.links.iter().filter(|l| l.1 == id).map(|l| l.0).collect()
    }

    pub fn reaches(&self, from: Id, to: Id) -> bool {
        let next = self.child_map();
        let (mut stack, mut seen) = (vec![from], HashSet::new());
        while let Some(n) = stack.pop() {
            if n == to {
                return true;
            }
            if seen.insert(n) {
                stack.extend(next.get(&n).into_iter().flatten());
            }
        }
        false
    }

    fn child_map(&self) -> HashMap<Id, Vec<Id>> {
        let mut map: HashMap<Id, Vec<Id>> = HashMap::new();
        for &(a, b) in &self.links {
            map.entry(a).or_default().push(b);
        }
        map
    }

    /// Links two sentences. Refuses anything that would loop back on itself,
    /// since a loop has no reading order.
    pub fn link(&mut self, a: Id, b: Id) -> bool {
        if a == b
            || !self.nodes.contains_key(&a)
            || !self.nodes.contains_key(&b)
            || self.links.contains(&(a, b))
            || self.reaches(b, a)
        {
            return false;
        }
        self.links.push((a, b));
        true
    }

    pub fn unlink(&mut self, a: Id, b: Id) {
        self.links.retain(|l| *l != (a, b));
    }

    /// Adds the sentence that follows `from`. In the middle of a paragraph it
    /// goes in between, taking over whatever `from` used to lead to.
    pub fn insert_after(&mut self, from: Id, text: &str, height: f32) -> Id {
        let Some(n) = self.nodes.get(&from).cloned() else { return self.add(text, [0.0, 0.0], 0) };
        let below = self.descendants(from);
        let id = self.add(text, [n.pos[0], n.pos[1] + height + GAP_Y], n.color);
        for l in self.links.iter_mut().filter(|l| l.0 == from) {
            l.0 = id;
        }
        self.links.push((from, id));
        for d in below {
            if let Some(d) = self.nodes.get_mut(&d) {
                d.pos[1] += 60.0 + GAP_Y;
            }
        }
        id
    }

    /// Adds another take on `of`: same sentence before it, its own path after.
    pub fn add_variant(&mut self, of: Id, colors: u8) -> Id {
        let Some(n) = self.nodes.get(&of).cloned() else { return self.add("", [0.0, 0.0], 0) };
        let parents = self.parents(of);
        let siblings: BTreeSet<Id> = parents.iter().flat_map(|p| self.children(*p)).chain([of]).collect();
        let right = siblings.iter().filter_map(|s| self.nodes.get(s)).map(|s| s.pos[0]).fold(n.pos[0], f32::max);
        let color = (n.color + siblings.len() as u8) % colors.max(1);
        let id = self.add("", [right + self.width + GAP_X, n.pos[1]], color);
        for p in parents {
            self.links.push((p, id));
        }
        id
    }

    pub fn descendants(&self, id: Id) -> BTreeSet<Id> {
        let next = self.child_map();
        let mut seen = BTreeSet::new();
        let mut stack: Vec<Id> = next.get(&id).cloned().unwrap_or_default();
        while let Some(n) = stack.pop() {
            if seen.insert(n) {
                stack.extend(next.get(&n).into_iter().flatten());
            }
        }
        seen
    }

    /// Takes a sentence out and closes the gap it leaves.
    pub fn remove(&mut self, id: Id, shelve: bool) {
        let Some(node) = self.nodes.remove(&id) else { return };
        let (parents, children) = (self.parents(id), self.children(id));
        let links: Vec<_> = self.links.iter().copied().filter(|l| l.0 == id || l.1 == id).collect();
        self.links.retain(|l| l.0 != id && l.1 != id);
        self.clicked.remove(&id);
        let mut healed = Vec::new();
        for &p in &parents {
            for &c in &children {
                if self.link(p, c) {
                    healed.push((p, c));
                }
            }
        }
        if shelve && !node.text.trim().is_empty() {
            self.shelf.push(Shelved { id, node, links, healed });
        }
    }

    pub fn unshelve(&mut self, index: usize) -> Option<Id> {
        if index >= self.shelf.len() {
            return None;
        }
        let s = self.shelf.remove(index);
        self.nodes.insert(s.id, s.node);
        self.links.retain(|l| !s.healed.contains(l));
        // A neighbour may still be on the shelf. Leave the link with it, so
        // that the two join up again in whichever order they come back.
        for (a, b) in s.links {
            let other = if a == s.id { b } else { a };
            if self.nodes.contains_key(&other) {
                self.link(a, b);
            } else if let Some(o) = self.shelf.iter_mut().find(|o| o.id == other)
                && !o.links.contains(&(a, b))
            {
                o.links.push((a, b));
            }
        }
        self.spread_clicked();
        Some(s.id)
    }

    /// A paragraph is clicked as a whole, so what joins one is clicked too.
    fn spread_clicked(&mut self) {
        self.clicked.retain(|i| self.nodes.contains_key(i));
        if !self.clicked.is_empty() {
            for g in self.groups() {
                if self.is_clicked(&g) {
                    self.clicked.extend(&g.nodes);
                }
            }
        }
    }

    /// Marked done, and nothing has been added since. Empty cards don't count,
    /// and neither does a sentence on its own.
    pub fn is_done(&self, g: &Group) -> bool {
        let mut written = g.nodes.iter().map(|n| &self.nodes[n]).filter(|n| !n.text.trim().is_empty()).peekable();
        (!g.loose || self.is_clicked(g)) && written.peek().is_some() && written.all(|n| n.done)
    }

    pub fn set_done(&mut self, g: &Group, done: bool) {
        for id in &g.nodes {
            if let Some(n) = self.nodes.get_mut(id) {
                n.done = done;
            }
        }
    }

    pub fn is_clicked(&self, g: &Group) -> bool {
        g.nodes.iter().any(|n| self.clicked.contains(n))
    }

    /// The paragraphs that make up the text. Loose sentences stay out, unless
    /// they were clicked or there is nothing else.
    pub fn in_text<'a>(&'a self, groups: &'a [Group]) -> impl Iterator<Item = &'a Group> {
        let all_loose = groups.iter().all(|g| g.loose);
        groups.iter().filter(move |g| !g.loose || all_loose || self.is_clicked(g))
    }

    /// Every paragraph on the canvas, in reading order: columns from left to
    /// right, and top to bottom inside a column.
    pub fn groups(&self) -> Vec<Group> {
        let next = self.child_map();
        let mut around: HashMap<Id, Vec<Id>> = HashMap::new();
        let mut has_parent = HashSet::new();
        for &(a, b) in &self.links {
            around.entry(a).or_default().push(b);
            around.entry(b).or_default().push(a);
            has_parent.insert(b);
        }
        let mut seen = HashSet::new();
        let mut found: Vec<([f32; 2], Group)> = Vec::new();
        for (&start, node) in &self.nodes {
            if seen.contains(&start) {
                continue;
            }
            let (mut nodes, mut stack) = (BTreeSet::new(), vec![start]);
            while let Some(n) = stack.pop() {
                if seen.insert(n) {
                    nodes.insert(n);
                    stack.extend(around.get(&n).into_iter().flatten());
                }
            }
            let single = nodes.len() == 1;
            if single && node.text.trim().is_empty() {
                continue;
            }
            let mut roots: Vec<Id> = nodes.iter().copied().filter(|n| !has_parent.contains(n)).collect();
            roots.sort_by(|a, b| {
                let (a, b) = (self.nodes[a].pos, self.nodes[b].pos);
                a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1]))
            });
            let mut paths = Vec::new();
            for &r in &roots {
                walk(&next, &mut vec![r], &mut paths);
            }
            let truncated = paths.len() > MAX_VARIANTS;
            paths.truncate(MAX_VARIANTS);
            let at = roots.first().map_or(node.pos, |r| self.nodes[r].pos);
            found.push((at, Group { nodes, paths, truncated, loose: single && !node.solo }));
        }
        found.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        let (mut column, mut start) = (0usize, f32::NEG_INFINITY);
        let mut keyed: Vec<(usize, f32, Group)> = Vec::new();
        for (at, g) in found {
            if at[0] - start > self.width * 0.75 {
                column += 1;
                start = at[0];
            }
            keyed.push((column, at[1], g));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        keyed.into_iter().map(|k| k.2).collect()
    }

    /// Clicks one paragraph together, with every version ticked.
    pub fn click(&mut self, g: &Group) {
        self.forget_ticks(g);
        self.clicked.extend(&g.nodes);
    }

    /// Breaks one paragraph apart: ticked versions stay, everything only the
    /// unticked ones used goes to the shelf. Returns how many sentences moved.
    pub fn clack(&mut self, g: &Group) -> usize {
        let before = self.shelf.len();
        if !g.truncated && g.paths.len() > 1 && g.paths.iter().any(|p| self.unticked.contains(p)) {
            let kept: Vec<Path> = g.paths.iter().filter(|p| !self.unticked.contains(*p)).cloned().collect();
            self.keep_only(g, &kept);
        }
        self.forget_ticks(g);
        self.clicked.retain(|n| !g.nodes.contains(n));
        self.shelf.len() - before
    }

    fn keep_only(&mut self, g: &Group, kept: &[Path]) {
        let used: BTreeSet<Id> = kept.iter().flatten().copied().collect();
        let old: Vec<(Id, Id)> = self.links.iter().copied().filter(|l| g.nodes.contains(&l.0)).collect();
        for &id in g.nodes.difference(&used) {
            let links = old.iter().copied().filter(|l| l.0 == id || l.1 == id).collect();
            if let Some(node) = self.nodes.remove(&id)
                && !node.text.trim().is_empty()
            {
                self.shelf.push(Shelved { id, node, links, healed: Vec::new() });
            }
        }
        let edges: BTreeSet<(Id, Id)> = kept.iter().flat_map(|p| p.windows(2).map(|w| (w[0], w[1]))).collect();
        self.links.retain(|l| !g.nodes.contains(&l.0) || edges.contains(l));

        // Two kept versions that cross at a shared sentence can spell out a
        // version that was unticked. Then the shared part needs its own copy.
        let wanted: BTreeSet<&Path> = kept.iter().collect();
        let spelled: Vec<Path> = self
            .groups()
            .into_iter()
            .filter(|h| h.nodes.iter().any(|n| used.contains(n)))
            .flat_map(|h| h.paths)
            .collect();
        if spelled.len() == wanted.len() && spelled.iter().all(|p| wanted.contains(p)) {
            return;
        }
        self.links.retain(|l| !used.contains(&l.0));
        let mut tree: BTreeMap<Path, Id> = BTreeMap::new();
        let mut taken: HashMap<Id, u32> = HashMap::new();
        for p in kept {
            for i in 0..p.len() {
                let prefix = p[..=i].to_vec();
                if tree.contains_key(&prefix) {
                    continue;
                }
                let copies = taken.entry(p[i]).or_insert(0);
                let id = if *copies == 0 {
                    p[i]
                } else {
                    let mut n = self.nodes[&p[i]].clone();
                    n.pos[0] += *copies as f32 * (self.width + GAP_X);
                    let id = self.add("", n.pos, n.color);
                    self.nodes.insert(id, n);
                    id
                };
                *copies += 1;
                if i > 0 {
                    let parent = tree[&p[..i].to_vec()];
                    self.links.push((parent, id));
                }
                tree.insert(prefix, id);
            }
        }
    }

    /// Splits a sentence at a character, linking the second half after it.
    pub fn split(&mut self, id: Id, at: usize, height: f32) -> Id {
        let Some(n) = self.nodes.get(&id).cloned() else { return id };
        let (head, tail) = n.text.split_at(byte_at(&n.text, at));
        let lead = tail.chars().take_while(|c| c.is_whitespace()).count();
        let start = at + lead;
        let new = self.insert_after(id, tail.trim(), height);
        let len = tail.trim().chars().count();
        let after = n.highlights.iter().filter(|h| h.end > start);
        self.nodes.get_mut(&new).unwrap().highlights = after
            .map(|h| h.start.saturating_sub(start)..(h.end - start).min(len))
            .filter(|h| h.start < h.end)
            .collect();
        let first = self.nodes.get_mut(&id).unwrap();
        first.text = head.trim_end().to_string();
        let len = first.text.chars().count();
        first.highlights = n.highlights.iter().map(|h| h.start..h.end.min(len)).filter(|h| h.start < h.end).collect();
        new
    }

    /// Lines the paragraphs up as columns, with versions side by side.
    /// `sheet` is how wide a paragraph is while it is clicked together.
    pub fn tidy(&mut self, height: &dyn Fn(Id) -> f32) {
        let groups = self.groups();
        let left = self.nodes.values().map(|n| n.pos[0]).fold(f32::INFINITY, f32::min);
        let top = self.nodes.values().map(|n| n.pos[1]).fold(f32::INFINITY, f32::min);
        if !left.is_finite() {
            return;
        }
        let (mut x, mut loose_y) = (left, top);
        for g in groups.iter().filter(|g| !g.loose || self.is_clicked(g)).cloned().collect::<Vec<_>>() {
            let mut depth: HashMap<Id, usize> = HashMap::new();
            // Longest way in decides the row, so a link never points upwards.
            let mut order: Vec<Id> = Vec::new();
            let mut waiting: HashMap<Id, usize> = g.nodes.iter().map(|&n| (n, self.parents(n).len())).collect();
            let mut ready: Vec<Id> = g.nodes.iter().copied().filter(|n| waiting[n] == 0).collect();
            while let Some(n) = ready.pop() {
                order.push(n);
                let d = depth.get(&n).copied().unwrap_or(0);
                for c in self.children(n) {
                    let e = depth.entry(c).or_insert(0);
                    *e = (*e).max(d + 1);
                    let w = waiting.get_mut(&c).unwrap();
                    *w -= 1;
                    if *w == 0 {
                        ready.push(c);
                    }
                }
            }
            let mut rows: BTreeMap<usize, Vec<Id>> = BTreeMap::new();
            for n in order {
                rows.entry(depth.get(&n).copied().unwrap_or(0)).or_default().push(n);
            }
            let widest = rows.values().map(Vec::len).max().unwrap_or(1) as f32;
            let width = widest * self.width + (widest - 1.0) * GAP_X;
            let mut y = top;
            for row in rows.values_mut() {
                row.sort_by(|a, b| self.nodes[a].pos[0].total_cmp(&self.nodes[b].pos[0]));
                let w = row.len() as f32 * self.width + (row.len() as f32 - 1.0) * GAP_X;
                for (i, id) in row.iter().enumerate() {
                    let px = x + (width - w) / 2.0 + i as f32 * (self.width + GAP_X);
                    self.nodes.get_mut(id).unwrap().pos = [px, y];
                }
                y += row.iter().map(|&n| height(n)).fold(0.0, f32::max) + GAP_Y;
            }
            x += width + GAP_X * 1.6;
        }
        for g in groups.iter().filter(|g| g.loose && !self.is_clicked(g)).cloned().collect::<Vec<_>>() {
            for id in &g.nodes {
                self.nodes.get_mut(id).unwrap().pos = [x, loose_y];
                loose_y += height(*id) + GAP_Y;
            }
        }
    }

    /// Turns pasted text into linked sentences, one column per paragraph.
    pub fn import(&mut self, text: &str, at: [f32; 2], colors: u8) -> Vec<Id> {
        let mut ids = Vec::new();
        let paragraphs: Vec<Vec<String>> = split_paragraphs(text).iter().map(|p| split_sentences(p)).collect();
        for (i, p) in paragraphs.iter().filter(|p| !p.is_empty()).enumerate() {
            let x = at[0] + i as f32 * (self.width + GAP_X * 1.6);
            let color = (self.groups().len() as u8) % colors.max(1);
            let (mut y, mut last) = (at[1], None);
            for s in p {
                let id = self.add(s, [x, y], color);
                y += guess_height(s) + GAP_Y;
                if let Some(l) = last {
                    self.links.push((l, id));
                }
                last = Some(id);
                ids.push(id);
            }
            if p.len() == 1 && paragraphs.len() > 1 {
                self.nodes.get_mut(ids.last().unwrap()).unwrap().solo = true;
            }
        }
        ids
    }

    /// One paragraph as plain text: ticked versions, without cut sentences.
    pub fn text_of(&self, g: &Group) -> String {
        let version = |p: &Path| {
            let kept = p.iter().map(|id| &self.nodes[id]).filter(|n| n.mark != Mark::Cut);
            let s: Vec<&str> = kept.map(|n| n.text.trim()).filter(|t| !t.is_empty()).collect();
            s.join(" ")
        };
        let all: Vec<String> = g.paths.iter().filter(|p| !self.unticked.contains(*p)).map(version).collect();
        all.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
    }

    /// Every paragraph as plain text.
    pub fn export(&self) -> String {
        let groups = self.groups();
        let all: Vec<String> = self.in_text(&groups).map(|g| self.text_of(g)).filter(|s| !s.is_empty()).collect();
        all.join("\n\n")
    }

    fn forget_ticks(&mut self, g: &Group) {
        self.unticked.retain(|p| !p.iter().any(|n| g.nodes.contains(n)));
    }

    /// Moves a whole paragraph to the shelf, links and all.
    pub fn remove_group(&mut self, g: &Group) {
        self.keep_only(g, &[]);
        self.forget_ticks(g);
        self.clicked.retain(|n| !g.nodes.contains(n));
    }

    /// Shelved sentences that were linked to each other, however far along.
    pub fn shelf_groups(&self) -> Vec<BTreeSet<Id>> {
        let mut near: HashMap<Id, Vec<Id>> = self.shelf.iter().map(|s| (s.id, Vec::new())).collect();
        for &(a, b) in self.shelf.iter().flat_map(|s| &s.links) {
            if near.contains_key(&a) && near.contains_key(&b) {
                near.get_mut(&a).unwrap().push(b);
                near.get_mut(&b).unwrap().push(a);
            }
        }
        let (mut seen, mut all) = (HashSet::new(), Vec::new());
        for s in &self.shelf {
            let (mut found, mut stack) = (BTreeSet::new(), vec![s.id]);
            while let Some(n) = stack.pop() {
                if seen.insert(n) {
                    found.insert(n);
                    stack.extend(&near[&n]);
                }
            }
            if !found.is_empty() {
                all.push(found);
            }
        }
        all
    }

    /// Puts back a sentence and everything on the shelf it was linked to.
    pub fn unshelve_with(&mut self, id: Id) {
        for id in self.shelf_groups().into_iter().find(|g| g.contains(&id)).unwrap_or_default() {
            if let Some(i) = self.shelf.iter().position(|s| s.id == id) {
                self.unshelve(i);
            }
        }
    }

    /// Copies a paragraph, `by` further across. Returns the new sentences.
    pub fn duplicate(&mut self, g: &Group, by: f32) -> BTreeSet<Id> {
        let mut new: BTreeMap<Id, Id> = BTreeMap::new();
        for id in &g.nodes {
            let mut n = self.nodes[id].clone();
            n.pos[0] += by;
            let copy = self.add("", n.pos, n.color);
            self.nodes.insert(copy, n);
            new.insert(*id, copy);
        }
        let links: Vec<_> = self.links.iter().filter_map(|(a, b)| Some((*new.get(a)?, *new.get(b)?))).collect();
        self.links.extend(links);
        if self.is_clicked(g) {
            self.clicked.extend(new.values());
        }
        new.into_values().collect()
    }

    /// Runs one paragraph straight on from another, and moves it underneath.
    pub fn join(&mut self, first: &Group, then: &Group, height: &dyn Fn(Id) -> f32) {
        let ends: Vec<Id> = first.nodes.iter().copied().filter(|n| self.children(*n).is_empty()).collect();
        let starts: Vec<Id> = then.nodes.iter().copied().filter(|n| self.parents(*n).is_empty()).collect();
        let (Some(end), Some(start)) = (ends.first(), starts.first()) else { return };
        let bottom = first.nodes.iter().map(|n| self.nodes[n].pos[1] + height(*n)).fold(f32::NEG_INFINITY, f32::max);
        let top = then.nodes.iter().map(|n| self.nodes[n].pos[1]).fold(f32::INFINITY, f32::min);
        let by = [self.nodes[end].pos[0] - self.nodes[start].pos[0], bottom + GAP_Y - top];
        for id in &then.nodes {
            let n = self.nodes.get_mut(id).unwrap();
            n.pos = [n.pos[0] + by[0], n.pos[1] + by[1]];
        }
        for &a in &ends {
            for &b in &starts {
                self.link(a, b);
            }
        }
        self.forget_ticks(first);
        self.forget_ticks(then);
        self.spread_clicked();
    }

    /// Takes every link out of a paragraph, leaving its sentences loose.
    pub fn unlink_all(&mut self, g: &Group) {
        self.links.retain(|l| !g.nodes.contains(&l.0));
        self.forget_ticks(g);
        self.clicked.retain(|n| !g.nodes.contains(n));
    }

    /// Lines up the cards of one paragraph and leaves the rest alone.
    pub fn tidy_group(&mut self, g: &Group, height: &dyn Fn(Id) -> f32) {
        let mut part = Doc { width: self.width, ..Doc::new("") };
        part.nodes = g.nodes.iter().map(|id| (*id, self.nodes[id].clone())).collect();
        part.links = self.links.iter().copied().filter(|l| g.nodes.contains(&l.0)).collect();
        part.tidy(height);
        self.nodes.append(&mut part.nodes);
    }

    /// Every sentence once, in the order it reads.
    pub fn reading_order(&self) -> Vec<Id> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for g in self.groups() {
            out.extend(g.paths.iter().flatten().chain(&g.nodes).copied().filter(|id| seen.insert(*id)));
        }
        out
    }

    /// Sentences that still need attention, in reading order.
    pub fn to_fix(&self) -> Vec<Id> {
        self.reading_order().into_iter().filter(|id| self.nodes[id].needs_work()).collect()
    }

    /// Where some words appear, in reading order, as character ranges. Capital
    /// letters and curly quotes make no difference.
    pub fn find(&self, words: &str) -> Vec<(Id, Range<usize>)> {
        let plain = |s: &str| -> Vec<char> {
            let same = |c: char| match c {
                '’' | '‘' => '\'',
                '“' | '”' => '"',
                // One for one, so that positions still line up.
                c => c.to_lowercase().next().unwrap_or(c),
            };
            s.chars().map(same).collect()
        };
        let want = plain(words);
        if want.iter().all(|c| c.is_whitespace()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for id in self.reading_order() {
            let text = plain(&self.nodes[&id].text);
            let mut i = 0;
            while i + want.len() <= text.len() {
                if text[i..i + want.len()] == want[..] {
                    out.push((id, i..i + want.len()));
                    i += want.len();
                } else {
                    i += 1;
                }
            }
        }
        out
    }

    pub fn words(&self) -> usize {
        self.nodes.values().map(|n| n.text.split_whitespace().count()).sum()
    }

    /// Words in the paragraphs that are done. The rest of `words` is still
    /// being worked on.
    pub fn happy_words(&self, groups: &[Group]) -> usize {
        let done = groups.iter().filter(|g| self.is_done(g)).flat_map(|g| &g.nodes);
        done.map(|n| self.nodes[n].text.split_whitespace().count()).sum()
    }

    /// Words in one paragraph as it would be copied: fewest and most, over the
    /// versions that are ticked.
    pub fn words_in(&self, g: &Group) -> (usize, usize) {
        let count = |p: &Path| -> usize {
            let kept = p.iter().map(|i| &self.nodes[i]).filter(|n| n.mark != Mark::Cut);
            kept.map(|n| n.text.split_whitespace().count()).sum()
        };
        let all: Vec<usize> = g.paths.iter().filter(|p| !self.unticked.contains(*p)).map(count).collect();
        (all.iter().copied().min().unwrap_or(0), all.iter().copied().max().unwrap_or(0))
    }

    /// Drops anything a damaged or hand-edited file could trip over.
    pub fn repair(&mut self) {
        if !(100.0..=5000.0).contains(&self.width) {
            self.width = CARD_W;
        }
        let links = std::mem::take(&mut self.links);
        for (a, b) in links {
            self.link(a, b);
        }
        for n in self.nodes.values_mut() {
            let len = n.text.chars().count();
            let hl = std::mem::take(&mut n.highlights);
            for h in hl {
                n.highlight(h.start..h.end.min(len));
            }
            if !n.pos.iter().all(|p| p.is_finite()) {
                n.pos = [0.0, 0.0];
            }
        }
        if std::mem::take(&mut self.stage) == Stage::Review {
            let groups = self.groups();
            self.clicked = self.in_text(&groups).flat_map(|g| g.nodes.iter().copied()).collect();
        }
        self.spread_clicked();
    }
}

fn walk(next: &HashMap<Id, Vec<Id>>, path: &mut Path, out: &mut Vec<Path>) {
    if out.len() > MAX_VARIANTS {
        return;
    }
    match next.get(path.last().unwrap()) {
        Some(kids) if !kids.is_empty() => {
            for &k in kids {
                path.push(k);
                walk(next, path, out);
                path.pop();
            }
        }
        _ => out.push(path.clone()),
    }
}

impl Node {
    pub fn highlight(&mut self, r: Range<usize>) {
        if r.start >= r.end {
            return;
        }
        let (mut start, mut end) = (r.start, r.end);
        self.highlights.retain(|h| {
            let apart = h.end < start || h.start > end;
            if !apart {
                start = start.min(h.start);
                end = end.max(h.end);
            }
            apart
        });
        self.highlights.push(start..end);
        self.highlights.sort_by_key(|h| h.start);
    }

    /// Highlights a range, or clears it if all of it was highlighted already.
    pub fn toggle_highlight(&mut self, r: Range<usize>) {
        if r.start >= r.end {
            return;
        }
        if !self.highlights.iter().any(|h| h.start <= r.start && h.end >= r.end) {
            return self.highlight(r);
        }
        let hl = std::mem::take(&mut self.highlights);
        for h in hl {
            for part in [h.start..h.end.min(r.start), h.start.max(r.end)..h.end] {
                if part.start < part.end {
                    self.highlights.push(part);
                }
            }
        }
    }

    pub fn needs_work(&self) -> bool {
        matches!(self.mark, Mark::Rework | Mark::Cut) || !self.highlights.is_empty()
    }

    /// Replaces the text and slides highlights along with the words they mark.
    pub fn set_text(&mut self, new: String) {
        let (a, b): (Vec<char>, Vec<char>) = (self.text.chars().collect(), new.chars().collect());
        let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let room = a.len().min(b.len()) - head;
        let tail = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
        let (old_end, new_end) = (a.len() - tail, b.len() - tail);
        let map = |i: usize, is_end: bool| {
            if i <= head && (i < head || is_end || old_end > head) {
                i
            } else if i >= old_end {
                i + new_end - old_end
            } else if is_end {
                new_end
            } else {
                head
            }
        };
        let hl = std::mem::take(&mut self.highlights);
        self.text = new;
        for h in hl {
            self.highlight(map(h.start, false)..map(h.end, true).min(b.len()));
        }
    }
}

pub fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i)
}

fn guess_height(s: &str) -> f32 {
    (s.chars().count() as f32 / 32.0).ceil().max(1.0) * 25.0 + 28.0
}

fn split_paragraphs(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = vec![String::new()];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            out.push(String::new());
            continue;
        }
        let last = out.last_mut().unwrap();
        if !last.is_empty() {
            last.push(' ');
        }
        last.push_str(line);
    }
    out.retain(|p| !p.is_empty());
    out
}

const ABBREVIATIONS: &[&str] = &[
    "dr", "mr", "mrs", "ms", "prof", "st", "jr", "sr", "vs", "etc", "e.g", "i.e", "fig", "figs", "eq", "al", "no",
    "vol", "pp", "cf", "approx", "ca", "dept", "inc", "ltd", "u.s", "u.k", "ph.d",
];

pub fn split_sentences(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
    while i < c.len() {
        if !matches!(c[i], '.' | '!' | '?' | '…' | '。' | '！' | '？') {
            i += 1;
            continue;
        }
        let stop = i;
        while i < c.len() && matches!(c[i], '.' | '!' | '?' | '…' | '。' | '！' | '？') {
            i += 1;
        }
        let run = i - stop;
        while i < c.len() && matches!(c[i], '"' | '\'' | '”' | '’' | ')' | ']' | '»') {
            i += 1;
        }
        let wide = matches!(c[stop], '。' | '！' | '？');
        if i < c.len() && !c[i].is_whitespace() && !wide {
            continue;
        }
        let mut next = i;
        while next < c.len() && c[next].is_whitespace() {
            next += 1;
        }
        if c[stop] == '.' && run == 1 && next < c.len() {
            let from = c[start..stop].iter().rposition(|x| x.is_whitespace()).map_or(start, |p| start + p + 1);
            let word: String = c[from..stop].iter().filter(|x| !matches!(x, '(' | '[' | '"' | '“')).collect();
            let initial = word.chars().count() == 1 && word.chars().all(|x| x.is_uppercase()) && word != "I";
            if initial || ABBREVIATIONS.contains(&word.to_lowercase().as_str()) {
                continue;
            }
        }
        if next < c.len() && c[next].is_lowercase() && !wide {
            continue;
        }
        out.push(c[start..i].iter().collect::<String>().trim().to_string());
        start = next;
        i = next;
    }
    if start < c.len() {
        out.push(c[start..].iter().collect::<String>().trim().to_string());
    }
    out.retain(|s| !s.is_empty());
    out
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    /// a leads to b, c and d; each of those leads to e.
    fn fan() -> Doc {
        let mut d = Doc::new("t");
        for (i, s) in ["A.", "B.", "C.", "D.", "E."].iter().enumerate() {
            d.add(s, [i as f32, i as f32 * 100.0], 0);
        }
        for m in 2..=4 {
            assert!(d.link(1, m) && d.link(m, 5));
        }
        d
    }

    fn texts(d: &Doc) -> BTreeSet<String> {
        let words = |p: &Path| p.iter().map(|i| d.nodes[i].text.as_str()).collect::<Vec<_>>().join(" ");
        d.groups().iter().flat_map(|g| g.paths.iter().map(words).collect::<Vec<_>>()).collect()
    }

    fn clack_all(d: &mut Doc) -> usize {
        d.groups().iter().map(|g| d.clack(g)).sum()
    }

    #[test]
    fn paragraphs_click_and_clack_on_their_own() {
        let mut d = fan();
        d.import("Exes. Whys.", [900.0, 0.0], 6);
        let g = d.groups();
        d.click(&g[0]);
        d.click(&g[1]);
        d.unticked = [g[0].paths[1].clone()].into();
        assert_eq!(d.clack(&g[1]), 0);
        assert_eq!((d.clicked.clone(), d.unticked.len()), (g[0].nodes.clone(), 1));
        assert_eq!(d.clack(&g[0]), 1);
        assert!(d.clicked.is_empty() && d.unticked.is_empty());
    }

    #[test]
    fn a_removed_paragraph_returns_whole() {
        let mut d = fan();
        d.import("Exes. Whys.", [900.0, 0.0], 6);
        let before = texts(&d);
        let g = d.groups();
        d.click(&g[0]);
        d.remove_group(&g[0]);
        d.remove_group(&g[1]);
        assert!(d.nodes.is_empty() && d.links.is_empty() && d.clicked.is_empty());
        assert_eq!((d.shelf.len(), d.shelf_groups().iter().map(|g| g.len()).collect::<Vec<_>>()), (7, vec![5, 2]));
        d.unshelve_with(3);
        assert_eq!((d.nodes.len(), d.shelf.len()), (5, 2));
        d.unshelve_with(6);
        assert_eq!(texts(&d), before);
    }

    #[test]
    fn duplicate_join_and_unlink_whole_paragraphs() {
        let mut d = fan();
        d.click(&d.groups()[0].clone());
        let new = d.duplicate(&d.groups()[0].clone(), 900.0);
        assert_eq!((new.len(), d.clicked.len(), d.groups().len()), (5, 10, 2));
        assert_eq!(texts(&d).len(), 3);
        let mut d = Doc::new("t");
        d.import("One. Two.\n\nThree. Four.", [0.0, 0.0], 6);
        let g = d.groups();
        d.click(&g[0]);
        d.join(&g[0], &g[1], &|_| 50.0);
        assert_eq!((d.export().as_str(), d.clicked.len()), ("One. Two. Three. Four.", 4));
        assert!(d.nodes[&3].pos[1] >= d.nodes[&2].pos[1] + 50.0);
        let g = d.groups();
        d.unlink_all(&g[0]);
        assert!(d.links.is_empty() && d.clicked.is_empty() && d.nodes.len() == 4);
    }

    #[test]
    fn finds_words_in_reading_order() {
        let mut d = Doc::new("t");
        d.import("It’s the end. The other The.", [500.0, 0.0], 6);
        d.add("É the", [0.0, 0.0], 0);
        assert_eq!(d.find("THE"), vec![(3, 2..5), (1, 5..8), (2, 0..3), (2, 5..8), (2, 10..13)]);
        assert_eq!(d.find("it's").len(), 1);
        assert_eq!(d.find("é"), vec![(3, 0..1)]);
        assert!(d.find(" ").is_empty() && d.find("").is_empty() && d.find("zebra").is_empty());
    }

    #[test]
    fn done_lasts_until_something_is_added() {
        let mut d = Doc::new("t");
        d.import("One. Two.\n\nThree. Four.", [0.0, 0.0], 6);
        let g = d.groups();
        d.set_done(&g[0], true);
        assert!(d.is_done(&g[0]) && !d.is_done(&g[1]));
        assert_eq!((d.happy_words(&g), d.words()), (2, 4));
        // Rewording, clicking and an empty card change nothing.
        d.nodes.get_mut(&1).unwrap().set_text("One, reworded.".into());
        d.click(&g[0]);
        d.clack(&g[0]);
        let new = d.insert_after(2, "", 50.0);
        assert!(d.is_done(&d.groups()[0]));
        d.nodes.get_mut(&new).unwrap().text = "More.".into();
        assert!(!d.is_done(&d.groups()[0]));
        // Joined to one that isn't done, it isn't either.
        d.remove(new, false);
        let g = d.groups();
        assert!(d.is_done(&g[0]));
        d.join(&g[0], &g[1], &|_| 50.0);
        assert!(!d.is_done(&d.groups()[0]));
        assert_eq!(d.happy_words(&d.groups()), 0);
    }

    #[test]
    fn a_paragraph_counts_its_own_words() {
        let mut d = Doc::new("t");
        d.import("One two. Three four five.\n\nSix seven. Eight.", [0.0, 0.0], 6);
        let v = d.add_variant(2, 6);
        d.nodes.get_mut(&v).unwrap().text = "Three.".into();
        let g = d.groups();
        assert_eq!((d.words_in(&g[0]), d.words_in(&g[1])), ((3, 5), (3, 3)));
        d.unticked.insert(vec![1, v]);
        d.nodes.get_mut(&1).unwrap().mark = Mark::Cut;
        assert_eq!(d.words_in(&g[0]), (3, 3));
    }

    #[test]
    fn a_sentence_put_back_joins_its_clicked_paragraph() {
        let mut d = fan();
        d.remove(3, true);
        let g = d.groups();
        d.click(&g[0]);
        d.unshelve(0);
        assert_eq!(d.clicked.len(), 5);
    }

    #[test]
    fn older_files_open_with_their_paragraphs_clicked() {
        let mut v = serde_json::to_value(fan()).unwrap();
        v.as_object_mut().unwrap().remove("clicked");
        v["stage"] = "Review".into();
        let mut d: Doc = serde_json::from_value(v).unwrap();
        d.repair();
        assert_eq!((d.clicked.len(), d.stage), (5, Stage::Write));
    }

    #[test]
    fn one_to_many_makes_every_version() {
        let g = fan().groups();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].paths, vec![vec![1, 2, 5], vec![1, 3, 5], vec![1, 4, 5]]);
    }

    #[test]
    fn only_ticked_versions_come_back() {
        let mut d = fan();
        d.unticked.insert(vec![1, 3, 5]);
        assert_eq!(clack_all(&mut d), 1);
        assert_eq!(texts(&d), ["A. B. E.", "A. D. E."].map(String::from).into());
        assert_eq!(d.shelf[0].node.text, "C.");
        assert!(d.unticked.is_empty());
        d.unshelve(0);
        assert_eq!(texts(&d).len(), 3);
    }

    #[test]
    fn unticking_all_shelves_the_paragraph_and_it_can_all_return() {
        let mut d = fan();
        let before = texts(&d);
        d.unticked = d.groups()[0].paths.iter().cloned().collect();
        assert_eq!(clack_all(&mut d), 5);
        assert!(d.nodes.is_empty());
        while d.unshelve(0).is_some() {}
        assert_eq!(texts(&d), before);
    }

    #[test]
    fn crossing_versions_do_not_revive_an_unticked_one() {
        let mut d = Doc::new("t");
        for s in ["A.", "B.", "C.", "D.", "E."] {
            d.add(s, [0.0, 0.0], 0);
        }
        for (a, b) in [(1, 3), (2, 3), (3, 4), (3, 5)] {
            d.link(a, b);
        }
        d.unticked = [vec![1, 3, 5], vec![2, 3, 4]].into();
        clack_all(&mut d);
        assert_eq!(texts(&d), ["A. C. D.", "B. C. E."].map(String::from).into());
    }

    #[test]
    fn loops_are_refused() {
        let mut d = fan();
        assert!(!d.link(5, 1) && !d.link(1, 1) && !d.link(1, 2));
        d.links.push((5, 1));
        d.repair();
        assert_eq!(d.groups()[0].paths.len(), 3);
    }

    #[test]
    fn enter_in_the_middle_inserts_and_deleting_heals() {
        let mut d = Doc::new("t");
        d.import("One. Two.", [0.0, 0.0], 6);
        let id = d.insert_after(1, "Mid.", 50.0);
        assert_eq!(d.export(), "One. Mid. Two.");
        d.remove(id, true);
        assert_eq!(d.export(), "One. Two.");
        d.unshelve(0);
        assert_eq!(d.export(), "One. Mid. Two.");
    }

    #[test]
    fn splitting_carries_highlights() {
        let mut d = Doc::new("t");
        let id = d.add("Red fox. Blue bird.", [0.0, 0.0], 0);
        let n = d.nodes.get_mut(&id).unwrap();
        n.highlight(4..7);
        n.highlight(9..13);
        let b = d.split(id, 8, 50.0);
        assert_eq!((d.nodes[&id].text.as_str(), d.nodes[&b].text.as_str()), ("Red fox.", "Blue bird."));
        assert_eq!((d.nodes[&id].highlights.clone(), d.nodes[&b].highlights.clone()), (vec![4..7], vec![0..4]));
    }

    #[test]
    fn highlights_follow_edits() {
        let mut n = Node { text: "a bad word".into(), ..Default::default() };
        n.highlight(2..5);
        for (text, want) in [("so a bad word", "bad"), ("so a bad new word", "bad"), ("so a baad new word", "baad")] {
            n.set_text(text.into());
            let h = n.highlights[0].clone();
            assert_eq!(n.text.chars().skip(h.start).take(h.len()).collect::<String>(), want);
        }
        n.set_text("so a  new word".into());
        assert!(n.highlights.is_empty());
        n.set_text(String::new());
        assert!(n.highlights.is_empty());
    }

    #[test]
    fn highlighting_twice_clears() {
        let mut n = Node { text: "one two three".into(), ..Default::default() };
        n.toggle_highlight(0..13);
        n.toggle_highlight(4..7);
        assert_eq!(n.highlights, vec![0..4, 7..13]);
        n.toggle_highlight(4..7);
        assert_eq!(n.highlights, vec![0..13]);
    }

    #[test]
    fn sentences_split_sensibly() {
        assert_eq!(
            split_sentences("Dr. Smith et al. agree, e.g. here. \"Really?\" Yes! It costs 3.50 today... Fine"),
            ["Dr. Smith et al. agree, e.g. here.", "\"Really?\"", "Yes!", "It costs 3.50 today...", "Fine"]
        );
        assert_eq!(split_sentences("  "), Vec::<String>::new());
        assert_eq!(split_sentences("So do I. Next."), ["So do I.", "Next."]);
    }

    #[test]
    fn export_skips_cut_and_loose_and_keeps_column_order() {
        let mut d = Doc::new("t");
        d.import("One. Two. Three.\n\nSecond para. More.", [0.0, 0.0], 6);
        d.add("Stray thought", [900.0, 0.0], 0);
        d.nodes.get_mut(&2).unwrap().mark = Mark::Cut;
        assert_eq!(d.export(), "One. Three.\n\nSecond para. More.");
        assert_eq!(d.to_fix(), vec![2]);
    }

    #[test]
    fn restacking_keeps_gaps() {
        let slab = |top, was, now, left: f32, after: &[usize]| Slab {
            top,
            was,
            now,
            left,
            right: left + 100.0,
            after: after.iter().copied().collect(),
        };
        // One over two side by side, over one, with one apart from it all.
        let make = |now: [f32; 5]| {
            restack(&[
                slab(0.0, 50.0, now[0], 100.0, &[]),
                slab(80.0, 50.0, now[1], 0.0, &[0]),
                slab(80.0, 90.0, now[2], 200.0, &[0]),
                slab(200.0, 50.0, now[3], 100.0, &[1, 2]),
                slab(40.0, 50.0, now[4], 900.0, &[]),
            ])
        };
        assert_eq!(make([50.0, 50.0, 90.0, 50.0, 50.0]), [0.0, 80.0, 80.0, 200.0, 40.0]);
        assert_eq!(make([70.0, 50.0, 100.0, 50.0, 99.0]), [0.0, 100.0, 100.0, 230.0, 40.0]);
        assert_eq!(make([30.0, 30.0, 60.0, 50.0, 10.0]), [0.0, 60.0, 60.0, 150.0, 40.0]);
        // The shorter one is the taller one now.
        assert_eq!(make([50.0, 150.0, 90.0, 50.0, 50.0])[3], 264.0);
    }

    #[test]
    fn tidy_never_overlaps() {
        let mut d = fan();
        d.import("Exes. Whys.", [5.0, 5.0], 6);
        d.tidy(&|_| 80.0);
        let p: Vec<[f32; 2]> = d.nodes.values().map(|n| n.pos).collect();
        for (i, a) in p.iter().enumerate() {
            for b in &p[i + 1..] {
                assert!((a[0] - b[0]).abs() >= CARD_W || (a[1] - b[1]).abs() >= 80.0);
            }
        }
    }

    #[test]
    fn huge_fans_are_capped_and_never_thrown_away() {
        let mut d = Doc::new("t");
        let mut last = d.add("s", [0.0, 0.0], 0);
        for _ in 0..12 {
            let (a, b, j) = (d.add("a", [0.0; 2], 0), d.add("b", [0.0; 2], 0), d.add("j", [0.0; 2], 0));
            for (x, y) in [(last, a), (last, b), (a, j), (b, j)] {
                d.link(x, y);
            }
            last = j;
        }
        let g = d.groups();
        assert!(g[0].truncated && g[0].paths.len() == MAX_VARIANTS);
        d.unticked.insert(g[0].paths[0].clone());
        assert_eq!(clack_all(&mut d), 0);
    }
}
