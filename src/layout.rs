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
pub fn zoomed(f: &mut FontsView<'_>, job: LayoutJob, z: f32) -> Arc<Galley> {
    let flat = f.layout_job(job);
    if z == 1.0 {
        return flat;
    }
    // The characters that start a new line where there is no line break.
    let (mut breaks, mut n) = (Vec::new(), 0);
    for r in &flat.rows {
        n += r.glyphs.len() + usize::from(r.ends_with_newline);
        if !r.ends_with_newline {
            breaks.push(n);
        }
    }
    let job = &flat.job;
    let bytes: Vec<usize> = {
        let mut next = breaks.into_iter().peekable();
        let starts = job.text.char_indices().enumerate();
        starts.filter_map(|(i, (byte, _))| next.next_if_eq(&i).map(|_| byte)).collect()
    };

    // Nothing wraps by itself at this width, but a space wider than it always
    // does. That way the text stays the same, and so do places in it.
    let wide = job.wrap.max_width * z * 1.5 + 100.0;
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
        let inside = bytes.iter().copied().filter(|b| range.contains(b));
        for to in inside.chain([range.end]) {
            if to > from || range.is_empty() {
                let space = if bytes.binary_search(&from).is_ok() { wide + 1.0 } else { 0.0 };
                big.append(&job.text[from..to], space, look.clone());
            }
            from = to;
        }
    }
    let mut galley = f.layout_job(big);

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
