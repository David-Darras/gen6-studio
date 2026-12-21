// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! A long work (an export or an import of many files) in a thread of its own, with a window that shows how far it is: the interface
//! never stops answering. The page keeps the [`Task`] and draws it at each frame until it gives its result.

use crate::{egui, widget};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// What the work tells the window, and what the window asks the work.
#[derive(Clone, Default)]
pub struct Progress {
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Progress {
    /// The number of steps of the work, or of its next part: the count of the steps starts again.
    pub fn set_total(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    /// One step is done. False when the user asked to stop: the work then ends, and says what it did.
    pub fn step(&self) -> bool {
        self.done.fetch_add(1, Ordering::Relaxed);
        !self.stopped()
    }

    /// True when the user asked to stop.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The part of the work that is done, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f32 / total as f32).min(1.0)
    }
}

/// The result of a work: what it did, or why it failed.
pub type Outcome = Result<String, String>;

/// A work that runs.
pub struct Task {
    title: String,
    progress: Progress,
    result: Receiver<Outcome>,
}

impl Task {
    /// Starts a work in a thread. `title` says what it does.
    pub fn start(title: &str, work: impl FnOnce(&Progress) -> Outcome + Send + 'static) -> Task {
        let progress = Progress::default();
        let (sender, result) = std::sync::mpsc::channel();
        let shared = progress.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work(&shared));
        });
        Task { title: title.to_string(), progress, result }
    }

    /// Draws the window of the work, over the page. Gives the result once, when the work is over: the page then drops the task. The key
    /// Escape and the button Stop ask the work to stop.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(bool, String)> {
        match self.result.try_recv() {
            Ok(Ok(message)) => return Some((true, message)),
            Ok(Err(message)) => return Some((false, message)),
            Err(TryRecvError::Disconnected) => return Some((false, format!("{}: the work stopped before its end.", self.title))),
            Err(TryRecvError::Empty) => {}
        }
        // The page behind the window takes no click.
        egui::Area::new(egui::Id::new("gen6_task_cover")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let screen = ctx.screen_rect();
            ui.allocate_response(screen.size(), egui::Sense::click_and_drag());
            ui.painter().rect_filled(screen, egui::Rounding::ZERO, egui::Color32::from_black_alpha(90));
        });
        let escape = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        egui::Window::new(&self.title).id(egui::Id::new("gen6_task_window")).order(egui::Order::Foreground).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            ui.set_width(360.0);
            let fraction = self.progress.fraction();
            ui.add(egui::ProgressBar::new(fraction).text(format!("{} %", (fraction * 100.0).floor() as u32)).animate(true));
            ui.add_space(6.0);
            if self.progress.stopped() {
                ui.label(widget::hint("Stopping..."));
            } else if ui.button("Stop").on_hover_text("Escape").clicked() || escape {
                self.progress.stop.store(true, Ordering::Relaxed);
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        None
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_work_goes_step_by_step_and_gives_its_result_once_it_is_over() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let mut task = Task::start("Counting", move |progress| {
            progress.set_total(4);
            progress.step();
            let _ = wait.recv();
            while progress.step() && progress.fraction() < 1.0 {}
            Ok(format!("{:.2}", progress.fraction()))
        });
        let ctx = egui::Context::default();
        let frame = |task: &mut Task, events: Vec<egui::Event>| {
            let mut result = None;
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| result = task.show(ctx));
            result
        };
        assert!(frame(&mut task, Vec::new()).is_none());
        // Escape asks the work to stop.
        let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        assert!(frame(&mut task, vec![escape]).is_none() && task.progress.stopped());
        go.send(()).unwrap();
        let mut result = None;
        for _ in 0..500 {
            result = frame(&mut task, Vec::new());
            if result.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(result, Some((true, "0.50".to_string())), "it stopped after the second step");
    }
}
