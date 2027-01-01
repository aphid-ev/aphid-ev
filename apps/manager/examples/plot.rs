//! Shows the plot with made-up data and prints the time per frame, to see
//! whether it is smooth on a computer. Start it with `just manager plot`.

use std::time::{Duration, Instant};

use gpui::profiler::{self, RefreshIntervalFrames};
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window,
    div, rgb,
};
use gpui_kit::component::ActiveTheme as _;
use manager::plot::{Plot, SPAN, Trace};
use manager::window;

/// The time between the live data messages of the VCM.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

struct Example {
    plot: Entity<Plot>,
}

impl Example {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let plot = cx.new(|cx| {
            let mut plot = Plot::new(vec![
                Trace::new("Speed", "km/h", 0.0..=120.0, rgb(0x7BAE5F)),
                Trace::new("Pedal", "%", 0.0..=100.0, rgb(0xE8A04A)),
                Trace::new("Torque request", "Nm", -60.0..=200.0, rgb(0xE07840)),
            ]);

            // A full plot from the start, so that the first report counts.
            let now = Instant::now();
            let samples = SPAN.as_millis() / SAMPLE_INTERVAL.as_millis();
            for age in (0..samples as u32).rev() {
                if let Some(at) = now.checked_sub(SAMPLE_INTERVAL * age) {
                    push(&mut plot, at, now, cx);
                }
            }
            plot
        });

        let live = plot.downgrade();
        cx.spawn(async move |_, cx| {
            let start = Instant::now();
            loop {
                cx.background_executor().timer(SAMPLE_INTERVAL).await;
                let pushed = live.update(cx, |plot, cx| push(plot, Instant::now(), start, cx));
                if pushed.is_err() {
                    break;
                }
            }
        })
        .detach();

        window
            .spawn(cx, async move |cx| {
                let mut earlier = vec![];
                loop {
                    cx.background_executor().timer(REPORT_INTERVAL).await;
                    let Ok(frames) =
                        cx.update(|window, _| window.frame_duration_snapshot().by_refresh_interval)
                    else {
                        break;
                    };
                    report(&frames, &earlier);
                    earlier = frames;
                }
            })
            .detach();

        Self { plot }
    }
}

impl Render for Example {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_8()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.plot.clone())
    }
}

/// Adds the made-up values at the time `at`. The pedal is unknown for 2 s of
/// every 12 s.
fn push(plot: &mut Plot, at: Instant, start: Instant, cx: &mut Context<Plot>) {
    let t = match at.checked_duration_since(start) {
        Some(after) => after.as_secs_f32(),
        None => -start.duration_since(at).as_secs_f32(),
    };
    let pedal = (50.0 + 70.0 * (t * 0.7).sin() + 4.0 * (t * 9.0).sin()).clamp(0.0, 100.0);

    plot.push(0, at, Some(60.0 + 35.0 * (t * 0.25).sin()), cx);
    plot.push(1, at, (t.rem_euclid(12.0) >= 2.0).then_some(pedal), cx);
    plot.push(2, at, Some(pedal * 2.2 - 45.0), cx);
}

/// Prints the frames since the last report. A screen has one refresh interval,
/// and the window another list of frames for each screen that it has been on.
fn report(frames: &[RefreshIntervalFrames], earlier: &[RefreshIntervalFrames]) {
    for frames in frames {
        let frames = match earlier
            .iter()
            .find(|earlier| earlier.refresh_interval == frames.refresh_interval)
        {
            Some(earlier) => frames.since(earlier),
            None => frames.clone(),
        };
        if frames.frames_drawn == 0 {
            continue;
        }

        let screen = match frames.refresh_interval {
            Some(interval) => format!("{:.0} Hz screen", 1.0 / interval.as_secs_f64()),
            None => "unknown screen".into(),
        };
        let ms = |nanoseconds: f64| nanoseconds / 1e6;
        println!(
            "{screen}: {:.0} frames/s, {:.2} ms per frame, 99 % below {:.2} ms, longest {:.2} ms, \
             {} late",
            frames.frames_drawn as f64 / REPORT_INTERVAL.as_secs_f64(),
            ms(frames.draw_duration.mean()),
            ms(frames.draw_duration.value_at_quantile(0.99) as f64),
            ms(frames.draw_duration.max() as f64),
            frames.frames_late,
        );
    }
}

fn main() {
    profiler::set_trace_enabled(true);

    gpui_kit::application().run(|cx| {
        manager::init(cx);
        window::open("Plot with made-up data", cx, |window, cx| {
            Example::new(window, cx)
        });
    });
}
