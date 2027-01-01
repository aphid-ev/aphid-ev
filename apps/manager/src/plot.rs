//! A plot of live values over the last seconds. Each value has a row of its
//! own with its own scale, and all rows share the time axis.
//!
//! The line charts of gpui-kit take one series, space its points by their
//! index and copy the data for every frame, so the traces are drawn here.

use std::collections::VecDeque;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, ContentMask, Context, Hsla, IntoElement, ParentElement as _, PathBuilder, Pixels,
    Point, Render, SharedString, Size, Styled as _, Window, canvas, div, point, px, relative,
};
use gpui_kit::base::plot::Grid;
use gpui_kit::component::ActiveTheme as _;

/// How far back the plot goes.
pub const SPAN: Duration = Duration::from_secs(30);

const LINE_WIDTH: Pixels = px(2.);
const NAME_WIDTH: Pixels = px(200.);
const SCALE_WIDTH: Pixels = px(56.);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    at: Instant,
    value: Option<f32>,
}

/// One value over time, and how it is shown.
pub struct Trace {
    name: SharedString,
    unit: SharedString,
    range: RangeInclusive<f32>,
    color: Hsla,
    /// In order of time.
    samples: VecDeque<Sample>,
}

impl Trace {
    /// The scale runs over `range`, in `unit`.
    pub fn new(
        name: impl Into<SharedString>,
        unit: impl Into<SharedString>,
        range: RangeInclusive<f32>,
        color: impl Into<Hsla>,
    ) -> Self {
        Self {
            name: name.into(),
            unit: unit.into(),
            range,
            color: color.into(),
            samples: VecDeque::new(),
        }
    }

    /// Adds the newest sample and drops the ones that have left the plot.
    fn push(&mut self, sample: Sample) {
        self.samples.push_back(sample);

        // The newest sample outside the plot stays: the line from it
        // reaches the left edge.
        while let Some(second) = self.samples.get(1)
            && sample.at.saturating_duration_since(second.at) >= SPAN
        {
            self.samples.pop_front();
        }
    }

    fn latest(&self) -> Option<f32> {
        self.samples.back()?.value
    }

    /// Whether a part of the trace is still on its way out of the plot.
    fn is_visible(&self, now: Instant) -> bool {
        self.samples
            .back()
            .is_some_and(|sample| now.saturating_duration_since(sample.at) < SPAN)
    }

    /// The lines to draw in an area of `size`, from its top left corner. An
    /// unknown value ends a line, and the next known one starts another. A
    /// value outside the scale is drawn on its edge.
    fn lines(&self, now: Instant, size: Size<Pixels>) -> Vec<Vec<Point<Pixels>>> {
        let (min, max) = (*self.range.start(), *self.range.end());
        let mut lines = vec![];
        let mut line = vec![];

        for sample in &self.samples {
            let Some(value) = sample.value else {
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                continue;
            };

            let age = now.saturating_duration_since(sample.at);
            line.push(point(
                size.width * (1. - age.as_secs_f32() / SPAN.as_secs_f32()),
                size.height * (1. - (value.clamp(min, max) - min) / (max - min)),
            ));
        }
        if !line.is_empty() {
            lines.push(line);
        }

        lines
    }

    /// Where zero is between the top, 0, and the bottom, 1. `None` if it is not
    /// between the ends of the scale.
    fn zero(&self) -> Option<f32> {
        let (min, max) = (*self.range.start(), *self.range.end());

        (min < 0. && max > 0.).then_some(max / (max - min))
    }

    fn paint(&self, now: Instant, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let border = cx.theme().border;
        let Size { width, height } = bounds.size;

        Grid::new()
            .x([px(0.)])
            .y([height])
            .stroke(border)
            .paint(&bounds, window);
        if let Some(zero) = self.zero() {
            Grid::new()
                .y([height * zero])
                .stroke(border)
                .dash_array(&[px(4.), px(4.)])
                .paint(&bounds, window);
        }

        // Half of a line along the edge of the scale is outside the area.
        let mask = ContentMask {
            bounds: Bounds::from_corners(
                bounds.origin - point(px(0.), LINE_WIDTH / 2.),
                bounds.origin + point(width, height + LINE_WIDTH / 2.),
            ),
        };
        window.with_content_mask(Some(mask), |window| {
            for line in self.lines(now, bounds.size) {
                let mut path = PathBuilder::stroke(LINE_WIDTH);
                path.move_to(bounds.origin + line[0]);
                for point in &line[1..] {
                    path.line_to(bounds.origin + *point);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, self.color);
                }
            }
        });
    }
}

/// The traces of the last [`SPAN`]. It moves with every frame of the screen
/// while there is something to show, and costs nothing otherwise.
pub struct Plot {
    traces: Vec<Trace>,
}

impl Plot {
    pub fn new(traces: Vec<Trace>) -> Self {
        Self { traces }
    }

    /// Adds a value to the trace with the index `trace`. `None` is an unknown
    /// value and leaves a gap. The times of a trace must not go backwards.
    pub fn push(&mut self, trace: usize, at: Instant, value: Option<f32>, cx: &mut Context<Self>) {
        let value = value.filter(|value| value.is_finite());

        self.traces[trace].push(Sample { at, value });
        cx.notify();
    }

    fn row(&self, index: usize, now: Instant, cx: &Context<Self>) -> impl IntoElement + use<> {
        let trace = &self.traces[index];
        let theme = cx.theme();
        let plot = cx.entity();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_4()
            .child(
                div()
                    .w(NAME_WIDTH)
                    .flex_none()
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(trace.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_2()
                            .line_height(relative(1.))
                            .child(div().text_3xl().child(match trace.latest() {
                                Some(value) => format!("{value:.0}"),
                                None => "–".into(),
                            }))
                            .child(
                                // On the baseline of the larger value.
                                div()
                                    .pb(px(3.))
                                    .text_color(theme.muted_foreground)
                                    .child(trace.unit.clone()),
                            ),
                    ),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        plot.read(cx).traces[index].paint(now, bounds, window, cx);
                    },
                )
                .flex_1()
                .h_full(),
            )
            .child(
                div()
                    .w(SCALE_WIDTH)
                    .flex_none()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("{:.0}", trace.range.end()))
                    .child(format!("{:.0}", trace.range.start())),
            )
    }
}

impl Render for Plot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if self.traces.iter().any(|trace| trace.is_visible(now)) {
            window.request_animation_frame();
        }

        let seconds = SPAN.as_secs();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_6()
            .children((0..self.traces.len()).map(|index| self.row(index, now, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(div().w(NAME_WIDTH).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_between()
                            .child(format!("{seconds} s ago"))
                            .child(format!("{} s", seconds / 2))
                            .child("Now"),
                    )
                    .child(div().w(SCALE_WIDTH).flex_none()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, size};

    const AREA: Size<Pixels> = size(px(300.), px(100.));

    fn trace(samples: impl IntoIterator<Item = (Instant, Option<f32>)>) -> Trace {
        let mut trace = Trace::new("Torque", "Nm", -50.0..=150.0, gpui::red());
        for (at, value) in samples {
            trace.push(Sample { at, value });
        }
        trace
    }

    #[test]
    fn samples_are_placed_by_their_age_and_value() {
        let start = Instant::now();
        let now = start + SPAN;
        let trace = trace([
            (start, Some(-50.0)),
            (start + SPAN / 2, Some(50.0)),
            (now, Some(150.0)),
        ]);

        assert_eq!(
            trace.lines(now, AREA),
            [[
                point(px(0.), px(100.)),
                point(px(150.), px(50.)),
                point(px(300.), px(0.)),
            ]]
        );
    }

    #[test]
    fn an_unknown_value_leaves_a_gap() {
        let start = Instant::now();
        let values = [None, Some(1.0), Some(2.0), None, None, Some(3.0), None];
        let trace = trace(values.map(|value| (start, value)));

        let lengths: Vec<_> = trace.lines(start, AREA).iter().map(Vec::len).collect();

        assert_eq!(lengths, [2, 1]);
        assert_eq!(trace.latest(), None);
    }

    #[test]
    fn a_value_outside_the_scale_is_drawn_on_its_edge() {
        let now = Instant::now();
        let trace = trace([(now, Some(900.0)), (now, Some(-900.0))]);

        let heights: Vec<_> = trace.lines(now, AREA)[0].iter().map(|p| p.y).collect();

        assert_eq!(heights, [px(0.), px(100.)]);
        assert_eq!(trace.latest(), Some(-900.0));
    }

    #[test]
    fn only_the_samples_that_the_plot_needs_are_kept() {
        let start = Instant::now();
        let step = Duration::from_millis(50);
        let trace = trace((0..2000).map(|i| (start + step * i, Some(0.0))));
        let now = start + step * 1999;

        // 30 s of samples, and one at the left edge.
        assert_eq!(trace.samples.len(), 601);
        assert_eq!(trace.lines(now, AREA)[0][0].x, px(0.));
    }

    #[test]
    fn zero_is_marked_only_inside_the_scale() {
        let zero = |range| Trace::new("", "", range, gpui::red()).zero();

        assert_eq!(zero(-50.0..=150.0), Some(0.75));
        assert_eq!(zero(0.0..=100.0), None);
    }

    /// Draws a plot, adds `value`, and says whether it asks for another frame.
    fn moves_after(age: Duration, value: Option<f32>, cx: &mut TestAppContext) -> bool {
        cx.update(crate::init);
        let (plot, cx) = cx.add_window_view(|_, _| Plot::new(vec![trace([])]));
        cx.run_until_parked();
        let frames = |window: &mut Window, cx: &mut App| window.simulate_next_frame(cx);
        assert_eq!(cx.update(frames), 0, "an empty plot stands still");

        let at = Instant::now().checked_sub(age).unwrap();
        plot.update(cx, |plot, cx| plot.push(0, at, value, cx));
        cx.run_until_parked();

        cx.update(frames) > 0
    }

    #[gpui::test]
    fn a_plot_with_a_new_sample_moves(cx: &mut TestAppContext) {
        assert!(moves_after(Duration::ZERO, Some(20.0), cx));
    }

    #[gpui::test]
    fn a_plot_with_only_old_samples_stands_still(cx: &mut TestAppContext) {
        assert!(!moves_after(SPAN, Some(20.0), cx));
    }
}
