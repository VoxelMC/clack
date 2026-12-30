//! Text that keeps its shape at every zoom. Letters land on whole pixels, so
//! the same words laid out at two sizes can break into different lines. Here
//! the lines are chosen once, at the normal size, and only drawn larger or
//! smaller.

use egui::Galley;
use egui::epaint::text::FontsView;
use egui::text::LayoutJob;
use std::sync::Arc;

/// How tall some text is before any zoom.
pub fn height(f: &mut FontsView<'_>, job: LayoutJob) -> f32 {
    f.layout_job(job).size().y
}

/// Lays text out at the normal size, then the same lines at `z` times that.
/// A justified job has its spaces widened, so that every full line reaches the
/// edge. The toolkit would spread the letters of a word apart too.
pub fn zoomed(f: &mut FontsView<'_>, mut job: LayoutJob, z: f32) -> Arc<Galley> {
    let justify = std::mem::take(&mut job.justify);
    let flat = f.layout_job(job);
    if z == 1.0 && !justify {
        return flat;
    }
    let job = &flat.job;
    let wide = job.wrap.max_width * z * 1.5 + 100.0;
    let starts: Vec<usize> = job.text.char_indices().map(|(b, _)| b).collect();
    // The characters that start a new line where there is no line break.
    let (mut gaps, mut n) = (Vec::new(), 0);
    for r in &flat.rows {
        n += r.glyphs.len() + usize::from(r.ends_with_newline);
        if !r.ends_with_newline && n < starts.len() {
            gaps.push((starts[n], wide + 1.0));
        }
    }
    let mut galley = if z == 1.0 { flat.clone() } else { f.layout_job(spaced(job, &gaps, z, wide)) };
    if justify {
        spread(&galley, &starts, job.wrap.max_width * z, &mut gaps);
        galley = f.layout_job(spaced(job, &gaps, z, wide));
    }

    // Lines are whole pixels tall too, which would add up.
    let g = Arc::make_mut(&mut galley);
    let px = g.pixels_per_point;
    g.mesh_bounds = egui::Rect::NOTHING;
    for (r, was) in g.rows.iter_mut().zip(&flat.rows) {
        r.pos.y = (was.pos.y * z * px).round() / px;
        g.mesh_bounds |= r.row.visuals.mesh_bounds.translate(r.pos.to_vec2());
    }
    g.rect.max.y = flat.rect.max.y * z;
    galley
}

/// Adds the room each word needs before it for the lines to end at `edge`. The
/// last line of all, and any before a line break, stay as they are.
fn spread(g: &Galley, starts: &[usize], edge: f32, gaps: &mut Vec<(usize, f32)>) {
    let mut n = 0;
    for (i, r) in g.rows.iter().enumerate() {
        let first = n;
        n += r.glyphs.len() + usize::from(r.ends_with_newline);
        if r.ends_with_newline || i + 1 == g.rows.len() {
            continue;
        }
        let Some(last) = r.glyphs.iter().rposition(|g| !g.chr.is_whitespace()) else { continue };
        let words: Vec<usize> = (1..=last)
            .filter(|&k| r.glyphs[k - 1].chr.is_whitespace() && !r.glyphs[k].chr.is_whitespace())
            .map(|k| starts[first + k])
            .collect();
        let short = edge - r.glyphs[last].max_x();
        if short > 0.0 {
            let each = short / words.len() as f32;
            gaps.extend(words.into_iter().map(|b| (b, each)));
        }
    }
    gaps.sort_by_key(|g| g.0);
}

/// The same text at `z` times the size, with extra room before some of its
/// bytes. Nothing wraps by itself at the width `wide`, but more room than that
/// always does. That way the text stays the same, and so do places in it.
fn spaced(job: &LayoutJob, gaps: &[(usize, f32)], z: f32, wide: f32) -> LayoutJob {
    let mut big = LayoutJob { wrap: job.wrap, halign: job.halign, ..Default::default() };
    big.wrap.max_width = wide;
    big.wrap.break_anywhere = true;
    for s in &job.sections {
        let mut look = s.format.clone();
        look.font_id.size *= z;
        look.line_height = look.line_height.map(|h| h * z);
        for line in [&mut look.underline, &mut look.strikethrough] {
            if line.width > 0.0 {
                line.width = (line.width * z).max(1.0);
            }
        }
        let range = s.byte_range.start.0..s.byte_range.end.0;
        let mut from = range.start;
        let inside = gaps.iter().map(|g| g.0).filter(|b| range.contains(b));
        for to in inside.chain([range.end]) {
            if to > from || range.is_empty() {
                let space = gaps.binary_search_by_key(&from, |g| g.0).map_or(0.0, |i| gaps[i].1);
                big.append(&job.text[from..to], space, look.clone());
            }
            from = to;
        }
    }
    big
}
