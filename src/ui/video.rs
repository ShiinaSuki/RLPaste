//! Silent, seekable previews. A single decoder runs on demand on the film
//! worker. Only one frame is requested at a time during preview playback.
use super::*;
use crate::service::MovieFrame;

#[derive(Default)]
pub(super) struct Transport {
    pub duration: f32,
    pub progress: f32,
    playing: Option<(Instant, f32)>,
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
}

fn timestamp(seconds: f32) -> String {
    let n = seconds.round() as u64;
    if n >= 3600 {
        format!("{}:{:02}:{:02}", n / 3600, (n / 60) % 60, n % 60)
    } else {
        format!("{}:{:02}", n / 60, n % 60)
    }
}

impl Panel {
    pub(super) fn movie_frame(
        &mut self,
        id: i64,
        frame: anyhow::Result<MovieFrame>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(frame) = frame else {
            self.film = Transport::default();
            return;
        };
        self.film.duration = frame.seconds;
        if !self.film.dragging {
            self.film.progress = frame.fraction;
        }
        if let Some(content) = &mut self.preview
            && let Some(previous) = content.image.replace(frame.image)
        {
            let _ = window.drop_image(previous);
        }
        if let Some((started, from)) = self.film.playing {
            if frame.fraction >= 1. || !self.shown {
                self.film.playing = None;
                return;
            }
            // Avoid burst decoding. Wall clock, not number of received frames,
            // determines media position, so slow codecs don't slow down time.
            let displayed = (frame.fraction - from).max(0.) * frame.seconds;
            let delay =
                (displayed + 1. / 24. - started.elapsed().as_secs_f32()).clamp(0., 1. / 24.);
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f32(delay))
                    .await;
                let _ = view.update_in(cx, |this, _, _| {
                    if this.shown
                        && this.preview_id == Some(id)
                        && this.film.playing == Some((started, from))
                    {
                        let next =
                            (from + started.elapsed().as_secs_f32() / this.film.duration).min(1.);
                        this.service.seek(id, next);
                    }
                });
            })
            .detach();
        }
    }

    fn seek_to(&mut self, id: i64, x: Pixels, cx: &mut Context<Self>) {
        let bar = self.film.bounds.get();
        if bar.size.width <= px(0.) {
            return;
        }
        self.film.playing = None;
        let fraction = ((x - bar.left()) / bar.size.width).clamp(0., 1.);
        if (self.film.progress - fraction).abs() > 0.0001 {
            self.film.progress = fraction;
            self.service.seek(id, fraction);
            cx.notify();
        }
    }

    pub(super) fn timeline(&self, id: i64, p: Palette, cx: &Context<Self>) -> Div {
        let progress = self.film.progress;
        let bounds = self.film.bounds.clone();
        let playing = self.film.playing.is_some();
        let tip = if playing {
            tr::pause_video()
        } else {
            tr::play_video()
        };
        hstack()
            .flex_shrink_0()
            .h(px(24.))
            .gap(px(10.))
            .child(
                center()
                    .id("preview-movie")
                    .role(Role::Button)
                    .aria_label(tip)
                    .size(px(24.))
                    .cursor_pointer()
                    .rounded(px(4.))
                    .hover(|el| el.bg(rgb(p.hover)))
                    .child(glyph(if playing { "pause" } else { "play" }, 15., p.text))
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.into(), p)).into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.film.playing.take().is_none() {
                            if this.film.progress >= 1. {
                                this.film.progress = 0.;
                            }
                            this.film.playing = Some((Instant::now(), this.film.progress));
                            this.service.seek(id, this.film.progress);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("preview-seek")
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |track, _, window, _| {
                                bounds.set(track);
                                let start = point(track.left(), track.center().y - px(1.));
                                let w = track.size.width;
                                window.paint_quad(
                                    fill(
                                        Bounds::new(start, size(w, px(2.))),
                                        rgb(mix(p.base, p.sub, 0.3)),
                                    )
                                    .corner_radii(px(1.)),
                                );
                                window.paint_quad(
                                    fill(
                                        Bounds::new(start, size(w * progress, px(2.))),
                                        rgb(p.accent),
                                    )
                                    .corner_radii(px(1.)),
                                );
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            point(
                                                start.x + w * progress - px(3.),
                                                start.y - px(2.),
                                            ),
                                            size(px(6.), px(6.)),
                                        ),
                                        rgb(p.text),
                                    )
                                    .corner_radii(px(3.)),
                                );
                            },
                        )
                        .size_full(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.film.dragging = true;
                            this.seek_to(id, event.position.x, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        if this.film.dragging && event.dragging() {
                            this.seek_to(id, event.position.x, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.film.dragging = false),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.film.dragging = false),
                    ),
            )
            .child(label(
                format!(
                    "{} / {}",
                    timestamp(progress * self.film.duration),
                    timestamp(self.film.duration)
                ),
                11.5,
                p.muted,
            ))
    }
}
