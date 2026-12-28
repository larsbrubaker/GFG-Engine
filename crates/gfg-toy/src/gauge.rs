//! A dial for a player who steers by leaning the phone: a dot that goes the way it leans, and in the
//! middle a ring to keep it in, bright while the phone is level. Drawn flat, over the picture, y up.

use agg_gui::draw_ctx::DrawCtx;
use agg_gui::Color;

/// The ring in the middle, as a share of the dial.
const LEVEL: f64 = 0.34;
const DOT: f64 = 0.2;
const DARK: Color = Color::rgba(0.04, 0.05, 0.09, 1.0);

/// The dial, `r` big. `lean` is 1 long at the most; `level` is 1 where it counts as none, 0 well off.
pub fn dial(
    ctx: &mut dyn DrawCtx,
    at: (f64, f64),
    r: f64,
    lean: (f64, f64),
    level: f64,
    color: Color,
) {
    ctx.set_fill_color(DARK.with_alpha(0.45));
    ctx.begin_path();
    ctx.circle(at.0, at.1, r);
    ctx.fill();
    ring(ctx, at, r, r * 0.05, color.with_alpha(0.5));
    mark(ctx, at, r * LEVEL, level, color);
    // It stays on the dial at full lean.
    let far = r * (1.0 - DOT);
    let dot = (at.0 + lean.0 * far, at.1 + lean.1 * far);
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.circle(dot.0, dot.1, r * DOT);
    ctx.fill();
}

/// Where level is: a ring `r` big with four ticks, bright while the phone is level.
fn mark(ctx: &mut dyn DrawCtx, at: (f64, f64), r: f64, level: f64, color: Color) {
    let thick = (r * 0.09).max(1.5);
    let color = color.with_alpha(0.55 + 0.45 * level as f32);
    // Dark behind, so it reads over anything.
    for (thick, color) in [(thick * 2.0, DARK.with_alpha(0.45)), (thick, color)] {
        ring(ctx, at, r, thick, color);
        for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            ctx.begin_path();
            ctx.move_to(at.0 + x * r, at.1 + y * r);
            ctx.line_to(at.0 + x * r * 1.3, at.1 + y * r * 1.3);
            ctx.stroke();
        }
    }
}

fn ring(ctx: &mut dyn DrawCtx, at: (f64, f64), r: f64, thick: f64, color: Color) {
    ctx.set_stroke_color(color);
    ctx.set_line_width(thick);
    ctx.begin_path();
    ctx.circle(at.0, at.1, r);
    ctx.stroke();
}
